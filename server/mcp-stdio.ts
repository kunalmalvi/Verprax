import readline from 'node:readline';
import { hashApiToken, type AuthenticatedPrincipal } from './auth';
import { VerpraxDatabase } from './db';
import { handleMcpJsonRpc } from './mcp';

export async function processStdioLine(
  db: VerpraxDatabase,
  principal: AuthenticatedPrincipal,
  rawLine: string,
): Promise<string | null> {
  const trimmed = rawLine.trim();
  if (!trimmed) return null;

  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return JSON.stringify({
      jsonrpc: '2.0',
      id: null,
      error: { code: -32700, message: 'Parse error: invalid JSON on STDIO line' },
    });
  }

  const response = await handleMcpJsonRpc(db, principal, parsed);
  return response ? JSON.stringify(response) : null;
}

function resolveStdioPrincipal(db: VerpraxDatabase): AuthenticatedPrincipal | null {
  const rawToken = (process.env.VERPRAX_API_TOKEN ?? '').trim();
  if (rawToken) {
    const tokenRow = db.verifyApiTokenHash(hashApiToken(rawToken));
    if (!tokenRow) {
      process.stderr.write('Verprax STDIO MCP error: VERPRAX_API_TOKEN is invalid or revoked.\n');
      return null;
    }
    return {
      kind: 'api_token',
      actor: `stdio:${tokenRow.name}`,
      scopes: tokenRow.scopes,
      projectScope: tokenRow.projectId,
    };
  }

  // Local host-managed STDIO requires zero separate user login by design.
  return {
    kind: 'session',
    actor: 'stdio:local-harness',
    scopes: ['*'],
    projectScope: process.env.VERPRAX_PROJECT_ID?.trim() || null,
  };
}

async function runStdioServer() {
  const db = new VerpraxDatabase();
  const principal = resolveStdioPrincipal(db);
  if (!principal) {
    db.close();
    process.exit(1);
  }

  process.stderr.write(`Verprax headless STDIO MCP server ready (actor=${principal.actor}).\n`);

  const rl = readline.createInterface({
    input: process.stdin,
    crlfDelay: Infinity,
  });

  for await (const line of rl) {
    const out = await processStdioLine(db, principal, line);
    if (out) {
      process.stdout.write(`${out}\n`);
    }
  }

  db.close();
}

const isDirectRun =
  process.argv[1] &&
  (process.argv[1].endsWith('mcp-stdio.ts') || process.argv[1].endsWith('mcp-stdio.js'));

if (isDirectRun) {
  runStdioServer().catch((err) => {
    process.stderr.write(
      `Verprax STDIO MCP fatal error: ${err instanceof Error ? err.message : String(err)}\n`,
    );
    process.exit(1);
  });
}
