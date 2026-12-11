import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { smartTokenize } from './intelligence';

export interface WorkspaceProfile {
  workspaceSlug: string;
  name: string;
  rootPath: string;
  discoverySource: string;
  gitBranch: string | null;
  gitCommit: string | null;
  changedFiles: string[];
  languages: string[];
  frameworks: string[];
  buildTools: string[];
  testCommands: string[];
  contractFiles: string[];
  otelDetected: boolean;
  indexedAt: string;
}

const WORKSPACE_MARKERS = [
  '.git',
  'Cargo.toml',
  'package.json',
  'pyproject.toml',
  'go.mod',
  'pom.xml',
  'verprax.reality.yaml',
];

const IGNORED_DIRS = new Set([
  'node_modules',
  '.git',
  'dist',
  'target',
  '.next',
  '.playwright-cli',
  'data',
  '.ssh',
  '.aws',
  '.gnupg',
]);

export function isSecretFilePath(filePath: string): boolean {
  const normalized = filePath.replace(/\\/g, '/');
  const base = path.basename(normalized).toLowerCase();
  if (
    base === '.env' ||
    (base.startsWith('.env.') && !base.endsWith('.example') && !base.endsWith('.sample')) ||
    base === '.npmrc' ||
    base === '.netrc' ||
    base === '.pypirc' ||
    base === 'id_rsa' ||
    base === 'id_ed25519' ||
    base === 'credentials.json' ||
    base === 'secrets.yaml' ||
    base === 'secrets.yml' ||
    base.endsWith('.pem') ||
    base.endsWith('.key') ||
    base.endsWith('.p12') ||
    base.endsWith('.pfx')
  ) {
    return true;
  }
  const parts = normalized.toLowerCase().split('/');
  return parts.some((p) => p === '.ssh' || p === '.aws' || p === '.gnupg');
}

export function confineWorkspacePath(workspaceRoot: string, candidateRelative: string): string {
  if (isSecretFilePath(candidateRelative)) {
    throw new Error('Access denied: refusing to inspect secret, .env, or credential file.');
  }
  const canonicalRoot = fs.realpathSync(workspaceRoot);
  const resolved = path.resolve(canonicalRoot, candidateRelative);
  if (resolved !== canonicalRoot && !resolved.startsWith(`${canonicalRoot}${path.sep}`)) {
    throw new Error('Path traversal outside authorized workspace root denied.');
  }
  if (fs.existsSync(resolved)) {
    const realTarget = fs.realpathSync(resolved);
    if (realTarget !== canonicalRoot && !realTarget.startsWith(`${canonicalRoot}${path.sep}`)) {
      throw new Error('Symlink traversal outside authorized workspace root denied.');
    }
    if (isSecretFilePath(realTarget)) {
      throw new Error('Access denied: refusing to inspect secret, .env, or credential file.');
    }
    return realTarget;
  }
  return resolved;
}

export function readSafeWorkspaceFile(workspaceRoot: string, candidateRelative: string): string {
  const confined = confineWorkspacePath(workspaceRoot, candidateRelative);
  return fs.readFileSync(confined, 'utf8');
}

function findMarkerRoot(startDir: string, maxDepth = 4): string | null {
  let current = path.resolve(startDir);
  for (let i = 0; i <= maxDepth; i += 1) {
    if (WORKSPACE_MARKERS.some((m) => fs.existsSync(path.join(current, m)))) {
      return current;
    }
    const parent = path.dirname(current);
    if (parent === current) break;
    current = parent;
  }
  return null;
}

