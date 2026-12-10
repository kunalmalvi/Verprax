# Verprax — Autonomous Universal MCP Intelligence Architecture

## 1. Product Boundaries

**Verprax** is a headless, local-first **Model Context Protocol (MCP) intelligence server** designed to operate as an invisible capability inside AI coding harnesses.

- **Primary Operator:** The connected AI coding harness (Claude Code, OpenAI Codex, Cursor, Windsurf, Gemini CLI, VS Code / GitHub Copilot, or any MCP-compatible agent).
- **Human Role:** Normal software engineering through the AI harness. After one-time host installation/trust approval, the developer never opens a dashboard, creates project IDs, or manually operates a monitoring platform.
- **Zero External Infrastructure:** Single native binary (`verprax`), local SQLite storage in workspace/user data directory, host-managed STDIO lifecycle by default. No mandatory PostgreSQL, Redis, MinIO, web UI, or cloud account.

---

## 2. Lifecycle & Transport Model

```text
Developer Request
       │
       ▼
AI Coding Harness (Claude Code / Codex / Cursor / Windsurf / Gemini CLI / VS Code)
       │  Host-managed STDIO (primary) or Streamable HTTP (optional remote)
       ▼
Verprax Headless MCP Server (`verprax serve`)
  ├── MCP Protocol Layer (2025-06-18 / 2025-03-26 / 2024-11-05)
  ├── Server-Wide Autonomous Instructions (delivered during `initialize`)
  ├── Workspace Auto-Discovery (MCP roots → CWD → env → git/manifest → cache)
  ├── 32 Autonomous Intelligence Tools (minimal input, bounded output)
  ├── Active Workspace Resources (`verprax://workspace/*`)
  ├── 7 Investigation Prompts
  ├── Local SQLite Behavioural Memory (auto-initialized, workspace-isolated)
  └── Optional Loopback-Only OTLP Receiver (disabled unless enabled)
```

### Primary Transport: STDIO (`verprax serve --transport stdio`)
- Launched automatically by the AI coding harness on demand and terminated on harness exit.
- Strictly writes **only** line-delimited JSON-RPC 2.0 responses to `stdout`; all diagnostics go to `stderr`.
- JSON-RPC notifications (`notifications/initialized`, `notifications/cancelled`) emit **no output** on `stdout`.
- Requires **no separate user login** for local host-managed execution.

### Optional Secondary Transport: Streamable HTTP (`verprax serve --transport http`)
- Supports `POST /mcp` (single & batch JSON-RPC, HTTP 202 for notifications, `Mcp-Session-Id`), `GET /mcp` (SSE stream probe or HTTP 405), `DELETE /mcp` (HTTP 204 session teardown), and `GET /.well-known/mcp.json` discovery.
- Enforces strict Origin validation (same-origin + loopback only; never wildcard `*`) and optional Bearer token enforcement for shared/remote deployments.

---

## 3. Automatic Workspace Discovery (5-Level Priority)

Verprax resolves the active software repository automatically on every session without asking the user for `project_id` or `environment_id`:

1. **MCP Client Roots** (`roots/list` / session root URI when supplied by the host).
2. **Host-Configured Working Directory** (`process.cwd()` / `std::env::current_dir()`).
3. **Explicit Environment Variable** (`VERPRAX_WORKSPACE_ROOT` configured during one-time install).
4. **Approved Local Marker Walk** (upward scan bounded inside authorized root for `.git`, `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `verprax.reality.yaml`).
5. **Indexed Workspace Metadata** (previously stored profile in local SQLite keyed by canonical root path).

### Strict Workspace Safety Boundaries
- Never scans home directories or arbitrary parent directories outside authorized roots.
- Never reads `.env`, `.env.*`, `*.pem`, `*.key`, `id_rsa`, `id_ed25519`, `.npmrc`, `.netrc`, or credential stores.
- Every relative file inspection passes through canonical path confinement (`confine_path` / `confineWorkspacePath`) to prevent symlink and `..` path traversal.

---

## 4. Autonomous Usage Policy & Server Instructions

