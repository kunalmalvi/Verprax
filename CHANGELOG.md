# Changelog

All notable changes to Verprax are documented in this file.

## [Unreleased]

### Added
- **Plain-English `verprax check` CLI command**: Prints an instant human-readable safety verdict (`SAFE TO SHIP` / `MOSTLY READY` / `WAIT — NOT SAFE TO SHIP`), score, receipt integrity status, blockers, warnings, and suggested next commands (supports `--json` for CI/scripts).
- **Zero-SDK loopback HTTP/1.1 flight recorder (`verprax record` / `crates/telemetry/src/recorder.rs`)**: Transparently proxies loopback traffic (production blocked unconditionally), extracts **zero-PII JSON structural DNA** (`{id:int,total:num}` + SHA-256, discarding all raw values), flags silent breaking `api_shape_drift` (`2xx -> 2xx`) and `non_idempotent_burst` (duplicate mutating payload within 5s) anomalies, and records real wire latency/status into `LocalStore`.
- **Tamper-evident hash-chained execution receipts (`verprax receipt verify` / `crates/store/src/lib.rs`)**: Seals every `VerificationRecord` into an append-only SHA-256 chain (`prev_receipt_sha256` -> `receipt_sha256`). Editing or injecting a record breaks `verprax receipt verify` (`EXIT=1`), flags `diagnostics().integrity_ok = false`, and forces `ship_readiness` to `blocked` (`0/100`).
- **Deterministic proof engine (`crates/intelligence/src/proof.rs`)**:
  - **Canonical error signature clustering** (`cluster_error_signatures`): Normalizes volatile tokens (UUIDs, hex IDs, timestamps, numbers, `k=v`, quotes) into stable SHA-256 `sig-<hex>` clusters and classifies each as `new_regression`, `known_recurring`, or `resolved` across chronological windows.
  - **Flaky test & stability matrix** (`analyze_verification_stability`): Detects same-commit pass/fail flaps, multi-run oscillation, regressions, recoveries, and persistent failures with `stability_score` and `flaky_test_names`.
  - **Evidence-backed ship-readiness gate** (`evaluate_ship_readiness`): Produces an auditable verdict (`ready` | `ready_with_warnings` | `blocked`), `readiness_score` (0..=100), `blockers`, `warnings`, `proof_checklist`, and `next_actions`.
- **CLI-only `verprax verify`**: Executes `-- <PROGRAM> [ARGS...]` directly (no shell interpreter), hashes raw stdout+stderr with SHA-256, redacts secrets, parses JUnit/TAP/Cargo/JSON results, updates behaviour memory, re-evaluates Reality Contracts, and preserves process exit status (zero shell-execution tools exposed in MCP).
- **Workspace analysis module (`crates/workspace/src/analysis.rs`)**: Word-bounded symbol caller/reference tracking, untested modified symbol detection, `git log` churn hotspots, recent commits per file, multi-language test discovery (Rust/Python/Go/JS/TS), dynamic Cargo monorepo package resolution, and bounded safe file excerpts.
- **Runtime anomaly & health engine**: Per-service health metrics (call count, error rate, p50/p95/p99), N+1 duplicate child-span burst detection, high error-rate detection, tail-latency outlier detection, and DFS `CALLS`-graph dependency cycle detection.
- **Enriched MCP tool outputs & resources**: `verprax_get_completion_evidence` adds `ship_readiness`, `verification_stability`, and `new_error_clusters`; `verprax_find_related_failures` and `verprax_investigate_failure` add `error_clusters`; `verprax_compare_execution_results` / `verprax_get_regression_evidence` add `new_error_clusters` and `verification_stability`; `verprax_get_verification_plan` adds `flaky_tests_to_stabilize`; MCP resources surface anomalies, service health, cycles, clusters, and stability.

### Changed / Hardened
- **`apps/mcp-server` security fix**: Hardened `is_loopback_origin` to enforce exact scheme/host/port boundaries, blocking lookalike DNS-rebinding origins such as `http://localhost.evil.com`, `http://127.0.0.1.nip.io`, and `http://[::1]evil.com`.
- **`crates/store`**: Upgraded cross-process `disk_signature` to include nanosecond mtimes, guarded cold-path reloads with `FileLockGuard` to prevent torn snapshot+WAL reads during compaction, and added deterministic `trim_events` WAL eviction when bursts exceed `MAX_EVENTS_PER_WORKSPACE`.
- **`crates/telemetry`**: Inferred `EventStatus::Error` when OTLP `status.code` is UNSET (`0`) on HTTP 5xx responses or exception span events, captured `exception.type`, and enriched generic span names (`POST`, `HTTP`) from `http.route`/`url.path`.
- **`crates/core`**: Upgraded TOML validator for multiline strings/arrays, ISO dates, and radix integers; added Linux `/proc/<pid>` dead-PID stale-lock recovery.
- **`crates/security`**: Wired `redact_kv_secrets` (plain-text and JSON `key=value` / `key: value` redaction with code-type skip list) into `redact_text`; blocked shortened (`127.1`, `169.254.1`) and dotted hex/octal IPv4 SSRF variants.
- **`crates/intelligence`**: Enforced Reality Contract latency SLA budgets (ms and seconds, e.g., `<= 50ms`, `within 2s`), calibrated synthesized draft SLAs to `p95×1.5` with N+1 prohibitions, expanded unredacted-secret detection, and added p99 tail-latency / error-rate comparison findings.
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
