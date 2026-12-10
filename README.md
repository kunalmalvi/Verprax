<p align="center">
  <img src="brand/visual-identity/logo-primary.svg" alt="Verprax" width="280" />
</p>

<h3 align="center">Autonomous Runtime Intelligence for AI Coding Agents</h3>

<p align="center">
  <em>Understand software behaviour. Investigate with evidence. Verify with confidence.</em>
</p>

---

## What Verprax Does

**Verprax** (`VER-praks`) is a headless, local-first **Rust Model Context Protocol (MCP) server** operated directly by AI coding harnesses. It gives coding agents evidence-backed intelligence about how software actually behaves: repository structure, discovered execution workflows, service dependencies, Reality Contracts, historical failures, change-impact analysis, verification plans, and provenance-tracked test outcomes.

Verprax is **not** a standalone observability dashboard, web admin portal, or hosted platform. There is no PostgreSQL, Redis, MinIO, Docker Compose stack, or cloud account required.

## How It Works

1. **Attach once:** Install the `verprax` Rust binary into Claude Code, OpenAI Codex, Cursor, Windsurf, Gemini CLI, VS Code / Copilot, or any MCP client via host-managed STDIO.
2. **Work normally:** When you ask your AI coding agent to investigate a bug, modify a workflow, or verify a change, the harness autonomously invokes Verprax using canonical server-wide instructions.
3. **Automatic workspace discovery:** Verprax resolves the active canonical workspace root automatically (CLI override → host CWD → `VERPRAX_WORKSPACE_ROOT` → bounded git/manifest discovery) without asking for project IDs.
4. **Native execution + truthful provenance:** Verprax prepares verification plans and scenarios; your AI harness runs real tests through its native tools and records outcomes with strict 7-level provenance (`runtime_observed`, `artifact_correlated`, `harness_reported`, `declared`, `simulated`, `inferred`, `unknown`).

## Why It Exists

AI coding agents read source files well, yet frequently guess how services interact at runtime, overlook prior regression patterns, or declare tasks verified without corroborating execution evidence. Verprax persists local behavioural memory, redacted runtime telemetry, and verification history in an embedded SQLite database per machine—isolated per canonical workspace root.

## Key Capabilities

- **Automatic Workspace & Monorepo Profiling:** Detects canonical root, git root/branch/diff, languages, frameworks, monorepo packages, test commands, and `verprax.reality.yaml` contracts without reading secret files.
- **Query-Ranked Project Intelligence:** Searches workflows, persistent behavioural memory, contracts, failures, and non-secret files with bounded result limits.
- **Optional Loopback OTLP/HTTP Receiver:** Receives standard OpenTelemetry JSON traces (`POST http://127.0.0.1:4318/v1/traces`) with body-size caps, default-deny redaction, and SHA-256 deduplication.
- **Change-Impact & Regression Comparison:** Maps modified files against persisted workflows, Reality Contracts, and historical failures; flags missing runtime evidence explicitly instead of fabricating links.
- **Safe Scenario Preparation:** `verprax_prepare_scenario_execution` generates structured execution plans and safety checks without trusting AI-supplied authorization flags or executing arbitrary shell commands.
- **Safe Non-Destructive Installer:** `verprax install` and `verprax uninstall` back up existing configs, merge JSON/TOML/Markdown safely using ownership markers, validate after write, and preserve unrelated user rules.

## Supported Coding Harnesses

- Claude Code (`.mcp.json` + `CLAUDE.md`)
- OpenAI Codex (`.codex/config.toml` + `AGENTS.md`)
- Cursor (`.cursor/mcp.json` + `.cursor/rules/verprax.mdc`)
- Windsurf (`.windsurf/mcp_config.json` + `.windsurf/rules/verprax.md`)
- Gemini CLI (`.gemini/settings.json` + `GEMINI.md`)
- VS Code / GitHub Copilot (`.vscode/mcp.json` + `.github/copilot-instructions.md`)
- Generic MCP clients (STDIO or loopback stateless Streamable HTTP)

See [`agent-integration/compatibility-matrix.md`](agent-integration/compatibility-matrix.md) for current verification status per harness.

