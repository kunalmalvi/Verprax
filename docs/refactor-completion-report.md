# Verprax — Autonomous Headless MCP Refactor Completion Report

## 1. Executive Summary

Verprax has been refactored from a standalone web-platform architecture into a **Universal Autonomous Headless MCP Intelligence Server** (`verprax-mcp-server` v0.2.0) operated directly by connected AI coding harnesses (Claude Code, OpenAI Codex, Cursor, Windsurf, Gemini CLI, VS Code / GitHub Copilot, Claude Desktop, and generic MCP clients).

- **Brand preserved:** `Verprax` (`brand/brand.toml`), consistent across Rust crates, binary name (`verprax`), MCP tool namespace (`verprax_*`), resources (`verprax://workspace/*`), and agent integrations.
- **No standalone platform overhead:** Removed the standalone Leptos web dashboard, standalone API/worker binaries, standalone React workspace dashboard tabs & mandatory login gate, sample demo apps, Docker Compose stack, and external PostgreSQL/Redis/MinIO requirements.
- **Local-first headless runtime:** Embedded SQLite storage, automatic 5-level workspace discovery, host-managed STDIO as primary transport, optional Streamable HTTP (`/mcp`), server-wide instructions delivered on `initialize`, **32 autonomous minimal-input tools**, **8 resource templates** (7 active workspace resources + trace URI), and **7 workflow prompts**.

---

## 2. Architecture & Component Disposition

| Component / Path | Action | Summary |
|---|---|---|
| `apps/web`, `apps/api`, `apps/worker`, `apps/sample-system`, `apps/cli`, `agent-skills`, `docker-compose.yml`, `migrations/0001_initial_schema.sql` | **Removed** | Eliminated standalone web portal, separate multi-service infrastructure, sample demo apps, and mandatory Postgres/Redis/MinIO stack. |
| `src/components/AuthGate.tsx`, `ConnectHarnessView.tsx`, `ProjectsTelemetryView.tsx`, `TokensGuardrailsView.tsx`, `ToolsAuditView.tsx` | **Removed** | Eliminated standalone multi-tab web dashboard and mandatory login wall. |
| `Cargo.toml`, `crates/database`, `migrations/0001_local_sqlite_schema.sql` | **Refactored** | Rebuilt Rust Edition 2024 workspace around lean headless crates and zero-setup embedded `SqlitePool` (`LocalDatabase`) stored in OS local app-data directory. |
| `crates/workspace` & `server/workspace.ts` | **Added** | Implemented 5-level priority workspace discovery (MCP roots → explicit scope → `VERPRAX_WORKSPACE_ROOT` → git root → `cwd`), safe read-only `git` inspection, manifest/framework/test command detection, contract discovery, canonical path confinement, and secret file exclusion. |
| `crates/security` | **Refined** | Preserved default-deny secret redaction, production read-only locks, and SSRF allowlists; added `is_secret_file_path()` blocking `.env`, `.env.*` (except `.example`/`.sample`), private keys, `.ssh`, `.aws`, and `.gnupg`. |
| `apps/mcp-server` (`verprax` binary) | **Refactored** | Consolidated into a single native binary (`verprax serve --transport stdio|http`, `install`, `doctor`, `version`) embedding canonical server instructions via `include_str!`. |
| `agent-integration/` | **Added** | Created canonical shared policies (`server-instructions.md`, `usage-policy.md`, `evidence-policy.md`, `safety-policy.md`), host-specific adapters for Claude Code, Codex, Cursor, Windsurf, Gemini CLI, VS Code/Copilot, and Generic MCP, plus truthful `compatibility-matrix.md`. |
| `server/mcp.ts`, `server/mcp-stdio.ts`, `server/db.ts`, `server.ts` | **Refactored** | Implemented all 32 autonomous tools, `initialize.result.instructions`, `verprax://workspace/*` resources, 7 workflow prompts, verification & behavioural memory tables, zero-touch local STDIO & unclaimed `/mcp` operation, and strict `401` + `WWW-Authenticate: Bearer` enforcement once claimed/configured. |
| `src/App.tsx` | **Refactored** | Replaced standalone dashboard with a minimal, zero-login Headless MCP Integration Reference & Live Conformance Probe (auto-detected workspace, copy-ready harness configs, live 6-step JSON-RPC probe against `/mcp`, server instructions preview, and 32-tool reference). |

---

## 3. Autonomous MCP Surface Summary

