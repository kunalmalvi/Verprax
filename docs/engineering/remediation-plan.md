# Verprax — Prioritized Engineering Remediation Plan

**Repository:** `https://github.com/kunalmalvi/Verprax`  
**Objective:** Transform Verprax into a consistent, production-grade, local-first Rust MCP server with zero architectural contradictions.

---

## Execution Order & Acceptance Criteria

### Phase 1 — Rust Foundation, Dependencies & Brand Identity
- **Actions:**
  - Upgrade `rmcp` to `3.12`, fix `repository = "https://github.com/kunalmalvi/Verprax"`, clean `rust-toolchain.toml` (remove unused `wasm32-unknown-unknown` target), add `crates/installation` workspace member.
  - Update `brand/brand.toml` with canonical repository URL, updated positioning (`Autonomous Runtime Intelligence for AI Coding Agents`), complete visual identity paths, and strict startup validation in `crates/brand`.
  - Generate full geometric SVG identity system under `brand/visual-identity/` plus `brand/brand-guidelines.md` and `brand/brand-research.md`.
- **Acceptance Criteria:**
  - `brand/brand.toml` validates cleanly via `verprax_brand::validate()`.
  - Zero occurrences of `github.com/verprax/verprax` remain in code or manifests.
  - All 7 required SVG brand files exist as pure vector artwork.

### Phase 2 — Domain Provenance, Security Hardening & Workspace Discovery
- **Actions:**
  - Expand `crates/domain::EvidenceClass` to 7 classifications (`RuntimeObserved`, `HarnessReported`, `ArtifactCorrelated`, `Declared`, `Simulated`, `Inferred`, `Unknown`), add `WorkspaceId`, `VerificationRecord`, `BehaviourMemoryEntry`, and `UntrustedEvidenceEnvelope`.
  - Harden `crates/security` with `is_secret_file_path` coverage for `.npmrc`, `.netrc`, `.pypirc`, cloud credentials, token caches, symlink-aware `confine_path`, and untrusted-content tagging helper.
  - Upgrade `crates/workspace` discovery priority (CLI override → host CWD → `VERPRAX_WORKSPACE_ROOT` → bounded upward marker & monorepo package discovery → CWD → optional legacy MCP roots), non-secret file search, and read-only `git diff` helper.
- **Acceptance Criteria:**
  - Path traversal, symlink escape, and `.env`/private-key reads are rejected deterministically.
  - Two workspaces with identical folder basenames produce distinct canonical identities.

### Phase 3 — Local SQLite Persistence & Formal Migrations
- **Actions:**
  - Refactor `migrations/0001_local_sqlite_schema.sql` (non-unique indexed `slug`, canonical unique `root_path`, 7-level `evidence_class`, artifact correlation columns, behaviour graph/snapshot tables) and add `migrations/0002_indexes_and_retention.sql`.
  - Replace naive `;` splitting in `crates/database` with `sqlx::migrate!("../../migrations")`.
  - Implement full repository methods: workspace upsert/lookup, telemetry batch insert/query/trace lookup, behaviour memory upsert/FTS-like search, Reality Contract CRUD, scenario storage, verification recording with provenance & artifact correlation, audit log append, safe WAL backup (`VACUUM INTO`), restore verification, retention pruning, and `PRAGMA integrity_check`.
- **Acceptance Criteria:**
  - Duplicate workspace directory names persist independently without `UNIQUE` errors.
  - Migrations apply cleanly on empty DB and preserve data across repeated runs.

### Phase 4 — Intelligence Engine & Loopback OTLP Receiver
- **Actions:**
  - Extend `crates/intelligence` with real relevance-ranked `ProjectIntelligenceQuery` retrieval, `investigate_failure`, `build_verification_plan`, `prepare_scenario_execution` (never accepting AI `approved: bool` as authorization), and enriched `assess_change_impact` consuming real workflows, contracts, diffs, and failure history.
  - Implement optional loopback-only OTLP/HTTP JSON receiver (`127.0.0.1:4318`, `POST /v1/traces`) in `crates/telemetry` with bounded channel backpressure, body-size limits, default-deny redaction, and SHA-256 deduplication.
- **Acceptance Criteria:**
  - `verprax_get_project_intelligence` ranks matches by query and enforces `limit`.
  - `verprax_analyze_change` uses persisted workflows, contracts, and failures instead of empty slices.
  - OTLP receiver binds to loopback only and drops/bounds excess payloads safely.

### Phase 5 — Authoritative Rust MCP Server (31 Tools, Resources, Prompts, Instructions)
- **Actions:**
  - Implement all 31 real, backed `verprax_*` tools in `apps/mcp-server` (no missing tools, no placeholders, `verprax_prepare_scenario_execution` replacing `verprax_run_approved_scenario`).
  - Implement `list_resources` / `read_resource` (`verprax://workspace/*`) and `list_prompts` / `get_prompt` (7 workflow prompts).
  - Update `agent-integration/shared/server-instructions.md` so the first 512 characters form a complete, Codex-optimized summary referencing ONLY registered tools.
  - Add stateless Streamable HTTP configuration (loopback default, origin validation, request-size caps, optional Bearer auth for non-local binds) and rich `verprax doctor` JSON diagnostics.
- **Acceptance Criteria:**
  - 100% parity between registered Rust MCP tools, server instructions, host adapters, and documentation.
  - Zero stdout pollution during STDIO operation (all tracing to `stderr`).

### Phase 6 — Real Safe Installer & Host Adapters
- **Actions:**
  - Implement `crates/installation` with real harness detection, `--dry-run`, backup creation, non-destructive JSON/TOML/Markdown section merging (`<!-- VERPRAX:BEGIN -->` / `<!-- VERPRAX:END -->`), post-write validation, `.verprax/install-manifest.json` ownership tracking, and `verprax uninstall`.
  - Refresh all host adapters under `agent-integration/` (`claude-code`, `codex`, `cursor`, `windsurf`, `gemini-cli`, `vscode`, `generic`) and truthful `compatibility-matrix.md`.
- **Acceptance Criteria:**
  - Repeated installation is idempotent and preserves unrelated user instructions.
  - Uninstall removes only Verprax-owned entries/sections.

### Phase 7 — Controlled Validation Fixture, Documentation, OSS Governance & CI/CD
- **Actions:**
  - Add controlled Rust test fixture under `tests/fixtures/order-service/` with an intentional duplicate-record bug and OpenTelemetry spans + Rust integration/security tests under `tests/`.
  - Rewrite `README.md`, add `LICENSE`, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md`, `docs/architecture/*`, `docs/integrations/*`, `docs/security/*`, `docs/development/*`, `docs/brand/brand-guidelines.md`.
  - Add `.github/workflows/ci.yml`, `security.yml`, `release.yml`, `dependabot.yml`, and issue/PR templates.
  - Sync the local Node.js container compatibility test harness with all upgraded semantics (31 tools, `verprax_prepare_scenario_execution`, 7-level provenance, canonical workspace identity, prompt-injection tagging) and execute all runnable tests cleanly.
- **Acceptance Criteria:**
  - All executable unit, integration, protocol, and security tests pass with zero warnings/errors.
  - Honest verification report documents every executed check and explicitly notes the missing container Rust toolchain (`cargo`/`rustc`).
