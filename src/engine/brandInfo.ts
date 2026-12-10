export const BRAND_METADATA = {
  name: 'Verprax',
  slug: 'verprax',
  abbreviation: 'VPX',
  pronunciation: 'VER-praks',
  tagline: 'Universal Autonomous Runtime Behaviour Intelligence MCP Server',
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
  { path: 'brand/brand.toml', kind: 'Brand Config', responsibility: 'Single source of truth for Verprax naming, binary name, MCP namespace, and Reality Contract filename.' },
  { path: 'crates/brand', kind: 'Rust Crate', responsibility: 'Compile-time loader for brand/brand.toml eliminating hardcoded brand sprawl.' },
  { path: 'crates/domain', kind: 'Rust Crate', responsibility: 'Framework-independent domain types: WorkspaceProfile, CanonicalEvent, EvidenceClass, BehaviourGraph, VerificationRecord.' },
  { path: 'crates/security', kind: 'Rust Crate', responsibility: 'Default-deny redaction, secret-file exclusion, production replay lock, SSRF host guard, canonical path confinement.' },
  { path: 'crates/workspace', kind: 'Rust Crate', responsibility: '5-level automatic workspace discovery, git diff/branch awareness, manifest & test-framework detection.' },
  { path: 'crates/telemetry', kind: 'Rust Crate', responsibility: 'Optional OTLP span normalization, SHA-256 deduplication, and trace correlation.' },
  { path: 'crates/intelligence', kind: 'Rust Crate', responsibility: 'Workflow discovery, behaviour graph, Reality Contract YAML validation, scenario generation, regression comparison.' },
  { path: 'crates/database', kind: 'Rust Crate', responsibility: 'Zero-setup embedded SQLite (SQLx) local behavioural memory, contracts, verification results, and audit ledger.' },
  { path: 'apps/mcp-server', kind: 'Native Binary (verprax)', responsibility: 'Single headless Rust MCP executable (rmcp STDIO default + optional Streamable HTTP + install/doctor/version).' },
  { path: 'migrations/0001_local_sqlite_schema.sql', kind: 'SQLite Schema', responsibility: 'Local-first embedded SQLite schema isolated by workspace with zero external database dependencies.' },
  { path: 'agent-integration/', kind: 'Agent Instructions', responsibility: 'Canonical server instructions, autonomous usage policies, skills, and host adapters for 7+ AI coding harnesses.' },
];
