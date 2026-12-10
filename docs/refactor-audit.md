# Verprax Refactor Audit — Transition to Universal Autonomous MCP Intelligence Server

## 1. Executive Summary

This audit inspects the existing **Verprax** repository prior to converting it from a standalone developer platform into a **headless, local-first, autonomous MCP intelligence server** operated directly by connected AI coding harnesses (Claude Code, OpenAI Codex, Cursor, Windsurf, Gemini CLI, VS Code / GitHub Copilot, and generic MCP clients).

### Toolchain Environment Observation
- **Preserved Brand Identity:** `Verprax` (`brand/brand.toml`), preliminary web/registry screened with zero exact conflicts. Retained consistently across all Rust crates, binaries, MCP server identity, tool prefixes (`verprax_`), and agent integrations.
- **Container Runtime Check:** The active container provides Node.js + npm (`node:sqlite`, `tsx`) and does not include `rustc`/`cargo`. Therefore:
  - The complete **first-party Rust Edition 2024 Cargo workspace** is refactored cleanly to match the headless single-binary SQLite + `rmcp` architecture (removing all standalone web/API/worker/Postgres components).
  - The live runtime execution harness (`server/mcp.ts`, `server/mcp-stdio.ts`, `server/workspace.ts`, `server/db.ts`) mirrors the exact same headless autonomous MCP protocol, workspace discovery, SQLite storage, and 32-tool intelligence surface so end-to-end MCP conformance, STDIO, Streamable HTTP, and security tests execute live in this environment.

---

## 2. Component Classification Matrix

