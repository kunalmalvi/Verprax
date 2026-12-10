import test from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import { createApp } from '../server';
import { STARTER_CONTRACT_TEMPLATE } from '../src/engine/brandInfo';

async function startEphemeralServer() {
  const { app, db } = createApp(':memory:');
  const server = http.createServer(app);
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address() as AddressInfo;
  const baseUrl = `http://127.0.0.1:${port}`;
  return {
    baseUrl,
    db,
    close: () =>
      new Promise<void>((resolve, reject) => {
        server.close((err) => {
          db.close();
          if (err) reject(err);
          else resolve();
        });
      }),
  };
}

test('full real backend lifecycle: auth, API tokens, SQLite projects, OTLP redaction/dedup, live HTTP scenario & replay, and MCP JSON-RPC 2.0', async () => {
  const srv = await startEphemeralServer();
  try {
    // 1. Starts cleanly empty and unclaimed
    const statusRes = await fetch(`${srv.baseUrl}/api/v1/auth/status`);
    assert.equal(statusRes.status, 200);
    const statusBody = (await statusRes.json()) as { initialized: boolean; mode: string };
    assert.equal(statusBody.initialized, false);
    assert.equal(statusBody.mode, 'unclaimed_first_run');

    // Unauthenticated API access must be rejected with 401
    const unauthProjects = await fetch(`${srv.baseUrl}/api/v1/projects`);
    assert.equal(unauthProjects.status, 401);

    // 2. One-time workspace claim + second claim blocked (409)
    const claimRes = await fetch(`${srv.baseUrl}/api/v1/auth/claim`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: 'ops@example.com', password: 'StrongPassword!23' }),
    });
    assert.equal(claimRes.status, 201);
    const { token: sessionToken } = (await claimRes.json()) as { token: string; actor: string };
    assert.ok(sessionToken.length > 20);

    const secondClaim = await fetch(`${srv.baseUrl}/api/v1/auth/claim`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: 'attacker@example.com', password: 'AnotherPassword!23' }),
    });
    assert.equal(secondClaim.status, 409);

    const authHeaders = {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${sessionToken}`,
    };

    // 3. Zero mock/sample projects exist initially
    const initialList = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects`, { headers: authHeaders })
    ).json()) as { projects: unknown[] };
    assert.equal(initialList.projects.length, 0);

    // 4. Register a real project with 127.0.0.1 explicitly allowlisted
    const createProjRes = await fetch(`${srv.baseUrl}/api/v1/projects`, {
      method: 'POST',
      headers: authHeaders,
      body: JSON.stringify({
        name: 'Core Billing API',
        slug: 'core-billing',
        repositoryUrl: 'git@github.com:org/core-billing.git',
        languages: ['Rust'],
        retentionDays: 90,
        allowedReplayHosts: ['127.0.0.1'],
      }),
    });
    assert.equal(createProjRes.status, 201);
    const { project, environments } = (await createProjRes.json()) as {
      project: { id: string; slug: string };
      environments: Array<{ id: string; name: string; kind: string; replayPermitted: boolean }>;
    };
    assert.equal(project.slug, 'core-billing');
    const testEnv = environments.find((e) => e.kind === 'testing')!;
    const prodEnv = environments.find((e) => e.kind === 'production')!;
    assert.equal(prodEnv.replayPermitted, false);

    // 5. Issue a real vpx_ API token and use it to ingest standard OTLP resourceSpans to /v1/traces
    const tokRes = await fetch(`${srv.baseUrl}/api/v1/tokens`, {
      method: 'POST',
      headers: authHeaders,
      body: JSON.stringify({ name: 'otel-exporter', projectId: project.id, scopes: ['ingest', 'mcp'] }),
    });
    assert.equal(tokRes.status, 201);
    const { token: tokenRecord, rawToken } = (await tokRes.json()) as {
      token: { id: string };
      rawToken: string;
    };
    assert.ok(rawToken.startsWith('vpx_'));

    const otlpPayload = {
      resourceSpans: [
        {
          resource: {
            attributes: [{ key: 'service.name', value: { stringValue: 'billing-gateway' } }],
          },
          scopeSpans: [
            {
              spans: [
                {
                  traceId: '4bf92f3577b34da6a3ce929d0e0e4736',
                  spanId: '00f067aa0ba902b7',
                  name: 'POST /invoices/charge',
                  startTimeUnixNano: '1765353600000000000',
                  endTimeUnixNano: '1765353600058000000',
                  status: { code: 1 },
                  attributes: [
                    { key: 'http.header.authorization', value: { stringValue: 'Bearer super-secret-jwt' } },
                    { key: 'customer.email', value: { stringValue: 'buyer@example.com' } },
                    { key: 'http.status_code', value: { intValue: '200' } },
                  ],
                },
              ],
            },
          ],
        },
      ],
    };

    const otlpHeaders = {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${rawToken}`,
      'X-Verprax-Project': 'core-billing',
      'X-Verprax-Environment': 'test',
    };

    const ingest1 = (await (
      await fetch(`${srv.baseUrl}/v1/traces`, {
        method: 'POST',
        headers: otlpHeaders,
        body: JSON.stringify(otlpPayload),
      })
    ).json()) as { accepted: number; deduplicated: number; redactedFields: number };
    assert.equal(ingest1.accepted, 1);
    assert.equal(ingest1.deduplicated, 0);
    assert.ok(ingest1.redactedFields >= 2);

    // Re-ingesting identical span must deduplicate via SHA-256 fingerprint
    const ingest2 = (await (
      await fetch(`${srv.baseUrl}/v1/traces`, {
        method: 'POST',
        headers: otlpHeaders,
        body: JSON.stringify(otlpPayload),
      })
    ).json()) as { accepted: number; deduplicated: number };
    assert.equal(ingest2.accepted, 0);
    assert.equal(ingest2.deduplicated, 1);

    // Verify secrets were actually redacted in SQLite
    const ws = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/workspace`, { headers: authHeaders })
    ).json()) as {
      events: Array<{ attributes: Record<string, unknown> }>;
    };
    assert.equal(ws.events.length, 1);
    assert.equal(
      ws.events[0].attributes['http.header.authorization'],
      '[REDACTED:http.header.authorization]',
    );
    assert.equal(ws.events[0].attributes['customer.email'], '[REDACTED:email]');

    // 6. Save a Reality Contract (valid YAML must remain runtimeVerified = false)
    const ctrRes = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/contracts`, {
        method: 'POST',
        headers: authHeaders,
        body: JSON.stringify({ rawYaml: STARTER_CONTRACT_TEMPLATE }),
      })
    ).json()) as { contract: { schemaValid: boolean; runtimeVerified: boolean } };
    assert.equal(ctrRes.contract.schemaValid, true);
    assert.equal(ctrRes.contract.runtimeVerified, false);

    // 7. Create a REAL HTTP Scenario targeting the live ephemeral server's /api/v1/health
    const scnRes = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/scenarios`, {
        method: 'POST',
        headers: authHeaders,
        body: JSON.stringify({
          title: 'Live health endpoint returns 200 with Verprax signature',
          category: 'normal_operation',
          targetEnvironmentId: testEnv.id,
          httpMethod: 'GET',
          targetUrl: `${srv.baseUrl}/api/v1/health`,
          expectedStatus: 200,
          maxLatencyMs: 2000,
          expectedBodySubstring: '"brand":"Verprax"',
        }),
      })
    ).json()) as { scenario: { id: string; approved: boolean } };
    assert.equal(scnRes.scenario.approved, false);

    // Unapproved scenario must be blocked before execution
    const blockedRun = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/scenarios/${scnRes.scenario.id}/run`, {
        method: 'POST',
        headers: authHeaders,
      })
    ).json()) as { run: { status: string } };
    assert.equal(blockedRun.run.status, 'blocked');

    // Approve & execute REAL HTTP request
    await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/scenarios/${scnRes.scenario.id}/approve`, {
      method: 'POST',
      headers: authHeaders,
    });
    const liveRun = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/scenarios/${scnRes.scenario.id}/run`, {
        method: 'POST',
        headers: authHeaders,
      })
    ).json()) as { run: { status: string; durationMs: number }; httpStatus: number };
    assert.equal(liveRun.run.status, 'passed');
    assert.equal(liveRun.httpStatus, 200);
    assert.ok(liveRun.run.durationMs >= 0);

    // 8. Production Replay must be blocked server-side AND SSRF cloud metadata IP must be blocked
    const prodReplay = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/replay`, {
        method: 'POST',
        headers: authHeaders,
        body: JSON.stringify({
          sourceTraceId: '4bf92f3577b34da6a3ce929d0e0e4736',
          targetEnvironmentId: prodEnv.id,
          method: 'GET',
          targetUrl: `${srv.baseUrl}/api/v1/health`,
        }),
      })
    ).json()) as { run: { status: string; summary: string } };
    assert.equal(prodReplay.run.status, 'blocked');
    assert.match(prodReplay.run.summary, /Production replay is blocked/i);

    const ssrfReplay = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/replay`, {
        method: 'POST',
        headers: authHeaders,
        body: JSON.stringify({
          sourceTraceId: '4bf92f3577b34da6a3ce929d0e0e4736',
          targetEnvironmentId: testEnv.id,
          method: 'GET',
          targetUrl: 'http://169.254.169.254/latest/meta-data',
        }),
      })
    ).json()) as { run: { status: string; summary: string } };
    assert.equal(ssrfReplay.run.status, 'blocked');
    assert.match(ssrfReplay.run.summary, /SSRF guard blocked/i);

    // 9. Standard JSON-RPC 2.0 MCP endpoint (/mcp) using the real API token
    const mcpInit = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: `Bearer ${rawToken}`,
        },
        body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: {} }),
      })
    ).json()) as { result: { serverInfo: { name: string } } };
    assert.equal(mcpInit.result.serverInfo.name, 'verprax-mcp-server');

    const mcpList = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: `Bearer ${rawToken}`,
        },
        body: JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/list', params: {} }),
      })
    ).json()) as { result: { tools: Array<{ name: string }> } };
    assert.equal(mcpList.result.tools.length, 23);

    const mcpCall = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: `Bearer ${rawToken}`,
        },
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 3,
          method: 'tools/call',
          params: {
            name: 'verprax_project_overview',
            arguments: { project: 'core-billing' },
          },
        }),
      })
    ).json()) as {
      result: { structuredContent: { project: { slug: string }; observed_spans: number } };
    };
    assert.equal(mcpCall.result.structuredContent.project.slug, 'core-billing');
    assert.ok(mcpCall.result.structuredContent.observed_spans >= 2); // 1 OTLP + 1 live HTTP scenario span

    // 10. Revoking the API token immediately blocks further /mcp requests with 401
    await fetch(`${srv.baseUrl}/api/v1/tokens/${tokenRecord.id}`, {
      method: 'DELETE',
      headers: authHeaders,
    });
    const revokedMcp = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${rawToken}`,
      },
      body: JSON.stringify({ jsonrpc: '2.0', id: 4, method: 'tools/list' }),
    });
    assert.equal(revokedMcp.status, 401);
  } finally {
    await srv.close();
  }
});
