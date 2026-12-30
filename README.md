<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax">
    <img src="docs/assets/verprax-banner.svg" alt="Verprax — Autonomous Runtime Intelligence for AI Coding Agents" width="100%" />
  </a>
</p>

<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI" /></a>
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/security.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/security.yml/badge.svg?branch=main" alt="Security" /></a>
  <img src="https://img.shields.io/badge/Rust-1.94%2B%20(Edition%202024)-DEA584?logo=rust&logoColor=white" alt="Rust 1.94+" />
  <img src="https://img.shields.io/badge/crates.io%20deps-0-10B981" alt="Zero External Dependencies" />
  <img src="https://img.shields.io/badge/unsafe%20code-forbidden-06B6D4" alt="Forbid Unsafe Code" />
  <img src="https://img.shields.io/badge/MCP-31%20tools%20%7C%207%20resources%20%7C%207%20prompts-3B82F6" alt="MCP Surface" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-64748B" alt="Apache-2.0 License" /></a>
</p>

<h3 align="center">
  The zero-dependency Rust proof engine that gives AI coding agents X-ray vision into your code, traces, tests, and reality — and refuses to let them fake "all green."
</h3>

<p align="center">
  <a href="#why-verprax">Why Verprax</a> ·
  <a href="#caught-red-handed">Live Proof</a> ·
  <a href="#how-it-works">How It Works</a> ·
  <a href="#what-makes-it-different">Superpowers</a> ·
  <a href="#30-second-quick-start">Quick Start</a> ·
  <a href="#security--trust">Security</a>
</p>

---

## Why Verprax

AI coding agents are phenomenal at writing code — and dangerously confident at claiming it works. They edit one file without realizing three downstream callers break, declare `"status": "passed"` on top of a failing test artifact, miss N+1 queries and 5xx spans, and lose every lesson learned the moment the session closes.

**Verprax** sits locally inside your coding harness as a single **2.2 MB pure-Rust MCP server** and turns guesses into **cryptographically grounded, runtime-verified evidence**.

| Without Verprax | With Verprax |
| :--- | :--- |
| Agent says *"All tests passed!"* — you hope it's true | **Contradictions caught automatically:** JUnit/TAP/Cargo/JSON SHA-256 artifacts or non-zero `exit_code` force `"passed"` → `"failed"` |
| Edits blindly without caller or churn context | Maps `git diff` hunks to modified functions, callers, **untested symbols**, depth-3 BFS blast radius, churn hotspots, and related tests |
| Bugs are investigated from scratch every session | Persistent CRC32-WAL memory remembers failing commands, resolved fixes, and **same-commit flaky tests** |
| Logs and traces are noise | Reconstructs critical paths, leaf error spans, **N+1 bursts**, **cyclic calls**, p50/p95/p99 drift, and SHA-256 **error clusters** |
| YAML specs rot silently | `verprax.reality.yaml` contracts are only marked verified when **real traces or corroborated artifacts** satisfy latency SLAs and invariants |
| Heavy agent stacks pull 500+ packages & Docker | **Zero** external crates, **zero** C libraries, **zero** Node/Python, **zero** Docker, **zero** cloud accounts, **zero** API keys |

---

## Caught Red-Handed

An AI agent calls `verprax_record_verification_result` claiming `"status": "passed"` and `"exit_code": 0` — while `junit.xml` on disk contains a failing test.

Here is the **verbatim JSON output** from the real `verprax` binary:

```json
{
  "artifact_tests_failed": 1,
  "artifact_tests_total": 4,
  "artifact_verification_status": "verified_on_disk",
  "artifact_warnings": [
    "CONTRADICTION DETECTED: Caller claimed 'passed', but on-disk artifact reported 1 failing test(s) (orders::rejects_duplicate_checkout). Status forced to 'failed'."
  ],
  "claim_contradicted": true,
  "effective_status": "failed",
  "evidence_class": "artifact_correlated",
  "failing_test_names": [
    "orders::rejects_duplicate_checkout"
  ],
  "independently_verified": true,
  "next_recommended_action": "verprax_investigate_failure",
  "redacted_fields": [],
  "status": "recorded_as_failed_artifact_mismatch",
  "verification_id": "ver-eefb647cc433",
  "verified_artifact_sha256": "0a2b4b48afa5389b110115f88b0522ada7cb783a3aa9163810d239d255077159"
}
```

