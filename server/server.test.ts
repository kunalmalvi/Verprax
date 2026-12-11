import test from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import { createApp } from '../server';
import { isSecretFilePath } from './workspace';
import { STARTER_CONTRACT_TEMPLATE } from '../src/engine/contractTemplate';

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

test('zero-touch local-first autonomous MCP server: instructions, 31 tools, workspace auto-discovery, verification provenance, scenario preparation, resources, prompts, and security boundaries', async () => {
  const srv = await startEphemeralServer();
  try {
    // 1. Discovery manifest advertises headless local-first STDIO + Streamable HTTP
    const wellKnownRes = await fetch(`${srv.baseUrl}/.well-known/mcp.json`);
    assert.equal(wellKnownRes.status, 200);
    const manifest = (await wellKnownRes.json()) as {
      name: string;
      version: string;
      mode: string;
      primaryTransport: string;
      serverInstructionsSupported: boolean;
      zeroLoginLocalStdio: boolean;
      transports: {
        stdio: { command: string; args: string[] };
        streamableHttp: { endpoint: string };
      };
      protocolVersions: string[];
    };
    assert.equal(manifest.name, 'verprax-mcp-server');
    assert.equal(manifest.version, '0.2.0');
    assert.equal(manifest.mode, 'headless_local_first');
    assert.equal(manifest.primaryTransport, 'stdio');
    assert.equal(manifest.serverInstructionsSupported, true);
    assert.equal(manifest.zeroLoginLocalStdio, true);
    assert.equal(manifest.transports.stdio.command, 'verprax');
    assert.equal(manifest.transports.streamableHttp.endpoint, `${srv.baseUrl}/mcp`);
    assert.ok(manifest.protocolVersions.includes('2025-06-18'));

    // 2. Zero-touch local initialize works WITHOUT login when unclaimed and delivers server-wide instructions
    const initRes = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-06-18',
          capabilities: {},
          clientInfo: { name: 'autonomous-harness', version: '1.0.0' },
        },
      }),
    });
    assert.equal(initRes.status, 200);
    const sessionId = initRes.headers.get('mcp-session-id');
    assert.ok(sessionId && sessionId.startsWith('vpxs_'));
    const initJson = (await initRes.json()) as {
      result: {
        protocolVersion: string;
        instructions: string;
        serverInfo: { name: string; version: string };
      };
    };
    assert.equal(initJson.result.protocolVersion, '2025-06-18');
    assert.equal(initJson.result.serverInfo.name, 'verprax-mcp-server');
    assert.match(initJson.result.instructions, /Verprax/i);
    assert.match(initJson.result.instructions, /verprax_get_workspace_context/);

    const mcpHeaders = {
      'Content-Type': 'application/json',
      'Mcp-Session-Id': sessionId,
      'MCP-Protocol-Version': '2025-06-18',
    };

    // 3. tools/list returns all 31 autonomous tools with strict additionalProperties: false and annotations
    const toolsRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/list' }),
      })
    ).json()) as {
      result: {
        tools: Array<{
          name: string;
          inputSchema: { additionalProperties?: boolean };
          annotations: { readOnlyHint: boolean };
        }>;
      };
    };
    assert.equal(toolsRes.result.tools.length, 31);
    assert.ok(
      toolsRes.result.tools.every(
        (t) =>
          t.name.startsWith('verprax_') &&
          t.inputSchema.additionalProperties === false &&
          typeof t.annotations.readOnlyHint === 'boolean',
      ),
    );

    // 4. Zero-input automatic workspace discovery (no project_id / environment_id required)
    const wsCtx = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 3,
          method: 'tools/call',
          params: { name: 'verprax_get_workspace_context', arguments: {} },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: {
          workspace: { identified: boolean; slug: string; languages: string[]; test_commands: string[] };
        };
      };
    };
    assert.equal(wsCtx.result.isError, false);
    assert.equal(wsCtx.result.structuredContent.workspace.identified, true);
    assert.ok(wsCtx.result.structuredContent.workspace.slug.length > 0);
    assert.ok(wsCtx.result.structuredContent.workspace.languages.length > 0);

    // 5. Autonomous change analysis, verification plan, and failure investigation with minimal input
    const analyzeRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 4,
          method: 'tools/call',
          params: {
            name: 'verprax_analyze_change',
            arguments: { changed_files: ['server/mcp.ts'] },
          },
        }),
      })
    ).json()) as { result: { isError: boolean; structuredContent: { status: string } } };
    assert.equal(analyzeRes.result.isError, false);
    assert.equal(analyzeRes.result.structuredContent.status, 'success');

    const planRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 5,
          method: 'tools/call',
          params: { name: 'verprax_get_verification_plan', arguments: {} },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: { recommended_commands: string[] };
      };
    };
    assert.equal(planRes.result.isError, false);
    assert.ok(Array.isArray(planRes.result.structuredContent.recommended_commands));
    assert.ok(planRes.result.structuredContent.recommended_commands.length >= 1);

    // 6. Recording harness verification result automatically redacts embedded secrets and updates completion evidence
    const recRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 6,
          method: 'tools/call',
          params: {
            name: 'verprax_record_verification_result',
            arguments: {
              command_or_scenario: 'npm test',
              status: 'passed',
              exit_code: 0,
              duration_ms: 420,
              summary: 'Verified login handler for alice@example.com with Bearer secret-token-12345',
              output_excerpt: 'Authorization: Bearer top-secret-token-xyz\nPASS 12/12',
              affected_files: ['server/mcp.ts'],
            },
          },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: {
          status: string;
          verification_id: string;
          evidence_class: string;
          redacted_fields: string[];
        };
      };
    };
    assert.equal(recRes.result.isError, false);
    assert.equal(recRes.result.structuredContent.status, 'recorded');
    assert.equal(recRes.result.structuredContent.evidence_class, 'harness_reported');
    assert.ok(recRes.result.structuredContent.redacted_fields.length >= 2);

    // 6b. Verification with artifact_refs + artifact_sha256 upgrades provenance to artifact_correlated
    const artifactRecRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 61,
          method: 'tools/call',
          params: {
            name: 'verprax_record_verification_result',
            arguments: {
              command_or_scenario: 'cargo test --workspace',
              status: 'passed',
              exit_code: 0,
              duration_ms: 810,
              summary: 'Workspace tests passed with junit artifact',
              artifact_refs: ['target/junit.xml'],
              artifact_sha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
            },
          },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: { evidence_class: string; artifact_correlated: boolean };
      };
    };
    assert.equal(artifactRecRes.result.isError, false);
    assert.equal(artifactRecRes.result.structuredContent.evidence_class, 'artifact_correlated');
    assert.equal(artifactRecRes.result.structuredContent.artifact_correlated, true);

    // 6c. verprax_prepare_scenario_execution unconditionally blocks production and safely prepares local
    const prodPrepare = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 62,
          method: 'tools/call',
          params: {
            name: 'verprax_prepare_scenario_execution',
            arguments: { environment: 'production' },
          },
        }),
      })
    ).json()) as { result: { isError: boolean; structuredContent: { status: string } } };
    assert.equal(prodPrepare.result.isError, true);
    assert.equal(prodPrepare.result.structuredContent.status, 'blocked');

    const localPrepare = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 63,
          method: 'tools/call',
          params: {
            name: 'verprax_prepare_scenario_execution',
            arguments: { environment: 'local' },
          },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: { status: string; executed_by_verprax: boolean };
      };
    };
    assert.equal(localPrepare.result.isError, false);
    assert.equal(localPrepare.result.structuredContent.status, 'prepared_for_harness_execution');
    assert.equal(localPrepare.result.structuredContent.executed_by_verprax, false);

    const evidenceRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 7,
          method: 'tools/call',
          params: { name: 'verprax_get_completion_evidence', arguments: {} },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: {
          evidence_supports_completion_claim: boolean;
          provenance_breakdown: {
            artifact_correlated_verifications: number;
            harness_reported_verifications: number;
          };
          verified_with_observed_evidence: Array<{ id: string; summary: string; evidence_class: string }>;
        };
      };
    };
    assert.equal(evidenceRes.result.isError, false);
    assert.equal(evidenceRes.result.structuredContent.evidence_supports_completion_claim, true);
    assert.equal(evidenceRes.result.structuredContent.provenance_breakdown.artifact_correlated_verifications, 1);
    assert.equal(evidenceRes.result.structuredContent.provenance_breakdown.harness_reported_verifications, 1);
    assert.ok(evidenceRes.result.structuredContent.verified_with_observed_evidence.length >= 2);
    const harnessEntry = evidenceRes.result.structuredContent.verified_with_observed_evidence.find(
      (e) => e.evidence_class === 'harness_reported',
    )!;
    assert.ok(harnessEntry);
    assert.doesNotMatch(harnessEntry.summary, /secret-token-12345/);
    assert.doesNotMatch(harnessEntry.summary, /alice@example\.com/);

    const invRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 8,
          method: 'tools/call',
          params: {
            name: 'verprax_investigate_failure',
            arguments: { query: 'authentication session timeout' },
          },
        }),
      })
    ).json()) as { result: { isError: boolean; structuredContent: { status: string } } };
    assert.equal(invRes.result.isError, false);
    assert.equal(invRes.result.structuredContent.status, 'success');

    // 7. Resources (7 active workspace resources + 1 trace URI template = 8) & 7 autonomous prompts
    const tplRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 9, method: 'resources/templates/list' }),
      })
    ).json()) as { result: { resourceTemplates: Array<{ uriTemplate: string }> } };
    assert.equal(tplRes.result.resourceTemplates.length, 8);

    const wsResource = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 10,
          method: 'resources/read',
          params: { uri: 'verprax://workspace/overview' },
        }),
      })
    ).json()) as { result: { contents: Array<{ text: string }> } };
    assert.match(wsResource.result.contents[0].text, /"workspace"/);

    const promptsList = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 11, method: 'prompts/list' }),
      })
    ).json()) as { result: { prompts: Array<{ name: string }> } };
    assert.equal(promptsList.result.prompts.length, 7);
    assert.ok(promptsList.result.prompts.some((p) => p.name === 'investigate_bug'));

    const promptGet = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 12,
          method: 'prompts/get',
          params: { name: 'investigate_bug', arguments: { symptom: '500 on checkout' } },
        }),
      })
    ).json()) as { result: { messages: Array<{ content: { text: string } }> } };
    assert.ok(promptGet.result.messages.length >= 1);
    assert.match(promptGet.result.messages[0].content.text, /500 on checkout/);

    // 8. Security: Path traversal & secret file access strictly blocked
    const traversalRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 13,
          method: 'tools/call',
          params: {
            name: 'verprax_get_relevant_context',
            arguments: { file_path: '../../etc/passwd' },
          },
        }),
      })
    ).json()) as { result: { isError: boolean; structuredContent: { status: string } } };
    assert.equal(traversalRes.result.isError, true);
    assert.equal(traversalRes.result.structuredContent.status, 'blocked');

    const secretFileRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 14,
          method: 'tools/call',
          params: {
            name: 'verprax_get_relevant_context',
            arguments: { file_path: '.env' },
          },
        }),
      })
    ).json()) as { result: { isError: boolean; structuredContent: { status: string } } };
    assert.equal(secretFileRes.result.isError, true);
    assert.equal(secretFileRes.result.structuredContent.status, 'blocked');

    assert.equal(isSecretFilePath('.env'), true);
    assert.equal(isSecretFilePath('.env.local'), true);
    assert.equal(isSecretFilePath('certs/id_rsa'), true);
    assert.equal(isSecretFilePath('.aws/credentials'), true);
    assert.equal(isSecretFilePath('.env.example'), false);
  } finally {
    await srv.close();
  }
});

