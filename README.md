# Verprax

**Autonomous Runtime Intelligence for AI Coding Agents — 100% Pure Rust, Zero External Dependencies**

---

## Why Verprax v0.3.0 Is Different

- **Zero external dependencies:** `[dependencies]` contains **zero** crates.io packages, **zero** C libraries (no `libsqlite3`), **zero** Node.js/TypeScript, **zero** Python, **zero** Docker, **zero** cloud accounts, and **zero** LLM API keys.
- **`#![forbid(unsafe_code)]`:** Enforced across the entire Cargo workspace.
- **Single self-contained native binary:** Built strictly on the Rust standard library (`std`), compiling from clean in seconds and linking only against the OS C runtime.
- **Zero mocks, zero fakes, zero hollow stubs:** Every MCP tool runs real analysis over your repository, git history, runtime telemetry, Reality Contracts, and verification artifacts.

## What Verprax Actually Does

**Verprax** is a headless, local-first **Model Context Protocol (MCP) server** operated directly by AI coding harnesses (Claude Code, OpenAI Codex, Cursor, Windsurf, Gemini CLI, VS Code / Copilot, or any MCP client).

It combines:
- **Zero-touch workspace profiling:** Resolves canonical workspace root (`--workspace` → host CWD → `VERPRAX_WORKSPACE_ROOT` → bounded upward git/manifest discovery) and detects languages, frameworks, monorepo packages, test commands, and `verprax.reality.yaml` contracts without reading secret files.
- **BM25-ranked intelligence & symbol search:** Real BM25 (`k1=1.5, b=0.75`) retrieval with camelCase/snake_case splitting and stemming across workflows, persistent behaviour memory, Reality Contracts, verification runs, and non-secret source files.
- **AST-lite symbol & diff intelligence:** Parses `git diff --unified=0 HEAD` hunks to map edited lines to enclosing functions/types, finds word-bounded **callers/references** and **untested modified symbols**, builds a **transitive BFS reverse-dependency blast radius** (depth 3 with import chains), discovers related tests across Rust/Python/Go/JS/TS, resolves real Cargo monorepo package names, and mines `git log` for **co-change coupling** and **churn hotspots** plus recent commits.
- **Real OpenTelemetry OTLP/HTTP JSON receiver:** Optional loopback-only listener (`POST /v1/traces`, `POST /v1/logs`, `GET /healthz`) or offline CLI ingestion (`verprax ingest --file traces.json`). Performs dynamic route normalization (`/orders/42` → `/orders/:id`), recursive linear-time secret redaction, exception extraction, and SHA-256 deduplication.
- **Deep trace, anomaly & statistical regression engine:** Reconstructs hierarchical parent→child span trees with **self-time**, **critical path**, **repeated-operation burst detection**, and **root-cause leaf error span** localization; computes per-service health and **p50 / p95 / p99** latencies; flags **N+1 bursts**, **high error rates**, **tail-latency outliers**, and **cyclic `CALLS` dependencies**; compares chronological **whole-trace** windows using a two-proportion z-score check.
- **Live Reality Contract evaluation:** Validates `verprax.reality.yaml` using a safe zero-dependency YAML parser (rejects tabs, duplicate keys, anchors/aliases). Evaluates every requirement against real observed traces, declared latency SLAs (e.g., `<= 50ms`), prohibited secret-leak / duplicate-key invariants, and corroborated test artifacts—never marks a contract `runtime_verified` just because its YAML parses.
- **Independent artifact corroboration, flaky test detection & ship-readiness gate:** Parses **JUnit XML**, **TAP**, **Cargo test output**, and **JSON/NDJSON/Go test reports** on disk with SHA-256 hashing. If an AI agent claims `"status": "passed"` while the artifact reports failures **or** `exit_code` is non-zero, Verprax **catches the contradiction and forces the record to `failed`**. Across history, it collapses volatile runtime/test failures into canonical SHA-256 error signatures (`new_regression` vs `known_recurring` vs `resolved`), detects **same-commit flaky tests**, and computes an auditable **`ship_readiness` gate** (`ready` | `ready_with_warnings` | `blocked`, score 0–100, proof checklist). Developers can also run `verprax verify -- <PROGRAM> [ARGS...]` directly from the CLI (no shell interpreter).
- **Crash-safe embedded persistence (`crates/store`):** Pure-Rust append-only **CRC32-checksummed WAL** (`wal.log`) + `sync_all()` + **atomic snapshot compaction** (`snapshot.json`) + cross-process advisory file lock with dead-PID stale-lock recovery (Linux `/proc`), lock-guarded reload coherence with nanosecond mtime signatures, deterministic oldest-event burst eviction, torn-tail crash recovery, and CRC32-verified backup & restore.
- **Safe non-destructive harness installer (`crates/installation`):** Backs up existing configs with unique millisecond+sequence timestamps, merges JSON/TOML (with multiline/radix TOML validation and proper Windows backslash escaping) and marked Markdown sections (`<!-- VERPRAX:BEGIN/END -->`), validates after write, rolls back on error, and uninstalls cleanly.