> **No trust. Just hashes, parsers, telemetry, and deterministic math.**  
> Self-reported runs stay labeled `harness_reported` until backed by verified on-disk artifacts, `verprax verify`, or live OTLP traces.

---

## The Pure-Rust Zero-Dependency Flex

<table align="center">
  <tr>
    <td align="center"><b>0</b><br/><sub>crates.io deps</sub></td>
    <td align="center"><b>1.4 KB</b><br/><sub>entire Cargo.lock</sub></td>
    <td align="center"><b>0</b><br/><sub>unsafe blocks</sub></td>
    <td align="center"><b>2.2 MB</b><br/><sub>release binary</sub></td>
    <td align="center"><b>0</b><br/><sub>MCP shell tools</sub></td>
    <td align="center"><b>3 OSes</b><br/><sub>Linux · macOS · Win</sub></td>
  </tr>
</table>

No Docker. No Postgres. No SQLite or `libsqlite3`. No `tokio`. No `openssl`. No Node.js. No Python. No LLM keys.  
Verprax implements its own **RFC 8259 JSON**, **safe YAML subset**, **TOML editor/validator**, **FIPS 180-4 SHA-256**, **HMAC-SHA256**, **IEEE CRC32**, **HTTP/1.1 loopback server**, **strict JSON Schema validator**, **BM25 search**, **OTLP/HTTP JSON parser**, **JUnit/TAP/Cargo/JSON parser**, **linear-time secret redactor**, and **CRC32 WAL storage engine** purely on Rust `std` — compiling from clean in seconds.

---

## How It Works

```mermaid
flowchart LR
    subgraph Inputs["Real Local Signals"]
      direction TB
      A["Code, AST-lite Symbols<br/>&amp; Git History"]
      B["OTLP Traces &amp; Logs<br/>POST /v1/traces · /v1/logs"]
      C["Test Artifacts &amp; CLI<br/>JUnit · TAP · Cargo · JSON"]
      D["Reality Contracts<br/>verprax.reality.yaml"]
    end

    subgraph Engine["Verprax — Pure Rust std (2.2 MB, 0 Deps)"]
      direction TB
      S["Security Firewall<br/>Secret Redactor · SSRF Guard<br/>Prompt-Injection Framing"]
      I["Intelligence &amp; Proof Engine<br/>BM25 · Blast Radius · Trace Trees<br/>Anomaly · Flaky · Error Clustering"]
      W["Crash-Safe Store<br/>CRC32 WAL + Atomic Snapshots<br/>Mtime-Coherent Cross-Process Lock"]
      S --> I --> W
    end

    subgraph Output["Auditable Output"]
      direction TB
      R["Ship-Readiness Gate<br/>ready / warnings / blocked"]
      P["Contradictions Caught<br/>&amp; Root-Cause Hypotheses"]
    end

    A --> S
    B --> S
    C --> S
    D --> S
    W --> R
    W --> P
    R --> H["Any MCP Coding Harness<br/>Claude Code · Codex · Cursor<br/>Windsurf · Gemini CLI · VS Code"]
    P --> H
```

---

## What Makes It Different

### 1. Anti-Hallucination Verification & Direct `verprax verify`
- Corroborates agent test claims against real workspace **JUnit XML, TAP, Cargo output, and JSON/NDJSON/Go reports** hashed with SHA-256.
- Forces `"passed"` → `"failed"` whenever **either** an on-disk artifact reports failures **or** `exit_code` is non-zero.
- Developers can run `verprax verify -- cargo test` directly from the CLI (no shell interpreter) to hash raw stdout+stderr, redact secrets, parse results, update memory, and re-evaluate contracts in one step.

