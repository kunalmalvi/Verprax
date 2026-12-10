export const BRAND_METADATA = {
  name: 'Verprax',
  slug: 'verprax',
  abbreviation: 'VPX',
  pronunciation: 'VER-praks',
  tagline: 'Universal Runtime Behaviour Intelligence',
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
  { rank: 6, name: 'Eviprax', pronunciation: 'EH-vi-praks', score: 0, status: 'Rejected (Conflict)', notes: 'eviprax.com actively used by The Evidence Practice (NY).' },
  { rank: 7, name: 'Sovrik', pronunciation: 'SOV-rik', score: 0, status: 'Rejected (Conflict)', notes: 'sovriklabs.com (enterprise AI dev tools) & sovrik.org.' },
  { rank: 8, name: 'Praxura', pronunciation: 'prak-SOO-ra', score: 0, status: 'Rejected (Conflict)', notes: 'praxura.de healthcare SaaS & praxura.com consultancy.' },
  { rank: 9, name: 'Verifakt', pronunciation: 'VEH-ri-fakt', score: 0, status: 'Rejected (Conflict)', notes: 'verifakt.io financial KYB platform.' },
  { rank: 10, name: 'Faktel / Praxel', pronunciation: 'FAK-tel', score: 0, status: 'Rejected (Conflict)', notes: 'GitHub repos cybersafetyid/Faktel & praxelhq; phonetic clash with Parexel.' },
];

export const RUST_WORKSPACE_MANIFEST = [
  { path: 'brand/brand.toml', kind: 'Brand Config', responsibility: 'Single source of truth for Verprax naming, CLI, crate prefix, MCP namespace, and contract filename.' },
  { path: 'crates/brand', kind: 'Rust Crate', responsibility: 'Compile-time loader for brand/brand.toml eliminating hardcoded brand sprawl.' },
  { path: 'crates/domain', kind: 'Rust Crate', responsibility: 'Framework-independent newtypes (ProjectId, EnvironmentId, WorkflowId), CanonicalEvent, EvidenceClass, Graph & Regression types.' },
  { path: 'crates/security', kind: 'Rust Crate', responsibility: 'Default-deny secret/PII redaction, production replay lock, SSRF host/CIDR guard, workspace path confinement.' },
  { path: 'crates/telemetry', kind: 'Rust Crate', responsibility: 'OTLP span validation, SHA-256 deduplication, trace correlation, and canonical normalization.' },
  { path: 'crates/intelligence', kind: 'Rust Crate', responsibility: 'Workflow discovery, behaviour graph builder, Reality Contract YAML validator, 17-category scenario engine, drift comparator.' },
  { path: 'crates/database', kind: 'Rust Crate', responsibility: 'Parameterized SQLx PostgreSQL repository and FOR UPDATE SKIP LOCKED durable worker queue.' },
  { path: 'apps/api', kind: 'Rust Binary', responsibility: 'Axum 0.8 REST & OTLP HTTP server with project isolation and health checks.' },
  { path: 'apps/mcp-server', kind: 'Rust Binary', responsibility: 'Official rmcp 3.13 MCP server supporting STDIO & Streamable HTTP transports.' },
  { path: 'apps/cli', kind: 'Rust Binary', responsibility: 'Native Clap CLI (verprax) with JSON output, contract validation, and safe MCP config preview.' },
  { path: 'apps/worker', kind: 'Rust Binary', responsibility: 'Tokio durable background worker polling PostgreSQL jobs with graceful shutdown.' },
  { path: 'apps/web', kind: 'Rust / WASM', responsibility: 'Leptos 0.8 SSR + WASM web shell covering all 14 platform sections.' },
  { path: 'apps/sample-system', kind: 'Rust Binary', responsibility: 'Optional standalone instrumented Rust validation service (not pre-seeded in live workspace).' },
  { path: 'migrations/0001_initial_schema.sql', kind: 'PostgreSQL', responsibility: 'Full relational schema with UUIDs, foreign keys, JSONB attributes, audit logs, and isolation indexes.' },
];
