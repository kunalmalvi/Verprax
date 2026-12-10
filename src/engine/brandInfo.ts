export const BRAND_METADATA = {
  name: 'Verprax',
  slug: 'verprax',
  abbreviation: 'VPX',
  pronunciation: 'VER-praks',
  tagline: 'Autonomous Runtime Intelligence for AI Coding Agents',
  repositoryUrl: 'https://github.com/kunalmalvi/Verprax',
  cliCommand: 'verprax',
  mcpPrefix: 'verprax_',
  envPrefix: 'VERPRAX_',
  defaultContractFile: 'verprax.reality.yaml',
  provisionalNotice:
    'Preliminary web & registry screening passed with zero exact-name conflicts (36 candidates screened). Formal RDAP domain lookup and WIPO / IP India trademark counsel review required before commercial launch.',
};

export const STARTER_CONTRACT_TEMPLATE = `schema_version: "1.0"

contract:
  id: "service-health-contract"
  name: "Service Health & Redaction Invariant"
  version: 1
  description: "Verifies core endpoint responsiveness and strict redaction of sensitive headers."

scope:
  services:
    - api-gateway
  environments:
    - test
    - staging

requirements:
  - id: "health-endpoint-ok"
    preconditions:
      - "Target environment is running and host is present in the project replay allowlist."
    actions:
      - operation: "GET /api/v1/health"
    expected:
      - "Returns HTTP 200 within configured latency threshold."
    prohibited:
      - "Authorization headers or tokens appear unredacted in telemetry."
    severity: "high"

verification:
  methods:
    - api
    - state_assertion`;

export const BRAND_SCREENING_SUMMARY = [
  { rank: 1, name: 'Verprax', pronunciation: 'VER-praks', score: 94, status: 'Selected Provisional Brand', notes: 'Latin veritas + Greek praxis. Zero exact web, GitHub, crates.io, npm, PyPI, or .com/.dev/.io/.app conflicts.' },
  { rank: 2, name: 'Ontevik', pronunciation: 'on-TEH-vik', score: 89, status: 'Runner-up #2', notes: 'Greek ontos + evidence/live. Zero exact public web or registry matches.' },
  { rank: 3, name: 'Praxev', pronunciation: 'PRAK-sev', score: 83, status: 'Runner-up #3', notes: 'Clean exact-name search, moderate phonetic proximity to praxiv.in.' },
  { rank: 4, name: 'Verakt', pronunciation: 'VEH-rakt', score: 80, status: 'Survived', notes: 'Clean code registries; phonetic proximity to Class 42 Veratek.' },
  { rank: 5, name: 'Tervik', pronunciation: 'TER-vik', score: 79, status: 'Survived', notes: 'No major software conflicts; occasional fictional usage.' },
];

export const RUST_WORKSPACE_MANIFEST = [
  { path: 'brand/brand.toml', kind: 'Brand Config', responsibility: 'Single source of truth for Verprax naming, binary name, repository URL, MCP namespace, and Reality Contract filename.' },
  { path: 'crates/brand', kind: 'Rust Crate', responsibility: 'Compile-time loader and startup validator for brand/brand.toml eliminating hardcoded brand sprawl.' },
  { path: 'crates/domain', kind: 'Rust Crate', responsibility: 'Framework-independent domain types: WorkspaceId, 7-level EvidenceClass, UntrustedEvidenceEnvelope, BehaviourGraph, VerificationRecord.' },
  { path: 'crates/security', kind: 'Rust Crate', responsibility: 'Default-deny redaction, secret-file exclusion, production read-only lock, SSRF host guard, canonical path confinement.' },
  { path: 'crates/workspace', kind: 'Rust Crate', responsibility: 'Canonical root_path workspace discovery, monorepo detection, git diff/branch awareness, bounded non-secret file search.' },
  { path: 'crates/telemetry', kind: 'Rust Crate', responsibility: 'Loopback-only OTLP/HTTP JSON receiver (POST /v1/traces), span normalization, redaction, and SHA-256 deduplication.' },
  { path: 'crates/intelligence', kind: 'Rust Crate', responsibility: 'Workflow discovery, behaviour graph, token-ranked intelligence retrieval, Reality Contract YAML validation, scenario preparation, failure correlation.' },
  { path: 'crates/database', kind: 'Rust Crate', responsibility: 'Zero-setup embedded SQLite (SQLx formal migrations), behavioural memory, verifications, retention pruning, and WAL-safe VACUUM INTO backup.' },
  { path: 'crates/installation', kind: 'Rust Crate', responsibility: 'Safe, non-destructive harness installer & uninstaller with dry-run, timestamped backups, validation, and rollback.' },
  { path: 'apps/mcp-server', kind: 'Native Binary (verprax)', responsibility: 'Single headless Rust MCP executable (rmcp 3.12 STDIO default + stateless Streamable HTTP + 31 tools + 7 resources + 7 prompts + CLI).' },
  { path: 'migrations/', kind: 'SQLite Migrations', responsibility: 'Formal versioned SQLite migrations (0001 + 0002) with canonical root_path uniqueness, retention tracking, and composite indexes.' },
  { path: 'tests/fixtures/order-service', kind: 'Rust Test Fixture', responsibility: 'Controlled multi-step order creation service fixture with toggleable idempotency regression for end-to-end Rust verification.' },
  { path: 'agent-integration/', kind: 'Agent Instructions', responsibility: 'Codex-optimized server instructions, autonomous usage policies, skills, and host adapters for 7+ AI coding harnesses.' },
];