test('claimed-auth security & full OTLP / scenario / replay / MCP Streamable HTTP lifecycle', async () => {
  const srv = await startEphemeralServer();
  try {
    // 1. Starts unclaimed; protected /api/v1/projects rejects unauthenticated requests with 401
    const statusRes = await fetch(`${srv.baseUrl}/api/v1/auth/status`);
    assert.equal(statusRes.status, 200);
    const statusBody = (await statusRes.json()) as { initialized: boolean; mode: string };
    assert.equal(statusBody.initialized, false);
    assert.equal(statusBody.mode, 'unclaimed_first_run');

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

    // 3. Register a project with 127.0.0.1 explicitly allowlisted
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
    const testEnv = environments.find((e) => e.kind === 'testing')!;
    const prodEnv = environments.find((e) => e.kind === 'production')!;
    assert.equal(prodEnv.replayPermitted, false);

    // 4. Issue a vpx_ API token and ingest OTLP resourceSpans to /v1/traces with redaction + dedup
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

    const ingest2 = (await (
      await fetch(`${srv.baseUrl}/v1/traces`, {
        method: 'POST',
        headers: otlpHeaders,
        body: JSON.stringify(otlpPayload),
      })
    ).json()) as { accepted: number; deduplicated: number };
    assert.equal(ingest2.accepted, 0);
    assert.equal(ingest2.deduplicated, 1);

    // 5. Reality Contract schema validation must NEVER mark runtimeVerified = true
    const ctrRes = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/contracts`, {
        method: 'POST',
        headers: authHeaders,
        body: JSON.stringify({ rawYaml: STARTER_CONTRACT_TEMPLATE }),
      })
    ).json()) as { contract: { schemaValid: boolean; runtimeVerified: boolean } };
    assert.equal(ctrRes.contract.schemaValid, true);
    assert.equal(ctrRes.contract.runtimeVerified, false);

    // 6. Real HTTP Scenario approval gate + execution + Production Replay & SSRF blocks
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
          expectedBodySubstring: '"service":"Verprax"',
        }),
      })
    ).json()) as { scenario: { id: string; approved: boolean } };
    assert.equal(scnRes.scenario.approved, false);

    const blockedRun = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/scenarios/${scnRes.scenario.id}/run`, {
        method: 'POST',
        headers: authHeaders,
      })
    ).json()) as { run: { status: string } };
    assert.equal(blockedRun.run.status, 'blocked');

    await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/scenarios/${scnRes.scenario.id}/approve`, {
      method: 'POST',
      headers: authHeaders,
    });
    const liveRun = (await (
      await fetch(`${srv.baseUrl}/api/v1/projects/${project.id}/scenarios/${scnRes.scenario.id}/run`, {
        method: 'POST',
        headers: authHeaders,
      })
    ).json()) as { run: { status: string }; httpStatus: number };
    assert.equal(liveRun.run.status, 'passed');
    assert.equal(liveRun.httpStatus, 200);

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

    // 7. Safe CORS + Once auth is claimed, unauthenticated /mcp MUST return 401 + WWW-Authenticate: Bearer
    const goodCors = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'OPTIONS',
      headers: { Origin: 'http://localhost:3000' },
    });
    assert.equal(goodCors.status, 204);
    assert.equal(goodCors.headers.get('access-control-allow-origin'), 'http://localhost:3000');

    const badCors = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'OPTIONS',
      headers: { Origin: 'https://evil.example' },
    });
    assert.equal(badCors.status, 403);

    const unauthMcp = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 0, method: 'ping' }),
    });
    assert.equal(unauthMcp.status, 401);
    assert.match(unauthMcp.headers.get('www-authenticate') ?? '', /Bearer/i);

    // 8. Authenticated Streamable HTTP session lifecycle, trace resource read, SSE, DELETE, revocation
    const mcpInitRes = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${rawToken}`,
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-06-18',
          capabilities: {},
          clientInfo: { name: 'test-harness', version: '1.0.0' },
        },
      }),
    });
    assert.equal(mcpInitRes.status, 200);
    const mcpSessionId = mcpInitRes.headers.get('mcp-session-id')!;
    const mcpSessionHeaders = {
      'Content-Type': 'application/json',
      Authorization: `Bearer ${rawToken}`,
      'Mcp-Session-Id': mcpSessionId,
      'MCP-Protocol-Version': '2025-06-18',
    };

    const notifRes = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'POST',
      headers: mcpSessionHeaders,
      body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
    });
    assert.equal(notifRes.status, 202);

    const traceRead = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpSessionHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 23,
          method: 'resources/read',
          params: {
            uri: 'verprax://projects/core-billing/traces/4bf92f3577b34da6a3ce929d0e0e4736',
          },
        }),
      })
    ).json()) as { result: { contents: Array<{ text: string }> } };
    assert.match(traceRead.result.contents[0].text, /billing-gateway/);

    const sseController = new AbortController();
    const getSse = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'GET',
      headers: {
        Authorization: `Bearer ${rawToken}`,
        Accept: 'text/event-stream',
        'Mcp-Session-Id': mcpSessionId,
      },
      signal: sseController.signal,
    });
    assert.equal(getSse.status, 200);
    const firstChunk = await getSse.body!.getReader().read();
    assert.match(new TextDecoder().decode(firstChunk.value), /verprax-mcp-stream-ready/);
    sseController.abort();

    const delSession = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'DELETE',
      headers: mcpSessionHeaders,
    });
    assert.equal(delSession.status, 204);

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