## Workspace Architecture (Pure Rust `std`)

| Crate | Purpose | External Deps |
| --- | --- | --- |
| `crates/core` | RFC 8259 JSON, safe YAML subset, TOML validator/escaper (multiline strings/arrays, dates, radix ints), FIPS 180-4 SHA-256, HMAC-SHA256, IEEE CRC32, CSPRNG UUID v4, RFC 3339 civil timestamps, hardened HTTP/1.1 loopback server, strict JSON Schema validator, atomic fs/lock helpers with dead-PID recovery, stderr logger | **0** |
| `crates/domain` | Typed domain models, 7-level `EvidenceClass` provenance, `UntrustedEvidenceEnvelope` prompt-injection framing | **0** |
| `crates/security` | Linear-time zero-ReDoS recursive redactor (Bearer/Basic, JWT, PEM private keys, API keys, DB URLs, emails, Luhn credit cards, plain-text/JSON `key=value` secrets), hardened SSRF guard (IPv4-mapped IPv6, decimal/hex/octal/shortened IPs, userinfo, cloud metadata), symlink-aware path confinement, expanded secret-file filter, prompt-injection signal detector | **0** |
| `crates/workspace` | Canonical root discovery, stack profiler, AST-lite symbol extraction, `git diff` symbol mapping, symbol caller & untested-symbol detection, transitive BFS blast radius, `git log` co-change & churn hotspot mining, recent commit lookup, multi-language test discovery, real Cargo package resolution, bounded safe excerpts, BM25 code search, JUnit/TAP/Cargo/NDJSON artifact parser | **0** |
| `crates/store` | Crash-safe CRC32 WAL + atomic snapshot store, cross-process lock, mtime-coherent reloads, deterministic burst eviction, torn-tail recovery, backup/restore, retention pruning, integrity checks | **0** |
| `crates/telemetry` | OTLP/HTTP JSON trace & log parser, HTTP 5xx/exception error inference, route normalization & generic span enrichment, exception type/message extraction, deduplication, loopback HTTP/1.1 receiver | **0** |
| `crates/intelligence` | Trace tree / critical path / self-time / root-cause leaf span analyzer, p50/p95/p99 workflow discovery, per-service health & N+1 / error-rate / latency-outlier / `CALLS`-cycle anomaly detection, canonical error clustering, flaky test stability matrix, deterministic ship-readiness gate, chronological whole-trace z-score regression detector, live contract SLA (ms/s) & secret-leak evaluator/synthesizer, BM25 ranked intelligence, multi-signal root-cause ranker, safe scenario generator/preparer | **0** |
| `crates/installation` | Non-destructive installer/uninstaller for Claude Code, Codex, Cursor, Windsurf, Gemini CLI, VS Code, and Generic MCP | **0** |
| `apps/mcp-server` | `verprax` binary: pure-Rust MCP JSON-RPC 2.0 server (`2026-07-28`, `2025-06-18`, `2025-03-26`, `2024-11-05`) over STDIO & stateless loopback Streamable HTTP (strict host/port origin guard), **31 tools**, **7 resources**, **7 prompts**, plus CLI subcommands including direct `verify` | **0** |

## Installation & Quick Start

Requires only **Rust 1.94+** (Edition 2024) to build from source:

```bash
git clone https://github.com/kunalmalvi/Verprax.git
cd Verprax
cargo install --path apps/mcp-server
```