export function resolveWorkspaceRoot(options?: {
  mcpRoots?: string[];
  configuredCwd?: string;
}): { rootPath: string; discoverySource: string } {
  const mcpRoot = options?.mcpRoots?.[0];
  if (mcpRoot) {
    const cleaned = mcpRoot.replace(/^file:\/\//, '');
    if (fs.existsSync(cleaned) && fs.statSync(cleaned).isDirectory()) {
      return { rootPath: fs.realpathSync(cleaned), discoverySource: 'mcp_client_roots' };
    }
  }

  if (options?.configuredCwd && fs.existsSync(options.configuredCwd)) {
    const found = findMarkerRoot(options.configuredCwd) ?? options.configuredCwd;
    return { rootPath: fs.realpathSync(found), discoverySource: 'host_configured_cwd' };
  }

  const envRoot = process.env.VERPRAX_WORKSPACE_ROOT?.trim();
  if (envRoot && fs.existsSync(envRoot) && fs.statSync(envRoot).isDirectory()) {
    return { rootPath: fs.realpathSync(envRoot), discoverySource: 'env:VERPRAX_WORKSPACE_ROOT' };
  }

  const cwd = process.cwd();
  const discovered = findMarkerRoot(cwd);
  if (discovered) {
    return { rootPath: fs.realpathSync(discovered), discoverySource: 'local_marker_discovery' };
  }

  return { rootPath: fs.realpathSync(cwd), discoverySource: 'process_cwd' };
}

function runGitReadOnly(cwd: string, args: string[]): string | null {
  try {
    const out = execFileSync('git', args, {
      cwd,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
      timeout: 2000,
    }).trim();
    return out || null;
  } catch {
    return null;
  }
}

export function profileWorkspace(options?: {
  mcpRoots?: string[];
  configuredCwd?: string;
}): WorkspaceProfile {
  const { rootPath, discoverySource } = resolveWorkspaceRoot(options);
  const name = path.basename(rootPath) || 'workspace';
  const workspaceSlug =
    name
      .toLowerCase()
      .replace(/[^a-z0-9-]+/g, '-')
      .replace(/^-|-$/g, '') || 'workspace';

  const languages: string[] = [];
  const frameworks: string[] = [];
  const buildTools: string[] = [];
  const testCommands: string[] = [];
  const contractFiles: string[] = [];
  let otelDetected = false;

  if (fs.existsSync(path.join(rootPath, 'Cargo.toml'))) {
    languages.push('Rust');
    buildTools.push('cargo');
    testCommands.push('cargo test');
    try {
      const cargoToml = readSafeWorkspaceFile(rootPath, 'Cargo.toml');
      if (cargoToml.includes('axum')) frameworks.push('Axum');
      if (cargoToml.includes('rmcp')) frameworks.push('RMCP');
      if (cargoToml.includes('sqlx')) frameworks.push('SQLx');
      if (cargoToml.includes('opentelemetry')) otelDetected = true;
    } catch {
      // ignore unreadable manifest
    }
  }

  if (fs.existsSync(path.join(rootPath, 'package.json'))) {
    languages.push('TypeScript / JavaScript');
    buildTools.push('npm');
    try {
      const pkg = JSON.parse(readSafeWorkspaceFile(rootPath, 'package.json')) as {
        dependencies?: Record<string, string>;
        devDependencies?: Record<string, string>;
        scripts?: Record<string, string>;
      };
      const allDeps = { ...(pkg.dependencies ?? {}), ...(pkg.devDependencies ?? {}) };
      if (allDeps.express) frameworks.push('Express');
      if (allDeps.react) frameworks.push('React');
      if (allDeps.next) frameworks.push('Next.js');
      if (Object.keys(allDeps).some((k) => k.includes('opentelemetry'))) otelDetected = true;
      if (pkg.scripts?.test) testCommands.push('npm test');
      if (pkg.scripts?.lint) testCommands.push('npm run lint');
      if (pkg.scripts?.build) testCommands.push('npm run build');
    } catch {
      // ignore malformed package.json
    }
  }

  if (
    fs.existsSync(path.join(rootPath, 'pyproject.toml')) ||
    fs.existsSync(path.join(rootPath, 'requirements.txt'))
  ) {
    languages.push('Python');
    testCommands.push('pytest');
  }

  if (fs.existsSync(path.join(rootPath, 'go.mod'))) {
    languages.push('Go');
    buildTools.push('go');
    testCommands.push('go test ./...');
  }

  // Discover Reality Contracts safely inside root
  if (fs.existsSync(path.join(rootPath, 'verprax.reality.yaml'))) {
    contractFiles.push('verprax.reality.yaml');
  }
  for (const dir of ['contracts', '.verprax/contracts']) {
    const abs = path.join(rootPath, dir);
    if (fs.existsSync(abs) && fs.statSync(abs).isDirectory()) {
      for (const entry of fs.readdirSync(abs)) {
        const rel = path.join(dir, entry);
        if (!isSecretFilePath(rel) && /\.(ya?ml)$/i.test(entry)) {
          contractFiles.push(rel);
        }
      }
    }
  }

  const gitBranch = runGitReadOnly(rootPath, ['rev-parse', '--abbrev-ref', 'HEAD']);
  const gitCommit = runGitReadOnly(rootPath, ['rev-parse', '--short', 'HEAD']);
  const statusOut = runGitReadOnly(rootPath, ['status', '--porcelain']);
  const changedFiles = statusOut
    ? statusOut
        .split('\n')
        .map((line) => line.slice(3).trim())
        .filter((f) => Boolean(f) && !isSecretFilePath(f))
        .slice(0, 40)
    : [];

  return {
    workspaceSlug,
    name,
    rootPath,
    discoverySource,
    gitBranch,
    gitCommit,
    changedFiles,
    languages,
    frameworks,
    buildTools,
    testCommands,
    contractFiles,
    otelDetected,
    indexedAt: new Date().toISOString(),
  };
}

/**
 * Bounded, secret-safe, symlink-safe multi-token file search inside workspaceRoot.
 */
export function findRelevantWorkspaceFiles(
  workspaceRoot: string,
  query: string,
  limit = 15,
): string[] {
  const tokens = smartTokenize(query);
  const maxItems = Math.min(Math.max(limit, 1), 50);
  const scored: Array<{ score: number; rel: string }> = [];
  let visited = 0;

  const walk = (dir: string, depth: number) => {
    if (depth > 5 || visited > 800) return;
    let entries: fs.Dirent[];
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const ent of entries) {
      visited += 1;
      if (visited > 800) break;
      if (ent.isSymbolicLink()) continue;
      if (IGNORED_DIRS.has(ent.name)) continue;
      const abs = path.join(dir, ent.name);
      const rel = path.relative(workspaceRoot, abs).replace(/\\/g, '/');
      if (isSecretFilePath(rel)) continue;
      if (ent.isDirectory()) {
        walk(abs, depth + 1);
      } else if (ent.isFile()) {
        if (tokens.length === 0) {
          scored.push({ score: 1, rel });
        } else {
          const lower = rel.toLowerCase();
          let score = 0;
          for (const t of tokens) {
            if (lower.includes(t)) score += 1;
          }
          if (score > 0) {
            scored.push({ score, rel });
          }
        }
      }
    }
  };

  walk(workspaceRoot, 0);
  scored.sort((a, b) => b.score - a.score || a.rel.localeCompare(b.rel));
  return scored.slice(0, maxItems).map((s) => s.rel);
}