| Component / Path | Current Role | Classification | Action & Rationale |
|---|---|---|---|
| `brand/brand.toml` & `crates/brand` | Centralized brand metadata (`Verprax`, `verprax_`, `VERPRAX_`, `verprax.reality.yaml`) | **REFINE** | Retain brand name and identifiers; update description from "platform" to "Universal Autonomous Runtime Behaviour Intelligence MCP Server". |
| `crates/domain` | Framework-independent domain types (`CanonicalEvent`, `EvidenceClass`, `BehaviourGraph`, `DiscoveredWorkflow`, `BehaviourFinding`, `ChangeAssessment`) | **KEEP** | Clean core domain model; extend with `WorkspaceProfile`, `VerificationRecord`, and `BehaviourMemoryEntry`. |
| `crates/security` | Default-deny redaction, production read-only lock, SSRF host guard, workspace path confinement | **KEEP / REFINE** | Retain all guards; add explicit secret-file deny list (`.env`, private keys, credential stores) for autonomous workspace inspection. |
| `crates/telemetry` | OTLP span normalization, SHA-256 deduplication, trace correlation | **KEEP** | Retain as internal library for optional loopback-only OTLP ingestion and trace parsing. |
| `crates/intelligence` | Workflow discovery, behaviour graph, Reality Contract YAML validator, deterministic scenario generator, regression comparator, change impact analysis | **KEEP / REFINE** | Core reusable intelligence engine; wire directly into autonomous MCP tools without requiring manual project/environment IDs. |
| `crates/workspace` *(new)* | Automatic workspace discovery & safe repository profiling | **ADD** | Implements 5-level priority workspace resolution (MCP roots → host CWD → env → git/manifest markers → indexed cache), language/framework/test command detection, git diff analysis, and secret-file exclusion. |
| `crates/database` | SQLx PostgreSQL repository + `FOR UPDATE SKIP LOCKED` job queue | **REFACTOR** | Replace mandatory PostgreSQL (`PgPool`) with zero-setup embedded **SQLite** (`SqlitePool`) stored in OS local app data directory, isolated per workspace. Remove background job queue table. |
| `migrations/0001_initial_schema.sql` | PostgreSQL multi-tenant schema (`organizations`, `background_jobs`, `users`) | **REMOVE / REPLACE** | Replace with `migrations/0001_local_sqlite_schema.sql` tailored to local-first workspace intelligence (`workspaces`, `telemetry_events`, `behaviour_memory`, `reality_contracts`, `scenarios`, `verification_results`, `audit_logs`). |
| `apps/mcp-server` | Rust `rmcp` MCP server with 5 stubbed tools requiring manual `project_id` | **REFACTOR** | Promote to the **single primary native Rust binary** (`verprax`). Consolidate `serve` (STDIO default + optional Streamable HTTP + optional loopback OTLP), `install`, `doctor`, and `version`. Wire full server-wide instructions, workspace auto-discovery, resources, prompts, and autonomous intelligence tools. |
| `apps/cli` | Separate developer CLI (`project`, `contracts`, `status`, `init`) | **REMOVE** | Eliminates redundant second developer workflow. Minimal `install`, `doctor`, `version`, and `serve` live directly in the single `verprax` binary. |
| `apps/web` | Leptos 0.8 standalone web dashboard | **REMOVE** | Conflicts with headless MCP architecture (no standalone dashboard or web platform). |
| `apps/api` | Standalone Axum REST platform server | **REMOVE** | Conflicts with headless MCP architecture (no separately operated API service). |
| `apps/worker` | Background Tokio worker polling Postgres jobs | **REMOVE** | Eliminates mandatory daemon/queue infrastructure. |
| `apps/sample-system` | Standalone sample Rust service | **REMOVE** | Eliminates sample/demo standalone app bloat. |
| `docker-compose.yml` | Mandatory PostgreSQL + Redis + MinIO service stack | **REMOVE** | Zero external services required for local MCP operation. |
| `agent-skills/` | Single generic skill folder | **REFACTOR** | Replace with comprehensive `/agent-integration/` containing canonical `shared/` instructions (`server-instructions.md`, `usage-policy.md`, `evidence-policy.md`, `safety-policy.md`), host-specific adapters for Claude Code, Codex, Cursor, Windsurf, Gemini CLI, VS Code/Copilot, Generic MCP, and a truthful `compatibility-matrix.md`. |
| `src/components/*` (`AuthGate`, `ConnectHarnessView`, `ProjectsTelemetryView`, `TokensGuardrailsView`, `ToolsAuditView`) | Authenticated 4-section web control plane + admin login + manual project/OTLP forms | **REMOVE** | Remove login gate, user administration, manual project manager, and standalone dashboard UI. Replace `src/App.tsx` with a minimal, zero-login headless MCP Integration Reference & Live Protocol Inspector for preview environments. |
| `server/mcp.ts` & `server/mcp-stdio.ts` | 23 legacy project-scoped MCP tools requiring manual setup | **REFACTOR** | Upgrade to full autonomous workspace-aware MCP server delivering `instructions` on `initialize`, automatic workspace discovery (`server/workspace.ts`), zero-login local STDIO, 32 autonomous tools (including `record_verification_result` & `get_completion_evidence`), `verprax://workspace/*` resources, and 7 investigation prompts. |
| `server/db.ts` | Local SQLite store with admin user accounts and manual project CRUD | **REFINE** | Retain SQLite persistence (`node:sqlite`); add automatic workspace registration by canonical root path, `behaviour_memory`, and `verification_results` tables so harnesses never need manual project setup or login for local operation. |
| `server/auth.ts` | Workspace admin password claim & session cookies/tokens | **REFINE** | Local STDIO operates without user login; remote/HTTP `/mcp` remains cleanly protected via optional bearer token (`VERPRAX_API_TOKEN`) + strict Origin guard (same-origin / loopback only). |
| `server/executor.ts` & `server/otlp.ts` | Real outbound HTTP allowlisted scenario runner & OTLP/HTTP redacting parser | **KEEP** | Retain as internal optional adapters invoked only under strict non-production, approval, and SSRF allowlist policies. |

---

## 3. Preserved High-Value Capabilities

No core intelligence logic is discarded. The following verified modules are preserved and promoted to the autonomous MCP engine:
1. **Redaction & Security Guards** (`crates/security`, `src/engine/verpraxEngine.ts`): Default-deny key/pattern scrubbing, production read-only lock, SSRF host/CIDR allowlist, workspace path confinement.
2. **Telemetry & Behaviour Discovery** (`crates/telemetry`, `crates/intelligence`, `server/otlp.ts`): OTLP span normalization, SHA-256 deduplication, workflow clustering, directed dependency graph construction with explicit provenance (`observed`, `declared`, `simulated`, `inferred`, `unknown`).
3. **Reality Contracts & Deterministic Scenarios** (`crates/intelligence/src/contracts.rs`, `scenarios.rs`): Strict YAML contract validation (never conflating syntax validity with runtime verification) and multi-category deterministic scenario proposals.
4. **Behaviour Comparison & Change Impact** (`crates/intelligence/src/comparison.rs`): Regression classification (`confirmed_regression`, `potential_regression`, `expected_difference`, `inconclusive`) and code-change impact mapping.