### Safe One-Time Harness Setup

```bash
verprax install --harness claude-code --dry-run
verprax install --harness claude-code
verprax doctor
```

Supported `--harness` values: `claude-code`, `codex`, `cursor`, `windsurf`, `gemini-cli`, `vscode`, `generic`.  
Remove only Verprax-owned entries and marked guidance:

```bash
verprax uninstall --harness claude-code
```

### CLI Commands

```bash
verprax serve [--transport stdio|http] [--bind 127.0.0.1:8090] [--workspace PATH] [--otlp-bind 127.0.0.1:4318] [--auth-token TOKEN]
verprax ingest --file traces.json [--env testing] [--workspace PATH]
verprax analyze [--workspace PATH] [--query "duplicate order"]
verprax verify [--workspace PATH] [--affected-file PATH]... -- <PROGRAM> [ARGS...]
verprax doctor [--workspace PATH]
verprax backup --output ./verprax-backup.json
verprax restore --input ./verprax-backup.json
verprax prune --retention-days 30
verprax version
```

### Minimal STDIO MCP Config (`.mcp.json`)

```json
{
  "mcpServers": {
    "verprax": {
      "command": "verprax",
      "args": ["serve", "--transport", "stdio"]
    }
  }
}
```

## Available MCP Surface

- **31 authoritative `verprax_*` tools** with strict `additionalProperties: false` JSON Schema validation at runtime:
  - **Project Context (3):** `verprax_get_workspace_context`, `verprax_get_project_intelligence`, `verprax_get_relevant_context`
  - **Behaviour Intelligence (4):** `verprax_discover_behaviour`, `verprax_get_workflow`, `verprax_get_system_dependencies`, `verprax_search_behaviour_memory`
  - **Runtime Evidence (4):** `verprax_search_runtime_evidence`, `verprax_get_trace_details`, `verprax_find_related_failures`, `verprax_get_instrumentation_status`
  - **Code Modifications (4):** `verprax_analyze_change`, `verprax_get_affected_behaviours`, `verprax_get_verification_plan`, `verprax_find_regression_scenarios`
  - **Behaviour Contracts (4):** `verprax_list_behaviour_contracts`, `verprax_get_behaviour_contract`, `verprax_validate_behaviour_contract`, `verprax_propose_behaviour_contract`
  - **Scenario Intelligence (5):** `verprax_propose_scenarios`, `verprax_get_scenario_details`, `verprax_validate_scenario`, `verprax_prepare_scenario_execution`, `verprax_get_scenario_result`
  - **Failure & Regression (4):** `verprax_investigate_failure`, `verprax_prepare_failure_reproduction`, `verprax_compare_execution_results`, `verprax_get_regression_evidence`
  - **Evidence & Workflow (3):** `verprax_record_verification_result`, `verprax_get_completion_evidence`, `verprax_get_server_status`
- **7 active workspace resources:** `verprax://workspace/overview`, `behaviour`, `dependencies`, `failures`, `contracts`, `regressions`, `verification`
- **7 workflow prompts:** `understand_project`, `investigate_bug`, `review_code_change`, `identify_regressions`, `verify_feature`, `reproduce_failure`, `explain_workflow`

## Local Storage & Privacy

Data is stored by default in the OS local app-data directory (`~/.local/share/verprax/` on Linux, `~/Library/Application Support/verprax/` on macOS, `%LOCALAPPDATA%\verprax\` on Windows), or `$VERPRAX_DATA_DIR`. Every workspace is isolated by SHA-256 of its canonical `root_path`.

- **No MCP shell execution tool:** Verprax never exposes arbitrary shell execution to AI agents. `verprax verify -- <PROGRAM> [ARGS...]` is CLI-only and executes the specified program directly without a shell interpreter.
- **Production locked read-only:** Active scenario preparation unconditionally blocks production/prod/prd/live environments.
- **DNS-rebinding & auth protection:** Stateless HTTP MCP rejects non-loopback `Origin` headers by default and refuses non-loopback binds without `--auth-token` / `VERPRAX_AUTH_TOKEN`.

## Development & Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

## License

Licensed under the **Apache License 2.0** ([`LICENSE`](LICENSE)).
