# Changelog

All notable changes to Verprax are documented in this file.

## [Unreleased]

### Added
- **CLI-only `verprax verify`**: Executes `-- <PROGRAM> [ARGS...]` directly (no shell interpreter), hashes raw stdout+stderr with SHA-256, redacts secrets, parses JUnit/TAP/Cargo/JSON results, updates behaviour memory, re-evaluates Reality Contracts, and preserves process exit status (zero shell-execution tools exposed in MCP).
- **Workspace analysis module (`crates/workspace/src/analysis.rs`)**: Word-bounded symbol caller/reference tracking, untested modified symbol detection, `git log` churn hotspots, recent commits per file, multi-language test discovery (Rust/Python/Go/JS/TS), dynamic Cargo monorepo package resolution, and bounded safe file excerpts.
- **Runtime anomaly & health engine**: Per-service health metrics (call count, error rate, p50/p95/p99), N+1 duplicate child-span burst detection, high error-rate detection, tail-latency outlier detection, and DFS `CALLS`-graph dependency cycle detection.
- **Enriched MCP tool outputs**: `verprax_get_relevant_context` returns bounded redacted excerpts, symbols, callers, and related tests; `verprax_discover_behaviour`, `verprax_get_system_dependencies`, `verprax_get_trace_details`, `verprax_analyze_change`, `verprax_get_verification_plan`, and `verprax_investigate_failure` surface the new runtime and code-graph signals.

### Changed / Hardened
- **`crates/core`**: Upgraded TOML validator for multiline strings/arrays, ISO dates, and radix integers; added Linux `/proc/<pid>` dead-PID stale-lock recovery.
- **`crates/security`**: Wired `redact_kv_secrets` (plain-text and JSON `key=value` / `key: value` redaction with code-type skip list) into `redact_text`; blocked shortened (`127.1`, `169.254.1`) and dotted hex/octal IPv4 SSRF variants.
- **`crates/intelligence`**: Enforced Reality Contract latency SLA budgets (`<= Nms` / `under N ms` / `within N ms`), prohibited unredacted-secret and `db.duplicate_key_violation` invariants, and p99 tail-latency / error-rate comparison findings.
- **`verprax_record_verification_result`**: Added non-zero `exit_code` contradiction detection alongside on-disk test artifact contradiction detection.
- Removed obsolete TypeScript-era engineering/refactor docs and dead `cargo` Dependabot ecosystem entry; updated `docs/development/building.md` MSRV to `1.94+`.

## [0.3.0] — 2026-12-30

### Removed
- Removed all 24 TypeScript / Node.js / React / Vite / Express files (`src/`, `server/`, `server.ts`, `package.json`, `vite.config.ts`, `tsconfig.json`, `index.html`, `metadata.json`).
- Removed all external crates.io dependencies (dropped 625 transitive packages including unmaintained `chrono` / `RUSTSEC-2026-0543` and `unsafe-libyaml` / `RUSTSEC-2024-0449`, plus `sqlx`/C `libsqlite3-sys`, `axum`, `tokio`, `rmcp`, `clap`, `regex`, `url`, `dirs`).
- Removed obsolete SQLite migration files (`migrations/`).

### Added
- **`crates/core`**: Zero-dependency pure-Rust foundation with RFC 8259 JSON, safe YAML subset parser (rejects tabs, duplicate keys, anchors/aliases), TOML validator & Windows-safe string escaper, FIPS 180-4 SHA-256, HMAC-SHA256, IEEE CRC32, constant-time compare, UUID v4, RFC 3339 civil timestamps, hardened bounded HTTP/1.1 loopback server, strict JSON Schema validator, atomic file writes, advisory file locks, and stderr-only structured logger.
- **`crates/store`**: Crash-safe CRC32-checksummed append-only WAL + atomic snapshot compaction store with torn-tail crash recovery, cross-process locking, CRC32-verified backup & restore, and retention pruning.
- **Artifact contradiction detection**: Parses JUnit XML, TAP, Cargo test output, and JSON/NDJSON/Go test reports on disk with SHA-256 hashing; automatically rejects forged `"passed"` claims when artifacts report failures.
- **Deep intelligence upgrades**: BM25-ranked retrieval (`k1=1.5, b=0.75`) with camelCase/snake_case splitting & suffix stemming, hierarchical trace span trees (self-time, critical path, root-cause leaf error span), dynamic route normalization, p50/p95/p99 latencies, chronological whole-trace z-score regression detection, live Reality Contract runtime evaluation & synthesis, AST-lite symbol extraction, `git diff` hunk→symbol mapping, transitive BFS blast radius (depth 3), and `git log` co-change hotspot mining.
- **OTLP logs & CLI tools**: Added `POST /v1/logs`, `verprax ingest`, `verprax analyze`, and `verprax restore`.
- **Real E2E tests & hardened CI/Security workflows**: Added subprocess STDIO MCP + loopback HTTP/OTLP integration tests, zero-dependency & zero-`unsafe` CI gates.

### Fixed
- Fixed Windows path-separator CI failure (`src\\order_service.rs` vs `src/order_service.rs`) with cross-platform forward-slash normalization.
- Fixed backup filename collisions during rapid harness installs and Windows backslash escaping in Codex TOML configs.
- Fixed PEM private-key redaction trailing delimiter bug and added recursive redaction across nested JSON objects/arrays.
- Fixed `verprax_compare_execution_results` slicing distributed traces in half by switching to chronological whole-trace windows.
- Persisted `redacted_fields` on telemetry events instead of hardcoding empty arrays.
- Fixed Security GitHub Action attempting to create issues without permissions.
