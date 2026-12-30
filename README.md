<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax">
    <img src="docs/assets/verprax-blackbox.svg" alt="Verprax — Black-Box Flight Recorder and Tamper-Evident Proof Engine" width="100%" />
  </a>
</p>

<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI" /></a>
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/security.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/security.yml/badge.svg?branch=main" alt="Security" /></a>
  <img src="https://img.shields.io/badge/Rust-1.94%2B-F59E0B?logo=rust&logoColor=white" alt="Rust 1.94+" />
  <img src="https://img.shields.io/badge/crates.io%20deps-0-14B8A6" alt="0 external deps" />
  <img src="https://img.shields.io/badge/binary-2.3%20MB-292524" alt="2.3 MB binary" />
  <img src="https://img.shields.io/badge/unsafe-forbidden-EF4444" alt="forbid unsafe" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-78716C" alt="Apache-2.0" /></a>
</p>

<p align="center">
  <a href="#the-three-forensic-exhibits">Exhibits</a> &nbsp;·&nbsp;
  <a href="#launch-in-three-commands">Launch</a> &nbsp;·&nbsp;
  <a href="#reality-contracts">Reality Contracts</a> &nbsp;·&nbsp;
  <a href="#architecture">Architecture</a> &nbsp;·&nbsp;
  <a href="#mcp-surface--reference">Reference</a>
</p>

---

**Verprax is a flight data recorder for live software — built in pure Rust `std` with zero external dependencies.**

Code-reading tools inspect your **blueprint**. Guardrail tools remember your **rules**. **Verprax puts the running program on the witness stand.**

Drop one **2.3 MB binary** in front of any local HTTP service, test command, or OpenTelemetry stream. Without installing a single SDK or running Docker, Verprax:

1. **Intercepts live wire traffic** and distills every JSON response into **zero-PII structural DNA** (`{id:int,total:num}`) — catching silent breaking API drift and duplicate `POST` bursts while throwing away every secret, email, and literal value.
2. **Cross-examines test claims against reality** — if an AI coding agent reports `"passed"` while `junit.xml` failed or `exit_code != 0`, Verprax overrides the verdict to `"failed"`.
3. **Seals every execution in a SHA-256 hash chain** — edit one word in storage and `verprax receipt verify` immediately breaks, names the tampered ID, and locks `ship_readiness` to `BLOCKED (0/100)`.
4. **Enforces living `verprax.reality.yaml` contracts** — latency SLAs (`<= 50ms`, `within 2s`), N+1 guards, secret-leak bans, and duplicate-key prohibitions verified strictly against real runtime evidence.

> **Entire `Cargo.lock`: `1.4 KB`. External crates: `0`. C libraries: `0`. `unsafe` blocks: `0`. Cloud accounts: `0`.**

---

## The Three Forensic Exhibits

Every line below is **verbatim output** produced by the real `verprax` binary.

### Exhibit A — Zero-SDK Wiretap: Silent API Drift & Double-Submit Caught (0 PII Stored)

Put `verprax record` in front of any running API. No OpenTelemetry SDK. No code edits. No raw bodies written to disk.

```text
$ verprax record --listen 127.0.0.1:9000 --upstream 127.0.0.1:3000 --service shop

2026-12-30T12:15:22.756Z [WARN] verprax: SHAPE DRIFT on GET /orders/:id (2xx): dna-44c16086d4ce ({id:int,total:num}) -> dna-4367587741c1 ({id:str,total_cents:int})
2026-12-30T12:15:22.758Z [WARN] verprax: DUPLICATE MUTATION BURST on POST /checkout within 1ms (201->201)
```

Your API silently mutated `total: num` into `total_cents: int` and `id: int` into `id: str` — and accepted two identical `POST /checkout` mutations **1 ms apart** with `201 -> 201`. Verprax caught both over the loopback wire while storing **only** the structural type tree and body SHA-256 hash.

### Exhibit B — Agent Claims `"passed"`, Artifact Proves `"failed"`