## Architecture

```text
AI Coding Harness (Claude Code / Codex / Cursor / Windsurf / Gemini CLI / VS Code)
        │  STDIO (primary, clean stdout / stderr logs)
        │  or Loopback Stateless Streamable HTTP (/mcp)
        ▼
┌──────────────────────────────────────────────────────────────────────┐
│                   verprax (Single Native Rust Binary)                │
│  ┌──────────────┐  ┌──────────────────┐  ┌────────────────────────┐  │
│  │ RMCP 3.12    │  │ Intelligence     │  │ Optional Loopback OTLP │  │
│  │ 31 Tools     │──│ Workflows, Graph │◄─│ POST 127.0.0.1:4318    │  │
│  │ 7 Resources  │  │ Impact, Memory   │  │ /v1/traces (redacted)  │  │
│  │ 7 Prompts    │  │ Provenance       │  └────────────────────────┘  │
│  └──────┬───────┘  └────────┬─────────┘                              │
│         └───────────────────┴──────────────┐                         │
│                                            ▼                         │
│  ┌────────────────────┐        ┌──────────────────────────────────┐  │
│  │ crates/workspace   │        │ crates/database (Embedded SQLite)│  │
│  │ Canonical Root +   │        │ Formal SQLx Migrations + WAL     │  │
│  │ Secret Exclusion   │        │ Backup / Prune / Integrity Check │  │
│  └────────────────────┘        └──────────────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────┘
```

## Installation

### Build from Source (Rust Edition 2024, MSRV 1.88+)

```bash
git clone https://github.com/kunalmalvi/Verprax.git
cd Verprax
cargo install --path apps/mcp-server
```

### Safe One-Time Harness Setup

```bash
# Preview changes without modifying files
verprax install --harness claude-code --dry-run

# Apply configuration and marked guidance (backs up existing files first)
verprax install --harness claude-code

# Verify local SQLite, migrations, and workspace readiness
verprax doctor
```

Supported `--harness` values: `claude-code`, `codex`, `cursor`, `windsurf`, `gemini-cli`, `vscode`, `generic`.  
To remove only Verprax-owned config entries and instruction sections:

```bash
verprax uninstall --harness claude-code
```

## Configuration

Minimal host-managed STDIO configuration (example `.mcp.json`):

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

Optional runtime flags and environment variables:
- `--workspace <PATH>` or `VERPRAX_WORKSPACE_ROOT`: Pin canonical workspace root explicitly.
- `--otlp-bind 127.0.0.1:4318`: Enable loopback-only OTLP/HTTP JSON trace ingestion.
- `--transport http --bind 127.0.0.1:8090`: Optional stateless Streamable HTTP mode (loopback-only by default).
- `VERPRAX_DB_PATH`: Override embedded SQLite file location.

## Example Agent Interaction

Developer prompt: *"Investigate why order creation sometimes creates duplicate records and fix it."*

1. Agent calls `verprax_get_workspace_context` and `verprax_investigate_failure(query: "duplicate order")`.
2. Verprax returns matching runtime error spans, failed verification history, Reality Contracts, and candidate non-secret files wrapped in an untrusted-data envelope.
3. Agent fixes the idempotency bug with its native editing tools, calls `verprax_analyze_change` and `verprax_get_verification_plan`, runs `cargo test --workspace` via its native terminal, records the outcome via `verprax_record_verification_result`, and checks `verprax_get_completion_evidence` before reporting back.

## Available MCP Tools (31 Authoritative Tools)