- **Server-Wide Instructions:** Delivered automatically on `initialize` (`result.instructions`), loaded from `agent-integration/shared/server-instructions.md`.
- **32 Autonomous Tools (`verprax_*`):**
  - *Automatic Context (3):* `verprax_get_workspace_context`, `verprax_get_project_intelligence`, `verprax_get_relevant_context`
  - *Behaviour Discovery (4):* `verprax_discover_behaviour`, `verprax_get_workflow`, `verprax_get_system_dependencies`, `verprax_search_behaviour_memory`
  - *Runtime Evidence (4):* `verprax_search_runtime_evidence`, `verprax_get_trace_details`, `verprax_find_related_failures`, `verprax_get_instrumentation_status`
  - *Code Changes (4):* `verprax_analyze_change`, `verprax_get_affected_behaviours`, `verprax_get_verification_plan`, `verprax_find_regression_scenarios`
  - *Contracts (5):* `verprax_list_behaviour_contracts`, `verprax_get_behaviour_contract`, `verprax_validate_behaviour_contract`, `verprax_propose_behaviour_contract`, `verprax_compare_contract_versions`
  - *Scenarios (5):* `verprax_propose_scenarios`, `verprax_get_scenario_details`, `verprax_validate_scenario`, `verprax_run_approved_scenario`, `verprax_get_scenario_result`
  - *Failure Investigation (4):* `verprax_investigate_failure`, `verprax_prepare_failure_reproduction`, `verprax_compare_execution_results`, `verprax_get_regression_evidence`
  - *Agent Workflow & Health (3):* `verprax_record_verification_result`, `verprax_get_completion_evidence`, `verprax_get_server_status`
- **Resources (8 templates):** `verprax://workspace/overview`, `behaviour`, `dependencies`, `failures`, `contracts`, `regressions`, `verification`, plus `verprax://projects/{slug}/traces/{trace_id}`.
- **Prompts (7):** `understand_project`, `investigate_bug`, `review_code_change`, `identify_regressions`, `verify_feature`, `reproduce_failure`, `explain_workflow`.

---

## 4. Truthful Verification & Toolchain Disclosure

### Executed & Passing in This Container (Node.js v22 + Embedded `node:sqlite`)
1. **Unit & Engine Suite (`src/engine/verpraxEngine.test.ts`) — 6/6 passed:**
   - Default-deny redaction of headers, Bearer tokens, JWTs, API keys, and emails.
   - SHA-256 telemetry deduplication and `observed` provenance enforcement.
   - Cross-project isolation & CALLS graph generation.
   - Reality Contract schema validation strictly keeping `runtimeVerified = false` until execution evidence exists.
   - Production replay hard-block and SSRF cloud-metadata IP block.
   - Behaviour drift comparison and change impact mapping.
2. **Live MCP & Security Integration Suite (`server/server.test.ts`) — 3/3 passed (9/9 total):**
   - Zero-touch local-first MCP lifecycle: `/.well-known/mcp.json`, `initialize` with canonical `instructions`, `Mcp-Session-Id`, 32 tools with `additionalProperties: false` & MCP annotations, zero-input `verprax_get_workspace_context`, `verprax_analyze_change`, `verprax_get_verification_plan`, `verprax_record_verification_result` secret redaction, `verprax_get_completion_evidence`, `verprax_investigate_failure`, 8 resource templates, `verprax://workspace/overview`, and 7 prompts.
   - Security boundaries: path traversal (`../../etc/passwd`) blocked with `isError: true`, `.env`/private-key/`.aws` secret files excluded while `.env.example` remains readable, strict same-origin/localhost CORS (untrusted origins rejected `403`), and strict `401` + `WWW-Authenticate: Bearer` enforcement on `/mcp` whenever workspace auth is claimed or invalid/revoked tokens are sent.
   - Zero-touch STDIO transport (`processStdioLine`): `initialize` with server instructions, silent `notifications/initialized`, `ping`, 32 tools, and zero-input workspace discovery.
3. **TypeScript & Frontend Build:** `tsc --noEmit` (`npm run lint`) and `npm run build` both passed with zero errors.

### Not Executed in This Container (Environment Limitation)
- **Rust compilation (`cargo check` / `cargo test`):** `rustc` and `cargo` are not installed in this container image. All Rust crates (`Cargo.toml`, `crates/brand`, `crates/domain`, `crates/security`, `crates/workspace`, `crates/telemetry`, `crates/intelligence`, `crates/database`, `apps/mcp-server`) were refactored cleanly to match the SQLite-backed headless `rmcp` architecture, and should be compiled and tested with `cargo test --workspace` on a host with a Rust toolchain installed.
