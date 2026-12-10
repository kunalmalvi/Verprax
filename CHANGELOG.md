# Changelog

All notable changes to **Verprax** are documented in this file.

## [0.2.0] — 2026-12-10
### Architecture & MCP Server
- Upgraded Rust workspace to `rmcp 3.12` (stateless Streamable HTTP + clean STDIO transport).
- Implemented all **31 authoritative `verprax_*` MCP tools**, **7 active workspace resources** (`verprax://workspace/*`), and **7 workflow prompts** directly in `apps/mcp-server`.
- Replaced `verprax_run_approved_scenario` (which trusted AI-supplied booleans) with `verprax_prepare_scenario_execution` (safe harness preparation + unconditional production read-only lock).
- Implemented real relevance-ranked retrieval in `verprax_get_project_intelligence` honoring `query` and `limit`.
- Connected `verprax_analyze_change` to persisted workflows, Reality Contracts, git diff summary, and historical verification failures.

### Evidence Provenance, Storage & Telemetry
- Expanded `EvidenceClass` to 7 truthful levels: `runtime_observed`, `artifact_correlated`, `harness_reported`, `declared`, `simulated`, `inferred`, `unknown`.
- Wrapped untrusted repository, trace, and log payloads in `UntrustedEvidenceEnvelope` for prompt-injection mitigation.
- Replaced naive SQL `;` splitting with formal versioned `sqlx::migrate!` migrations (`0001` & `0002`), canonical `root_path` workspace uniqueness (supporting duplicate folder basenames), WAL-safe `VACUUM INTO` backups, and retention pruning.
- Added optional loopback-only OTLP/HTTP JSON trace receiver (`POST 127.0.0.1:4318/v1/traces`) with 2 MiB body cap, redaction, and SHA-256 deduplication.

### Installer, Brand, Fixtures & CI/CD
- Added `crates/installation` with real host config merging, `--dry-run`, timestamped backups, post-write validation, manifest tracking, and safe `uninstall`.
- Completed vector SVG brand identity suite under `brand/visual-identity/` and aligned all repository links to `https://github.com/kunalmalvi/Verprax`.
- Added controlled Rust validation fixture (`tests/fixtures/order-service`), security threat model, documentation suite, and GitHub Actions CI/Security/Release workflows.