test('STDIO MCP transport works with zero login and delivers server instructions + 31 autonomous tools', async () => {
  const { VerpraxDatabase } = await import('./db');
  const { processStdioLine } = await import('./mcp-stdio');

  const db = new VerpraxDatabase(':memory:');
  try {
    const principal = {
      kind: 'session' as const,
      actor: 'stdio:local-harness',
      scopes: ['*'],
      projectScope: null,
    };

    const initOut = await processStdioLine(
      db,
      principal,
      JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: { protocolVersion: '2025-06-18', capabilities: {} },
      }),
    );
    assert.ok(initOut);
    const initParsed = JSON.parse(initOut) as {
      result: { protocolVersion: string; instructions: string; serverInfo: { name: string } };
    };
    assert.equal(initParsed.result.protocolVersion, '2025-06-18');
    assert.equal(initParsed.result.serverInfo.name, 'verprax-mcp-server');
    assert.match(initParsed.result.instructions, /Verprax/i);

    const notifOut = await processStdioLine(
      db,
      principal,
      JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
    );
    assert.equal(notifOut, null);

    const pingOut = await processStdioLine(
      db,
      principal,
      JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'ping' }),
    );
    assert.ok(pingOut);
    assert.deepEqual(JSON.parse(pingOut).result, {});

    const toolsOut = await processStdioLine(
      db,
      principal,
      JSON.stringify({ jsonrpc: '2.0', id: 3, method: 'tools/list' }),
    );
    assert.ok(toolsOut);
    assert.equal(JSON.parse(toolsOut).result.tools.length, 31);

    const wsOut = await processStdioLine(
      db,
      principal,
      JSON.stringify({
        jsonrpc: '2.0',
        id: 4,
        method: 'tools/call',
        params: { name: 'verprax_get_workspace_context', arguments: {} },
      }),
    );
    assert.ok(wsOut);
    const wsParsed = JSON.parse(wsOut) as {
      result: { isError: boolean; structuredContent: { workspace: { identified: boolean } } };
    };
    assert.equal(wsParsed.result.isError, false);
    assert.equal(wsParsed.result.structuredContent.workspace.identified, true);
  } finally {
    db.close();
  }
});