### 2. Evidence-Backed Ship-Readiness Gate
- `verprax_get_completion_evidence` synthesizes **every** real signal into a deterministic verdict (`ready` | `ready_with_warnings` | `blocked`) with a numeric `readiness_score` (`0–100`), explicit `blockers`, `warnings`, `proof_checklist`, and `next_actions`.
- Accounts for unresolved failures, violated Reality Contracts, critical runtime anomalies, new error signature clusters, flaky tests, uncovered changed files, untested modified functions, stale commits, and whether proof is merely `harness_reported`.

### 3. Canonical Error Clustering & Same-Commit Flaky Test Detection
- Collapses volatile runtime errors, logs, and failed test summaries (stripping UUIDs, hex IDs, timestamps, numbers, `k=v`, and quotes) into stable SHA-256 `sig-<hex>` clusters, flagging **`new_regression`** vs **`known_recurring`** vs **`resolved`** across chronological windows.
- Tracks historical pass/fail oscillation per command and flags **true flaky tests** — including tests that pass **and** fail on the exact same `git_commit` — with `stability_score` and `flaky_test_names`.

### 4. Deep Trace Anatomy & Automatic Anomaly Detection
- Reconstructs hierarchical parent→child span trees with **self-time**, **critical path**, **repeated-operation burst detection**, and **root-cause leaf error span** localization.
- Infers `EventStatus::Error` from HTTP `5xx` responses and `exception` span events even when OTel leaves `status.code` unset (`0`), captures `exception.type`, and enriches generic span names (`POST`, `HTTP`) from `http.route`/`url.path`.
- Automatically surfaces **N+1 query bursts** (`>= 4x` in one trace), **high error rates**, **p99 tail-latency outliers**, and **DFS `CALLS`-graph dependency cycles**, plus whole-trace chronological two-proportion z-score regression checks (never slicing a distributed trace in half).

### 5. Live Reality Contracts (`verprax.reality.yaml`)
- Safe zero-dep YAML parser (rejects tabs, duplicate keys, anchors, and aliases).
- Never marks a contract `runtime_verified` just because the YAML parses. Evaluates requirements against real spans and corroborated artifacts, enforcing **latency SLAs** (`<= 50ms`, `within 2s`), **unredacted-secret bans**, and **`db.duplicate_key_violation` prohibitions**.
- Auto-drafts calibrated **`p95×1.5` SLA** contract YAML with N+1 guards straight from observed traces.

### 6. Code, Callers, Blast Radius & Real Test Discovery
- Parses `git diff --unified=0 HEAD` hunks to pinpoint modified symbols, finds word-bounded **callers/references**, flags **untested modified functions**, computes a **depth-3 transitive reverse-import blast radius**, and mines `git log` for **co-change coupling**, **churn hotspots**, and recent commits.
- Discovers related tests across **Rust, Python, Go, and JS/TS** (by both path and content references) and resolves real Cargo monorepo `[package] name` values dynamically.

---

## 30-Second Quick Start

Requires **Rust 1.94+** (Edition 2024). Builds a single standalone binary with zero external downloads:

```bash
git clone https://github.com/kunalmalvi/Verprax.git
cd Verprax
cargo install --path apps/mcp-server
```

### Wire It Into Your Coding Harness (Non-Destructive)

```bash
verprax install --harness claude-code --dry-run   # preview exact diff
verprax install --harness claude-code             # backs up, merges, validates, rolls back on error
verprax doctor                                    # verify store integrity & detected workspace
```

Supported harnesses: `claude-code` · `codex` · `cursor` · `windsurf` · `gemini-cli` · `vscode` · `generic`  
Remove only Verprax-owned entries and marked sections anytime: `verprax uninstall --harness claude-code`

### Use It Straight From the CLI

```bash
verprax analyze                                   # diff symbols, callers, blast radius, hotspots, tests
verprax verify -- cargo test --workspace          # execute directly, SHA-256 hash, redact & corroborate
verprax serve --otlp-bind 127.0.0.1:4318          # STDIO MCP + live OTLP /v1/traces & /v1/logs receiver
verprax ingest --file traces.json --env testing   # offline OTLP/HTTP JSON trace or log ingestion
```

### Or Drop Into `.mcp.json`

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