An AI coding agent calls `verprax_record_verification_result` with `"status": "passed"` and `"exit_code": 0` while `junit.xml` on disk still contains a failing test:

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
  "failing_test_names": ["orders::rejects_duplicate_checkout"],
  "status": "recorded_as_failed_artifact_mismatch",
  "verified_artifact_sha256": "0a2b4b48afa5389b110115f88b0522ada7cb783a3aa9163810d239d255077159"
}
```

### Exhibit C — Edit One Record on Disk, Break the Receipt Chain

Every verification run is sealed into an append-only SHA-256 chain (`prev_receipt_sha256` -> `receipt_sha256`). Flipping `"status": "failed"` to `"status": "passed"` in `snapshot.json` fails immediately:

```text
$ verprax receipt verify
```

```json
{
  "head_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
  "ok": false,
  "reason": "receipt_sha256 digest mismatch",
  "receipt_count": 1,
  "tampered_at_seq": 1,
  "tampered_verification_id": "ver-47d03ec3e80c"
}
```

`EXIT=1` — and `verprax_get_completion_evidence` automatically forces `ship_readiness` to `blocked` (`0/100`).

---

## Launch in Three Commands

Requires **Rust 1.94+** (Edition 2024). Zero crates.io downloads needed at runtime.

```bash
# 1. Build & install the single 2.3 MB binary
git clone https://github.com/kunalmalvi/Verprax.git && cd Verprax && cargo install --path apps/mcp-server

# 2. Black-box record any local HTTP service (zero SDKs, zero PII stored)
verprax record --listen 127.0.0.1:9000 --upstream 127.0.0.1:3000 --service api

# 3. Execute tests directly (no shell), hash stdout+stderr, and verify the sealed chain
verprax verify -- cargo test --workspace && verprax receipt verify
```

Connect Verprax to your AI coding harness as a local **STDIO MCP server** (safe backup, merge, validate, rollback — zero agent shell-execution tools exposed):

```bash
verprax install --harness claude-code --dry-run
verprax install --harness claude-code
```

Works with `claude-code`, `codex`, `cursor`, `windsurf`, `gemini-cli`, `vscode`, and `generic` — or add `verprax serve --transport stdio` directly to `.mcp.json`.

---

## Reality Contracts

Specs in Markdown rot. **`verprax.reality.yaml` is tested against live wire traffic, OpenTelemetry spans, and SHA-256 artifacts** — parsed by a zero-dependency safe YAML subset (rejects tabs, duplicate keys, anchors, and aliases):

```yaml
schema_version: "1.0"
contract:
  id: "checkout-flow"
  name: "Checkout Runtime Guarantees"
  version: 1
scope:
  services: ["shop"]
  environments: ["local", "testing"]
requirements:
  - id: "req-create-order"
    actions:
      - operation: "POST /orders"
    expected:
      - "p95 latency remains <= 150ms"
    prohibited:
      - "No unredacted secrets in telemetry"
      - "No duplicate key violation"
    severity: "critical"
verification:
  methods: ["api", "state_assertion"]
```

- A contract is **never** marked `runtime_verified: true` just because its YAML parses.
- Draft one straight from observed traffic with `verprax_propose_behaviour_contract` — Verprax auto-calibrates **`p95×1.5` SLA thresholds** and adds N+1 guards automatically.
- **Production is locked read-only:** active replay and flight recording unconditionally refuse `production` / `prod` / `prd` / `live`.

---

## What Runs Inside the Black Box

```mermaid
flowchart LR
    W["Live HTTP Traffic<br/>verprax record"] --> F
    O["OTLP Traces &amp; Logs<br/>POST /v1/traces · /v1/logs"] --> F
    T["Test Runs &amp; Artifacts<br/>verprax verify · JUnit/TAP/Cargo"] --> F
    C["Reality Contracts<br/>verprax.reality.yaml"] --> F

    subgraph F["Single Pure-Rust std Binary (2.3 MB · 0 Deps · 0 Unsafe)"]
      direction TB
      R["Zero-PII JSON DNA + Redactor<br/>Keys · JWT · PEM · URLs · Luhn · k=v"]
      A["Forensic Engines<br/>Shape Drift · Double-Submit Bursts · N+1<br/>CALLS Cycles · Error Clusters · Flaky Matrix<br/>Whole-Trace z-Score · Leaf Span Root Cause"]
      L["CRC32 WAL + SHA-256 Receipt Chain<br/>Mtime-Coherent Lock · Dead-PID Recovery<br/>Atomic Snapshots · Tamper Detection"]
      R --> A --> L
    end

    L --> V["Ship-Readiness Gate<br/>ready · warnings · blocked (0-100)"]
    L --> M["31 MCP Tools · 7 Resources · 7 Prompts<br/>STDIO &amp; Loopback Streamable HTTP"]