test('smart MCP intelligence & strict protocol properness: schema validation, blast radius/risk scoring, root-cause ranking, on-disk SHA-256 corroboration, and memory resolution', async () => {
  const srv = await startEphemeralServer();
  try {
    const initRes = await fetch(`${srv.baseUrl}/mcp`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-06-18',
          capabilities: {},
          clientInfo: { name: 'smart-harness', version: '1.0.0' },
        },
      }),
    });
    const sessionId = initRes.headers.get('mcp-session-id')!;
    const mcpHeaders = {
      'Content-Type': 'application/json',
      'Mcp-Session-Id': sessionId,
      'MCP-Protocol-Version': '2025-06-18',
    };

    // 1. Strict runtime argument validation rejects unknown properties (additionalProperties: false) & invalid enums
    const invalidArgRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 101,
          method: 'tools/call',
          params: {
            name: 'verprax_record_verification_result',
            arguments: {
              command_or_scenario: 'npm test',
              status: 'invalid_status',
              summary: 'Test',
              approved: true,
            },
          },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        content: Array<{ text: string }>;
        structuredContent: { status: string; validation_errors: string[] };
      };
    };
    assert.equal(invalidArgRes.result.isError, true);
    assert.equal(invalidArgRes.result.structuredContent.status, 'invalid_arguments');
    assert.ok(invalidArgRes.result.structuredContent.validation_errors.length >= 2);
    assert.match(invalidArgRes.result.content[0].text, /invalid_arguments/);

    // 2. Analyze change computes blast radius, risk score, and targeted test commands
    const changeRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 102,
          method: 'tools/call',
          params: {
            name: 'verprax_analyze_change',
            arguments: { changed_files: ['server/intelligence.ts'] },
          },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: {
          blast_radius_files: string[];
          risk_assessment: { risk_level: string; risk_score: number; risk_factors: string[] };
          recommended_test_commands: string[];
        };
      };
    };
    assert.equal(changeRes.result.isError, false);
    assert.ok(changeRes.result.structuredContent.blast_radius_files.includes('server/mcp.ts'));
    assert.ok(changeRes.result.structuredContent.risk_assessment.risk_score > 0);
    assert.equal(
      changeRes.result.structuredContent.recommended_test_commands[0],
      'npx --yes tsx --test server/intelligence.test.ts',
    );

    // 3. Record failure, then verify root-cause hypothesis ranking & memory auto-resolution on pass
    const failRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 103,
          method: 'tools/call',
          params: {
            name: 'verprax_record_verification_result',
            arguments: {
              command_or_scenario: 'npx --yes tsx --test server/intelligence.test.ts',
              status: 'failed',
              exit_code: 1,
              summary: 'smartTokenize failed on camelCase',
              affected_files: ['server/intelligence.ts'],
            },
          },
        }),
      })
    ).json()) as { result: { isError: boolean } };
    assert.equal(failRes.result.isError, false);

    const invRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 104,
          method: 'tools/call',
          params: {
            name: 'verprax_investigate_failure',
            arguments: { query: 'smartTokenize camelCase' },
          },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: {
          root_cause_hypotheses: {
            untrusted_data_notice: string;
            data: Array<{ candidate_file: string; confidence: string }>;
          };
          code_hits: { data: Array<{ path: string; line: number }> };
        };
      };
    };
    assert.equal(invRes.result.isError, false);
    assert.match(invRes.result.structuredContent.root_cause_hypotheses.untrusted_data_notice, /UNTRUSTED OBSERVED DATA/);
    assert.ok(
      invRes.result.structuredContent.root_cause_hypotheses.data.some(
        (h) => h.candidate_file === 'server/intelligence.ts',
      ),
    );
    assert.ok(invRes.result.structuredContent.code_hits.data.length >= 1);

    // 4. Real on-disk workspace artifact SHA-256 corroboration & mismatch rejection (using package.json)
    const mismatchRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 105,
          method: 'tools/call',
          params: {
            name: 'verprax_record_verification_result',
            arguments: {
              command_or_scenario: 'npx --yes tsx --test server/intelligence.test.ts',
              status: 'passed',
              exit_code: 0,
              summary: 'Passed with wrong sha256 claim',
              affected_files: ['server/intelligence.ts'],
              artifact_refs: ['package.json'],
              artifact_sha256: '0'.repeat(64),
            },
          },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: {
          evidence_class: string;
          artifact_verification_status: string;
        };
      };
    };
    assert.equal(mismatchRes.result.isError, false);
    assert.equal(mismatchRes.result.structuredContent.evidence_class, 'harness_reported');
    assert.equal(mismatchRes.result.structuredContent.artifact_verification_status, 'sha256_mismatch');

    const diskVerifiedRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 106,
          method: 'tools/call',
          params: {
            name: 'verprax_record_verification_result',
            arguments: {
              command_or_scenario: 'npx --yes tsx --test server/intelligence.test.ts',
              status: 'passed',
              exit_code: 0,
              summary: 'Passed and corroborated on disk',
              affected_files: ['server/intelligence.ts'],
              artifact_refs: ['package.json'],
            },
          },
        }),
      })
    ).json()) as {
      result: {
        isError: boolean;
        structuredContent: {
          evidence_class: string;
          artifact_verification_status: string;
          verified_artifact_sha256: string;
        };
      };
    };
    assert.equal(diskVerifiedRes.result.isError, false);
    assert.equal(diskVerifiedRes.result.structuredContent.evidence_class, 'artifact_correlated');
    assert.equal(diskVerifiedRes.result.structuredContent.artifact_verification_status, 'verified_on_disk');
    assert.equal(diskVerifiedRes.result.structuredContent.verified_artifact_sha256.length, 64);

    // 5. Verify behavioural memory auto-resolved the failure and recorded verified_fix
    const memRes = (await (
      await fetch(`${srv.baseUrl}/mcp`, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 107,
          method: 'tools/call',
          params: {
            name: 'verprax_search_behaviour_memory',
            arguments: { query: 'intelligence.test.ts' },
          },
        }),
      })
    ).json()) as {
      result: {
        structuredContent: {
          entries: Array<{ kind: string; stale: boolean }>;
        };
      };
    };
    assert.ok(memRes.result.structuredContent.entries.some((e) => e.kind === 'resolved_failure' && e.stale));
    assert.ok(memRes.result.structuredContent.entries.some((e) => e.kind === 'verified_fix' && !e.stale));
  } finally {
    await srv.close();
  }
});
