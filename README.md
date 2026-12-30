<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax">
    <img src="docs/assets/verprax-blackbox.svg" alt="Verprax — Your AI writes code fast. Verprax checks if your real app actually works." width="100%" />
  </a>
</p>

<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI" /></a>
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/security.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/security.yml/badge.svg?branch=main" alt="Security" /></a>
  <img src="https://img.shields.io/badge/Rust-1.94%2B-F59E0B?logo=rust&logoColor=white" alt="Rust 1.94+" />
  <img src="https://img.shields.io/badge/external%20deps-0-14B8A6" alt="0 external dependencies" />
  <img src="https://img.shields.io/badge/binary-2.3%20MB-292524" alt="2.3 MB binary" />
  <img src="https://img.shields.io/badge/unsafe-forbidden-EF4444" alt="forbid unsafe" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-78716C" alt="Apache-2.0" /></a>
</p>

<p align="center">
  <a href="#why-not-just-use-your-ai">Why Verprax?</a> &nbsp;·&nbsp;
  <a href="#3-real-problems-it-catches">Real Examples</a> &nbsp;·&nbsp;
  <a href="#try-it-in-30-seconds">Quick Start</a> &nbsp;·&nbsp;
  <a href="#under-the-hood-for-engineers">For Engineers</a> &nbsp;·&nbsp;
  <a href="#reference">Reference</a>
</p>

---

**If you build apps with AI ("vibe coding"), you know this feeling:** your AI writes a whole feature in 20 seconds, says *"Everything works! All tests passed!"* — and then you open the app and checkout is broken, a field disappeared, or clicking twice created two orders.

**Verprax is a tiny safety checker (one 2.3 MB local app) that sits next to your running app and your tests — and tells you the truth before you ship.**

No coding changes to your app. No Docker. No accounts. No monthly fee. No passwords or user emails ever saved.

---

## Why Not Just Use Your AI?

Modern AI tools (Claude Code, Cursor, Codex, Windsurf, Gemini CLI, Copilot) are already great at reading code, editing files, running commands, and explaining errors. **Verprax doesn't try to redo any of that.**

It exists strictly for the jobs an AI **literally cannot do on its own**:

| What your AI already does built-in | What your AI *cannot* do alone (why Verprax exists) |
| :--- | :--- |
| Reads and edits your source files | **Watches your actually running app** while you click around — no SDK or code edits needed |
| Runs a test command and summarizes it | **Double-checks its own "All tests passed!" claim** directly against the real test file on disk |
| Chats about the current session | **Keeps user privacy safe** — strips every email, password, and token *before* saving anything |
| Reads one error when you paste it | **Spots hidden runtime bugs over time** — silent API format changes, double-click duplicate orders, slowdowns, and flaky tests |
| Writes a summary saying "looks good" | **Seals every test result against editing** — if anyone changes "failed" to "passed" later, Verprax catches it |

---

## 3 Real Problems It Catches

Every snippet below is **real output** from the actual `verprax` binary.

### 1. Your app silently broke while you were clicking around

Run `verprax record` next to your local app. It sits in the middle as you use your app normally. It **never** saves user emails, passwords, or raw responses — only the *shape* of the data (like "number" vs "text").

```text
$ verprax record --listen 127.0.0.1:9000 --upstream 127.0.0.1:3000 --service shop

2026-12-30T12:15:22.756Z [WARN] verprax: SHAPE DRIFT on GET /orders/:id (2xx): dna-44c16086d4ce ({id:int,total:num}) -> dna-4367587741c1 ({id:str,total_cents:int})
2026-12-30T12:15:22.758Z [WARN] verprax: DUPLICATE MUTATION BURST on POST /checkout within 1ms (201->201)
```

In plain English:
- Your API quietly changed `total` (a number) into `total_cents` and turned `id` into text — the kind of invisible bug that crashes frontends.
- Clicking Checkout twice in 1 millisecond succeeded **both times** — a classic double-order / double-charge risk.

### 2. Your AI said *"All tests passed!"* — when one actually failed

When an AI reports `"status": "passed"` with `exit_code: 0`, Verprax reads the real test report file (`junit.xml`, TAP, Cargo, or JSON) straight off disk and overrides the fake green:

```json
{
  "artifact_tests_failed": 1,
  "artifact_tests_total": 4,
  "artifact_warnings": [
    "CONTRADICTION DETECTED: Caller claimed 'passed', but on-disk artifact reported 1 failing test(s) (orders::rejects_duplicate_checkout). Status forced to 'failed'."
  ],
  "claim_contradicted": true,
  "effective_status": "failed",
  "verified_artifact_sha256": "0a2b4b48afa5389b110115f88b0522ada7cb783a3aa9163810d239d255077159"
}
```

### 3. One simple answer before you push or deploy

Don't want to read JSON? Just run **`verprax check`**:

```text
$ verprax check

Verprax Check — tmp-ri3wizlbiy
Verdict:  WAIT — NOT SAFE TO SHIP  (35/100)
Proof:    1 tamper-checked test receipt(s) (intact), 0 live app event(s)

Must fix first:
  [X] 1 failing or contradicted verification run(s) remain unresolved.
  [X] No passing verification recorded on current HEAD.

Try next:
  verprax verify -- <your test command>   # run tests & save real proof
  verprax record --upstream 127.0.0.1:3000 # watch your live app
```

And if anyone edits a saved `"failed"` record to say `"passed"`, `verprax receipt verify` immediately catches the edit (`EXIT=1`, `receipt_sha256 digest mismatch`) and `verprax check` locks the verdict at `0/100`.

---

## Try It in 30 Seconds

Needs **Rust 1.94+** installed (builds one tiny local program with zero extra downloads):

```bash
# 1. Install Verprax
git clone https://github.com/kunalmalvi/Verprax.git && cd Verprax && cargo install --path apps/mcp-server

# 2. Watch your running app (replace 3000 with your app's port; no code changes)
verprax record --listen 127.0.0.1:9000 --upstream 127.0.0.1:3000

# 3. Run your tests & save tamper-checked proof (replace with npm test, pytest, cargo test, etc.)
verprax verify -- cargo test

# 4. Ask in plain English: "Am I safe to ship?"
verprax check
```

**Optional — connect directly to your AI tool** (adds read/verify tools; never lets the AI run arbitrary shell commands through Verprax):

```bash
verprax install --harness claude-code --dry-run   # preview first
verprax install --harness claude-code             # safely backs up & updates config
```

Supports `claude-code`, `codex`, `cursor`, `windsurf`, `gemini-cli`, `vscode`, and `generic`. Undo anytime with `verprax uninstall --harness <name>`.

---

## Under the Hood (For Engineers)

Built for strict reliability, zero supply-chain risk, and deterministic forensic evidence:

```mermaid
flowchart LR
    W["Live HTTP Traffic<br/>verprax record"] --> F
    O["OTLP Traces &amp; Logs<br/>POST /v1/traces · /v1/logs"] --> F
    T["Test Runs &amp; Artifacts<br/>verprax verify · JUnit/TAP/Cargo/JSON"] --> F
    C["Reality Contracts<br/>verprax.reality.yaml"] --> F

    subgraph F["Pure Rust std Binary (2.3 MB · 0 External Crates · 0 Unsafe)"]
      direction TB
      R["Zero-PII JSON DNA + Redactor<br/>Keys · JWT · PEM · URLs · Luhn · k=v"]
      A["Forensic Engines<br/>Shape Drift · Duplicate Mutations · N+1<br/>CALLS Cycles · Error Clusters · Flaky Matrix<br/>Whole-Trace z-Score · Leaf Span Root Cause"]
      L["CRC32 WAL + SHA-256 Receipt Chain<br/>Mtime-Coherent Lock · Dead-PID Recovery<br/>Atomic Snapshots · Tamper Detection"]
      R --> A --> L
    end

    L --> H["verprax check<br/>Plain-English Verdict (0-100)"]
    L --> M["31 MCP Tools · 7 Resources · 7 Prompts<br/>STDIO &amp; Loopback Streamable HTTP"]
```

### Living Reality Contracts (`verprax.reality.yaml`)