```

### Forensic Capabilities Beyond the Three Exhibits

- **Zero-SDK OTLP Auto-Inference:** Even when an instrumented app leaves OTel `status.code = 0` (`UNSET`), Verprax marks HTTP `5xx` responses and `exception` events as `EventStatus::Error`, captures `exception.type`, and enriches generic span names (`POST`, `HTTP`) from `http.route` / `url.path`.
- **Whole-Trace Statistical Regression:** Splits execution history into chronological **whole traces** (never slicing a distributed trace in half) and runs two-proportion z-score checks alongside p95/p99 tail-latency spike detection.
- **Canonical Error Signature Clustering:** Strips UUIDs, hex IDs, timestamps, numbers, `k=v`, and quoted literals into stable SHA-256 `sig-<hex>` clusters, separating **`new_regression`** from **`known_recurring`** and **`resolved`**.
- **Same-Commit Flaky Test Detection:** Spots commands and test names that oscillate pass/fail — including passing **and** failing on the exact same `git_commit` — with `stability_score` (`0.0..=1.0`).
- **Deterministic Ship-Readiness Gate:** Rolls failing runs, violated Reality Contracts, critical anomalies (N+1 bursts, cyclic `CALLS`, API shape drift, duplicate mutations), flaky tests, new error clusters, stale commits, and receipt-chain integrity into one auditable `ready` / `ready_with_warnings` / `blocked` verdict.

---

## Security Architecture

- **`#![forbid(unsafe_code)]`** across every crate, enforced by CI on every push.
- **Zero MCP shell-execution tools:** AI agents can never run arbitrary commands through Verprax. `verprax verify` is CLI-only and invokes `<PROGRAM>` directly (no `sh -c` / `cmd /C`).
- **Zero-PII by construction:** `verprax record` persists only JSON key/type DNA + body SHA-256 hashes; query strings and telemetry attributes pass through a linear-time, zero-ReDoS recursive redactor (Bearer/Basic, JWT, PEM, API keys, DB URLs, emails, Luhn cards, plain-text/JSON `key=value`).
- **Loopback & DNS-rebinding lock:** Rejects lookalike `Origin` headers (`http://localhost.evil.com`, `http://127.0.0.1.nip.io`, `http://[::1]evil.com`), blocks non-loopback binds without `--auth-token`, and blocks shortened/hex/octal IPv4 SSRF bypasses (`127.1`, `0x7f.0.0.1`, `0177.0.0.1`) and cloud metadata endpoints.
- **Path confinement & prompt-injection framing:** Blocks symlink escapes and secret files (`.env*`, `.pem`, `.key`, `.ssh/`, `.aws/`, `.kube/config`); wraps untrusted data in `UntrustedEvidenceEnvelope` with injection-signal audits.

---

## MCP Surface & Reference

<details>
<summary><b>CLI Subcommands &amp; Storage Location</b></summary>

```bash
verprax record  --upstream 127.0.0.1:3000 [--listen 127.0.0.1:9000] [--service app] [--env local] [--max-requests N]
verprax verify  [--workspace PATH] [--affected-file PATH]... -- <PROGRAM> [ARGS...]
verprax receipt verify [--data-dir PATH]
verprax serve   [--transport stdio|http] [--bind 127.0.0.1:8090] [--otlp-bind 127.0.0.1:4318] [--auth-token TOKEN]
verprax ingest  --file traces.json [--env testing] [--workspace PATH]
verprax analyze [--workspace PATH] [--query "symptom"]
verprax doctor  [--workspace PATH] [--data-dir PATH]
verprax backup  --output ./verprax-backup.json
verprax restore --input ./verprax-backup.json
verprax prune   --retention-days 30
verprax install|uninstall --harness <NAME> [--dry-run]
```