---

## Security & Trust

Verprax is designed to inspect real production-grade repositories safely without leaking secrets or executing agent-controlled shells:

- **`#![forbid(unsafe_code)]`** enforced across all 10 workspace packages and verified in CI.
- **Zero MCP shell execution tools:** AI agents never receive arbitrary command execution through Verprax. `verprax verify -- <PROGRAM> [ARGS...]` is CLI-only and invokes `<PROGRAM>` directly without a shell interpreter.
- **Linear-time, zero-ReDoS secret redaction:** Recursively strips Bearer/Basic headers, JWTs, PEM private keys, API keys (`sk-`, `sk_live_`, `ghp_`, `github_pat_`, `glpat-`, `xoxb-`, `AKIA`, `AIza`), DB URL credentials, emails, Luhn-valid credit cards, and plain-text/JSON `key=value` secrets before persistence or return.
- **Hardened SSRF & path confinement:** Blocks cloud metadata endpoints, userinfo confusion, IPv4-mapped IPv6, decimal/hex/octal/shortened IPv4 (`127.1`, `0x7f.0.0.1`, `0177.0.0.1`), symlink escapes, and secret files (`.env*`, `.pem`, `.key`, `.ssh/`, `.aws/`, `.kube/config`, etc.).
- **Strict loopback HTTP security:** Enforces exact scheme/host/port boundaries on `Origin` (blocking DNS-rebinding lookalikes like `http://localhost.evil.com`), and requires `--auth-token` / `VERPRAX_AUTH_TOKEN` for non-loopback binds.
- **Production locked read-only:** Active scenario preparation unconditionally blocks `production` / `prod` / `prd` / `live` targets.
- **Prompt-injection framing:** Untrusted repo snippets, telemetry, and logs are wrapped in `UntrustedEvidenceEnvelope` with injection signal scanning.

---

## Deep Reference

<details>
<summary><b>All 31 MCP Tools, 7 Resources &amp; 7 Prompts</b></summary>

Every tool validates inputs strictly at runtime with `additionalProperties: false`.

- **Project Context (3):** `verprax_get_workspace_context`, `verprax_get_project_intelligence`, `verprax_get_relevant_context`
- **Behaviour Intelligence (4):** `verprax_discover_behaviour`, `verprax_get_workflow`, `verprax_get_system_dependencies`, `verprax_search_behaviour_memory`
- **Runtime Evidence (4):** `verprax_search_runtime_evidence`, `verprax_get_trace_details`, `verprax_find_related_failures`, `verprax_get_instrumentation_status`
- **Code Modifications (4):** `verprax_analyze_change`, `verprax_get_affected_behaviours`, `verprax_get_verification_plan`, `verprax_find_regression_scenarios`
- **Behaviour Contracts (4):** `verprax_list_behaviour_contracts`, `verprax_get_behaviour_contract`, `verprax_validate_behaviour_contract`, `verprax_propose_behaviour_contract`
- **Scenario Intelligence (5):** `verprax_propose_scenarios`, `verprax_get_scenario_details`, `verprax_validate_scenario`, `verprax_prepare_scenario_execution`, `verprax_get_scenario_result`
- **Failure & Regression (4):** `verprax_investigate_failure`, `verprax_prepare_failure_reproduction`, `verprax_compare_execution_results`, `verprax_get_regression_evidence`
- **Evidence & Workflow (3):** `verprax_record_verification_result`, `verprax_get_completion_evidence`, `verprax_get_server_status`

**7 Resources:** `verprax://workspace/overview`, `behaviour`, `dependencies`, `failures`, `contracts`, `regressions`, `verification`  
**7 Prompts:** `understand_project`, `investigate_bug`, `review_code_change`, `identify_regressions`, `verify_feature`, `reproduce_failure`, `explain_workflow`

</details>

<details>
<summary><b>CLI Reference &amp; Local Storage</b></summary>