During the MCP `initialize` handshake, Verprax delivers concise, actionable `instructions` sourced canonically from `agent-integration/shared/server-instructions.md`. This teaches the harness:
- **When to call Verprax:** Starting non-trivial work (`verprax_get_workspace_context` / `verprax_get_project_intelligence`), modifying existing flows (`verprax_get_relevant_context` / `verprax_list_behaviour_contracts`), debugging bugs (`verprax_investigate_failure` / `verprax_find_related_failures`), evaluating changes (`verprax_analyze_change` / `verprax_get_verification_plan`), and closing out (`verprax_record_verification_result` / `verprax_get_completion_evidence`).
- **When NOT to call Verprax:** Trivial typo fixes, isolated comment edits, or formatting-only tasks.
- **Harness-First Execution:** Prefer running real tests and checks through the coding harness's own native shell/test runner, then submit real observed outcomes back via `verprax_record_verification_result`. Never fabricate passing results.
- **Evidence Honesty:** Always preserve provenance tags (`observed`, `declared`, `simulated`, `inferred`, `unknown`) and clearly surface coverage limitations when no runtime telemetry is attached.

---

## 5. Local SQLite Persistence Architecture

Local state is stored automatically in a single embedded SQLite database (WAL mode, foreign keys enforced, parameterized queries only):

- `workspaces`: Canonical workspace root, slug, detected languages/frameworks/test commands, git branch, replay allowlist.
- `telemetry_events`: Redacted OTLP spans/logs/events deduplicated by SHA-256 fingerprint, strictly scoped by `workspace_id`.
- `behaviour_memory`: Persistent evidence-backed records of workflows, failure patterns, edge cases, and regressions with freshness timestamps.
- `reality_contracts`: Discovered or proposed `verprax.reality.yaml` specs with independent `schema_valid` vs `runtime_verified` flags.
- `scenarios`: Deterministic and proposed verification scenarios with explicit approval flags.
- `verification_results`: Real test/scenario outcomes submitted by the AI harness (`record_verification_result`) or approved scenario adapter, linked to commit/branch/contracts.
- `audit_logs`: Immutable local record of tool invocations and guarded operations.

---

## 6. Autonomous MCP Tool Surface (32 Tools)

All tools accept minimal optional parameters and automatically resolve the active workspace:

- **Automatic Context (3):** `verprax_get_workspace_context`, `verprax_get_project_intelligence`, `verprax_get_relevant_context`
- **Behaviour Discovery (4):** `verprax_discover_behaviour`, `verprax_get_workflow`, `verprax_get_system_dependencies`, `verprax_search_behaviour_memory`
- **Runtime Evidence (4):** `verprax_search_runtime_evidence`, `verprax_get_trace_details`, `verprax_find_related_failures`, `verprax_get_instrumentation_status`
- **Code Changes (4):** `verprax_analyze_change`, `verprax_get_affected_behaviours`, `verprax_get_verification_plan`, `verprax_find_regression_scenarios`
- **Reality Contracts (5):** `verprax_list_behaviour_contracts`, `verprax_get_behaviour_contract`, `verprax_validate_behaviour_contract`, `verprax_propose_behaviour_contract`, `verprax_compare_contract_versions`
- **Scenarios (5):** `verprax_propose_scenarios`, `verprax_get_scenario_details`, `verprax_validate_scenario`, `verprax_run_approved_scenario`, `verprax_get_scenario_result`
- **Failure Investigation (4):** `verprax_investigate_failure`, `verprax_prepare_failure_reproduction`, `verprax_compare_execution_results`, `verprax_get_regression_evidence`
- **Agent Workflow & Health (3):** `verprax_record_verification_result`, `verprax_get_completion_evidence`, `verprax_get_server_status`

---

## 7. Security & Privacy Invariants

1. **Read-Only Default:** 27 of 32 tools are annotated `readOnlyHint: true` and mutate zero project source files.
2. **No Silent Code/Config Mutation:** Installer commands (`verprax install`) back up existing host configs and preserve unrelated user content in `CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, and `.cursor/rules/`.
3. **Production Lock & SSRF Guard:** Active scenario execution is unconditionally blocked on production environments and restricted to explicitly allowlisted hosts.
4. **Local-First Privacy:** Zero outbound cloud telemetry or source-code uploads by default; sensitive headers, JWTs, API keys, and emails are scrubbed before storage.