Stored locally in `~/.local/share/verprax/` (Linux), `~/Library/Application Support/verprax/` (macOS), `%LOCALAPPDATA%\verprax\` (Windows), or `$VERPRAX_DATA_DIR`, isolated per canonical workspace SHA-256.

</details>

<details>
<summary><b>31 MCP Tools · 7 Resources · 7 Prompts (Strict <code>additionalProperties: false</code>)</b></summary>

- **Verification & Proof (3):** `verprax_record_verification_result`, `verprax_get_completion_evidence`, `verprax_get_server_status`
- **Runtime Evidence (4):** `verprax_search_runtime_evidence`, `verprax_get_trace_details`, `verprax_find_related_failures`, `verprax_get_instrumentation_status`
- **Behaviour Discovery (4):** `verprax_discover_behaviour`, `verprax_get_workflow`, `verprax_get_system_dependencies`, `verprax_search_behaviour_memory`
- **Failure & Regression (4):** `verprax_investigate_failure`, `verprax_prepare_failure_reproduction`, `verprax_compare_execution_results`, `verprax_get_regression_evidence`
- **Reality Contracts (4):** `verprax_list_behaviour_contracts`, `verprax_get_behaviour_contract`, `verprax_validate_behaviour_contract`, `verprax_propose_behaviour_contract`
- **Scenarios (5):** `verprax_propose_scenarios`, `verprax_get_scenario_details`, `verprax_validate_scenario`, `verprax_prepare_scenario_execution`, `verprax_get_scenario_result`
- **Change & Verification Scope (4):** `verprax_analyze_change`, `verprax_get_affected_behaviours`, `verprax_get_verification_plan`, `verprax_find_regression_scenarios`
- **Workspace Context (3):** `verprax_get_workspace_context`, `verprax_get_project_intelligence`, `verprax_get_relevant_context`

**Resources:** `verprax://workspace/overview`, `behaviour`, `dependencies`, `failures`, `contracts`, `regressions`, `verification`  
**Prompts:** `understand_project`, `investigate_bug`, `review_code_change`, `identify_regressions`, `verify_feature`, `reproduce_failure`, `explain_workflow`

</details>

<details>
<summary><b>10 Pure-Rust Packages (Zero External Crates)</b></summary>

| Package | Responsibility |
| :--- | :--- |
| `crates/core` | JSON (RFC 8259), safe YAML subset, TOML editor/validator, SHA-256, HMAC-SHA256, CRC32, UUID v4, RFC 3339 time, loopback HTTP/1.1, strict JSON Schema validator, atomic fs & dead-PID locks, stderr logger |
| `crates/domain` | Typed models, 7-level `EvidenceClass` provenance, `UntrustedEvidenceEnvelope` |
| `crates/security` | Linear-time recursive redactor, SSRF guard, path confinement, secret-file filter, prompt-injection audits |
| `crates/telemetry` | OTLP/HTTP JSON traces & logs, HTTP 5xx/exception inference, **loopback HTTP flight recorder (`recorder.rs`)**, **zero-PII JSON DNA & duplicate-mutation detector** |
| `crates/store` | CRC32 WAL + atomic snapshot compaction, mtime-coherent lock reloads, burst eviction, **SHA-256 hash-chained receipt ledger (`ExecutionReceipt`)**, backup/restore |
| `crates/intelligence` | Trace span trees, N+1/cycle/**shape-drift**/**non-idempotent-burst** anomaly detection, error clustering, flaky test matrix, ship-readiness gate, z-score regression, calibrated contract SLAs, root-cause ranker, safe scenario prep |
| `crates/workspace` | Root discovery, profiling, diff/symbol/test mapping, BM25 search, JUnit/TAP/Cargo/JSON artifact parser |
| `crates/installation` | Non-destructive backup/merge/validate/rollback installer for 7 harnesses |
| `apps/mcp-server` | `verprax` binary: STDIO + stateless HTTP MCP (`2026-07-28`, `2025-06-18`, `2025-03-26`, `2024-11-05`) + CLI suite |
| `tests/fixtures/order-service` | End-to-end duplicate-order regression fixture |

</details>

<details>
<summary><b>Build &amp; Verify From Source</b></summary>

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

Tested automatically in CI on **Ubuntu, macOS, Windows, MSRV 1.94**, plus a dedicated **Zero External Dependencies & Unsafe Check** workflow.

</details>

---

<p align="center">
  <a href="docs/architecture/overview.md">Architecture</a> ·
  <a href="docs/security/threat-model.md">Threat Model</a> ·
  <a href="docs/security/privacy.md">Privacy</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a>
  <br/>
  <sub>Apache License 2.0 (<a href="LICENSE">LICENSE</a>). Zero dependencies. Zero excuses.</sub>
</p>