```bash
verprax serve [--transport stdio|http] [--bind 127.0.0.1:8090] [--workspace PATH] [--otlp-bind 127.0.0.1:4318] [--auth-token TOKEN]
verprax install --harness <NAME> [--workspace PATH] [--binary PATH] [--dry-run]
verprax uninstall --harness <NAME> [--workspace PATH] [--dry-run]
verprax verify [--workspace PATH] [--data-dir PATH] [--affected-file PATH]... -- <PROGRAM> [ARGS...]
verprax ingest --file traces.json [--env testing] [--workspace PATH] [--data-dir PATH]
verprax analyze [--workspace PATH] [--query "duplicate order"] [--data-dir PATH]
verprax doctor [--workspace PATH] [--data-dir PATH]
verprax backup --output ./verprax-backup.json [--data-dir PATH]
verprax restore --input ./verprax-backup.json [--data-dir PATH]
verprax prune --retention-days 30 [--workspace PATH] [--data-dir PATH]
verprax version
```

Data lives locally in `~/.local/share/verprax/` (Linux), `~/Library/Application Support/verprax/` (macOS), `%LOCALAPPDATA%\verprax\` (Windows), or `$VERPRAX_DATA_DIR`, isolated per canonical workspace SHA-256.

</details>

<details>
<summary><b>Workspace Architecture (10 Pure-Rust Packages, 0 External Deps)</b></summary>

| Package | Role |
| :--- | :--- |
| `crates/core` | RFC 8259 JSON, safe YAML subset, TOML validator/escaper, SHA-256, HMAC-SHA256, CRC32, UUID v4, RFC 3339 time, loopback HTTP/1.1 server, strict JSON Schema validator, atomic fs & dead-PID file locks, stderr logger |
| `crates/domain` | Typed domain models, 7-level `EvidenceClass` provenance, `UntrustedEvidenceEnvelope` |
| `crates/security` | Linear-time recursive redactor (`key=value`, JSON, headers, JWT, PEM, keys, URLs, emails, Luhn cards), hardened SSRF guard, path confinement, secret-file filter, prompt-injection scanner |
| `crates/workspace` | Root discovery, stack profiler, AST-lite symbols, diff mapping, caller/untested-symbol analysis, depth-3 BFS blast radius, git co-change & churn hotspots, test discovery, Cargo package resolver, BM25 search, JUnit/TAP/Cargo/JSON artifact parser |
| `crates/store` | CRC32 append-only WAL + atomic snapshot compaction, mtime-coherent lock-guarded reloads, burst eviction, torn-tail recovery, backup/restore, retention pruning |
| `crates/telemetry` | OTLP/HTTP JSON trace & log parser, HTTP 5xx/exception error inference, route normalization, span enrichment, deduplication, loopback receiver |
| `crates/intelligence` | Trace tree / critical path / self-time / leaf error span, p50/p95/p99 workflows, N+1/error/latency/`CALLS`-cycle anomalies, error clustering, flaky test detection, ship-readiness gate, z-score regression detector, contract SLA evaluator/synthesizer, BM25 retrieval, root-cause ranker, safe scenario prep |
| `crates/installation` | Non-destructive backup/merge/validate/rollback installer & uninstaller for 7 AI harnesses |
| `apps/mcp-server` | `verprax` binary — STDIO + stateless HTTP MCP server (`2026-07-28`, `2025-06-18`, `2025-03-26`, `2024-11-05`) + CLI suite |
| `tests/fixtures/order-service` | End-to-end fixture crate verifying duplicate-order regression detection |

</details>

<details>
<summary><b>Development &amp; Verification Gate</b></summary>

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

CI runs automatically on **Ubuntu, macOS, Windows, MSRV 1.94**, and a dedicated **Zero External Dependencies & Unsafe Check** workflow.

</details>

---

<p align="center">
  <b>Docs:</b>
  <a href="docs/architecture/overview.md">Architecture</a> ·
  <a href="docs/security/threat-model.md">Threat Model</a> ·
  <a href="docs/security/privacy.md">Privacy</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security Policy</a>
  <br/><br/>
  <sub>Licensed under <a href="LICENSE">Apache License 2.0</a>. If Verprax saves you from one hallucinated "all green," give it a ⭐!</sub>
</p>