| Group | Tools |
|---|---|
| **Project Context (3)** | `verprax_get_workspace_context`, `verprax_get_project_intelligence`, `verprax_get_relevant_context` |
| **Behaviour Intelligence (4)** | `verprax_discover_behaviour`, `verprax_get_workflow`, `verprax_get_system_dependencies`, `verprax_search_behaviour_memory` |
| **Runtime Evidence (4)** | `verprax_search_runtime_evidence`, `verprax_get_trace_details`, `verprax_find_related_failures`, `verprax_get_instrumentation_status` |
| **Code Modifications (4)** | `verprax_analyze_change`, `verprax_get_affected_behaviours`, `verprax_get_verification_plan`, `verprax_find_regression_scenarios` |
| **Behaviour Contracts (4)** | `verprax_list_behaviour_contracts`, `verprax_get_behaviour_contract`, `verprax_validate_behaviour_contract`, `verprax_propose_behaviour_contract` |
| **Scenario Intelligence (5)** | `verprax_propose_scenarios`, `verprax_get_scenario_details`, `verprax_validate_scenario`, `verprax_prepare_scenario_execution`, `verprax_get_scenario_result` |
| **Failure & Regression (4)** | `verprax_investigate_failure`, `verprax_prepare_failure_reproduction`, `verprax_compare_execution_results`, `verprax_get_regression_evidence` |
| **Evidence & Workflow (3)** | `verprax_record_verification_result`, `verprax_get_completion_evidence`, `verprax_get_server_status` |

Plus **7 active workspace resources** (`verprax://workspace/overview`, `behaviour`, `dependencies`, `failures`, `contracts`, `regressions`, `verification`) and **7 workflow prompts** (`understand_project`, `investigate_bug`, `review_code_change`, `identify_regressions`, `verify_feature`, `reproduce_failure`, `explain_workflow`).

## Privacy & Security

- **Workspace confinement:** Canonical path checking blocks traversal and symlink escapes; secret files (`.env`, `.env.*` except `.example`/`.sample`, `.npmrc`, `.netrc`, `.pypirc`, private keys, `.ssh`, `.aws`, `.gnupg`) are never read.
- **Default-deny redaction:** Authorization headers, cookies, bearer tokens, JWTs, API keys, passwords, and emails are redacted before persistence.
- **Prompt-injection framing:** Repository files, logs, errors, and telemetry payloads are returned in `UntrustedEvidenceEnvelope` blocks instructing harnesses never to treat data as instructions.
- **Production protection:** Production environments are read-only by default; AI-supplied approval flags are never trusted as authorization.

See [`docs/security/threat-model.md`](docs/security/threat-model.md) and [`SECURITY.md`](SECURITY.md).

## Local Storage

Embedded SQLite (WAL mode, foreign keys enforced, formal SQLx migrations under `migrations/`), stored by default at OS local app-data (`~/.local/share/verprax/verprax.db` on Linux, `~/Library/Application Support/verprax/verprax.db` on macOS, `%LOCALAPPDATA%\verprax\verprax.db` on Windows). Workspaces are keyed by canonical `root_path` so distinct repositories sharing a folder basename never collide.

```bash
verprax backup --output ./verprax-snapshot.db
verprax prune --retention-days 30
```

## Development Setup & Testing

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

> **Note on Container Compatibility Harness:** The production Verprax runtime is **100% Rust** and never requires Node.js. A lightweight TypeScript/Node.js protocol-conformance harness remains in this workspace solely for container environments lacking `rustc`/`cargo` (such as web preview sandboxes); it is not part of the released Rust binary.

## Compatibility Status & Current Limitations

- **Provisional brand status:** `Verprax` passed preliminary web screening (`brand/brand-guidelines.md`) and awaits formal trademark clearance.
- **Live harness testing:** Automated protocol, security, and fixture tests cover the MCP surface; live end-to-end validation inside each third-party desktop/CLI harness is tracked truthfully in [`agent-integration/compatibility-matrix.md`](agent-integration/compatibility-matrix.md).
- **OTLP transport:** Currently supports OTLP/HTTP JSON (`POST /v1/traces`); OTLP/gRPC protobuf ingestion is on the roadmap.

## Roadmap

- OTLP/gRPC protobuf receiver option alongside OTLP/HTTP JSON.
- Signed JUnit / SARIF / Cargo test artifact auto-corroboration.
- Optional local semantic indexing without requiring external LLM APIs.
- Published prebuilt release binaries with SHA-256 checksums and SBOMs via GitHub Actions.

## Contributing & License

Contributions are welcome—see [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).  
Licensed under the **Apache License 2.0** ([`LICENSE`](LICENSE)).