Define rules your running app must obey. Parsed by a zero-dependency safe YAML subset (rejects tabs, duplicate keys, anchors, and aliases), and **never** marked `runtime_verified: true` just because the YAML parses — only real traces or corroborated artifacts can pass it:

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

### Technical & Security Guarantees

- **Zero supply chain:** `Cargo.lock` is **1.4 KB** — **0** external crates.io dependencies, **0** C libraries (`libsqlite3`), **0** Node/Python runtimes, **0** Docker containers, **0** outbound cloud calls.
- **`#![forbid(unsafe_code)]`** enforced across all 10 workspace packages and gated in CI.
- **No MCP shell execution:** AI agents cannot execute shell commands through Verprax. `verprax verify` is CLI-only and invokes `<PROGRAM>` directly without `sh -c` or `cmd /C`.
- **Zero-PII by construction:** `verprax record` stores only structural JSON key/type DNA and SHA-256 body digests. Queries, logs, and telemetry pass through a linear-time zero-ReDoS recursive redactor before persistence.
- **Hardened networking & storage:** Loopback-only listeners by default; strict host/port `Origin` checks blocking DNS-rebinding lookalikes (`http://localhost.evil.com`, `http://127.0.0.1.nip.io`); Bearer auth required on non-loopback binds; SSRF guard blocking metadata endpoints and decimal/hex/octal/shortened IPv4 (`127.1`, `0x7f.0.0.1`); production environments unconditionally locked read-only; CRC32 WAL with torn-tail recovery, mtime-coherent locking, dead-PID stale-lock cleanup, and SHA-256 hash-chained receipts.
- **Extra forensic engines:** OTLP HTTP 5xx and exception inference even when `status.code = 0` (`UNSET`); N+1 bursts (`>= 4x`), p99 tail outliers, and DFS `CALLS`-graph cycle detection; canonical SHA-256 error signature clustering (`new_regression` / `known_recurring` / `resolved`); same-commit flaky test detection; chronological whole-trace two-proportion z-score regression checks; calibrated `p95×1.5` contract synthesis; prompt-injection signal framing (`UntrustedEvidenceEnvelope`).

---

## Reference

<details>
<summary><b>All CLI Commands &amp; Local Storage</b></summary>

```bash
verprax check   [--workspace PATH] [--data-dir PATH] [--json]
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

Data is stored locally in `~/.local/share/verprax/` (Linux), `~/Library/Application Support/verprax/` (macOS), `%LOCALAPPDATA%\verprax\` (Windows), or `$VERPRAX_DATA_DIR`, isolated by canonical workspace SHA-256.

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
<summary><b>10 Pure-Rust Packages</b></summary>

| Package | Responsibility |
| :--- | :--- |
| `crates/core` | RFC 8259 JSON, safe YAML subset, TOML editor/validator, SHA-256, HMAC-SHA256, CRC32, UUID v4, RFC 3339 time, loopback HTTP/1.1, strict JSON Schema validator, atomic fs & dead-PID locks, stderr logger |
| `crates/domain` | Typed models, 7-level `EvidenceClass` provenance, `UntrustedEvidenceEnvelope` |
| `crates/security` | Linear-time recursive redactor, SSRF guard, path confinement, secret-file filter, prompt-injection audits |
| `crates/telemetry` | OTLP/HTTP JSON traces & logs, HTTP 5xx/exception inference, loopback HTTP flight recorder (`recorder.rs`), zero-PII JSON DNA & duplicate-mutation detector |
| `crates/store` | CRC32 WAL + atomic snapshot compaction, mtime-coherent lock reloads, burst eviction, SHA-256 hash-chained receipt ledger (`ExecutionReceipt`), backup/restore |
| `crates/intelligence` | Trace span trees, N+1/cycle/shape-drift/non-idempotent-burst anomaly detection, error clustering, flaky test matrix, ship-readiness gate, z-score regression, calibrated contract SLAs, root-cause ranker, safe scenario prep |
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

CI runs automatically on **Ubuntu, macOS, Windows, MSRV 1.94**, and a dedicated **Zero External Dependencies & Unsafe Check** workflow.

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
  <sub>Apache License 2.0 (<a href="LICENSE">LICENSE</a>). Zero dependencies. Built for real proof.</sub>
</p>
