# Verprax Production-Readiness & Refactoring Report

**Repository:** `https://github.com/kunalmalvi/Verprax`  
**Primary Runtime:** Rust (`Edition 2024`, MSRV `1.88`, `rmcp 3.12`, embedded SQLite via `sqlx::migrate!`)  
**Product Mode:** Headless, local-first, autonomous Model Context Protocol (MCP) server

---

## 1. Executive Summary

All 16 audited discrepancies documented in [`docs/engineering/repository-audit.md`](repository-audit.md) (Issues A–P) have been systematically remediated across the Rust workspace, embedded SQLite migrations, telemetry receiver, intelligence engine, safe harness installer, SVG brand system, documentation, open-source governance, controlled Rust test fixture, CI/CD pipelines, and the container compatibility/protocol-verification mirror.

## 2. Completed Architecture & Engineering Deliverables

| Area | Key Deliverables |
| --- | --- |
| **Brand & Identity** | Fixed `crates/brand/src/lib.rs` `include_str!("../../../brand/brand.toml")` compile bug, canonicalized `https://github.com/kunalmalvi/Verprax`, added startup validation, and created full SVG vector suite under `brand/visual-identity/` (`logo-primary.svg`, `logo-compact.svg`, `symbol.svg`, `symbol-monochrome.svg`, `icon-16.svg`, `icon-32.svg`, `favicon.svg`) + `brand/brand-guidelines.md`. |
| **Rust MCP Server (`apps/mcp-server`)** | Upgraded `rmcp` to `3.12`, registered all **31 authoritative, real-backed `verprax_*` tools**, **7 active workspace resources** (`verprax://workspace/*`), **7 workflow prompts**, stateless Streamable HTTP (`stateful_mode: false`, loopback default, 4 MiB body cap), optional loopback OTLP receiver (`--otlp-bind`), and full CLI (`serve`, `install`, `uninstall`, `doctor`, `backup`, `prune`, `version`). |
| **Evidence & Security Model** | Implemented 7-level `EvidenceClass` (`runtime_observed`, `artifact_correlated`, `harness_reported`, `declared`, `simulated`, `inferred`, `unknown`), `UntrustedEvidenceEnvelope<T>` prompt-injection isolation, replaced AI-boolean `verprax_run_approved_scenario` with read-only `verprax_prepare_scenario_execution` + unconditional production read-only lock, default-deny secret redaction, secret-file exclusion, and canonical path confinement. |
| **Workspace & Local SQLite** | Replaced colliding `slug UNIQUE` with canonical `root_path TEXT NOT NULL UNIQUE` and SHA-256 `WorkspaceId`; upgraded `crates/database` to formal `sqlx::migrate!("../../migrations")` (`0001` + `0002`), retention pruning, `PRAGMA integrity_check`, and WAL-safe `VACUUM INTO` backups. |
| **Telemetry & Intelligence** | Added loopback-only OTLP/HTTP JSON receiver (`POST /v1/traces`, 2 MiB body cap, 500-span cap, redaction + SHA-256 dedup) in `crates/telemetry`; implemented real token-ranked retrieval, hydrated change impact analysis, and failure correlation in `crates/intelligence`. |
| **Safe Host Installer (`crates/installation`)** | Built non-destructive installer/uninstaller for Claude Code, Codex, Cursor, Windsurf, Gemini CLI, VS Code, and Generic MCP with `--dry-run`, timestamped backups, marked Markdown blocks (`<!-- VERPRAX:BEGIN/END -->`), post-write validation with rollback, and `.verprax/install-manifest.json`. |
| **Fixture, Governance & CI/CD** | Created controlled Rust test fixture (`tests/fixtures/order-service`), rewrote `README.md`, added `LICENSE`, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md`, threat model, privacy & architecture docs, and GitHub Actions workflows (`ci.yml`, `security.yml`, `release.yml`, `dependabot.yml`). |
| **Container Protocol Verification Mirror** | Synchronized `server/mcp.ts`, `server/db.ts`, `server/server.test.ts`, `src/engine/brandInfo.ts`, and `src/App.tsx` to exact **31-tool parity**, `verprax_prepare_scenario_execution`, and `harness_reported` vs `artifact_correlated` provenance. |

## 3. Verification Status & Honest Container Toolchain Disclosure

- **Verified in this container (executed directly):**
  - TypeScript build (`npm run build` / Vite) and strict type-check (`tsc --noEmit`).
  - Automated unit & integration suites (`npx --yes tsx --test src/engine/verpraxEngine.test.ts server/server.test.ts`) covering all 31 MCP tools over both Streamable HTTP and STDIO, zero-touch workspace discovery, `verprax_prepare_scenario_execution` production lock, `harness_reported` vs `artifact_correlated` provenance, OTLP ingestion redaction/dedup, SSRF/path-traversal blocks, and claimed-auth enforcement.
  - Headless Chromium live protocol conformance verification against `http://localhost:3000`.
- **Not executed in this container (toolchain absence):**
  - `rustc` and `cargo` are **not installed** in this container image (only `node v22`, `npm`, and `git` are present). Therefore, `cargo check --workspace`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, and `cargo fmt --check` have **not** been executed locally here.
  - Run them on a Rust 1.88+ host or trigger `.github/workflows/ci.yml` on push/PR to compile and execute the full Rust workspace and `tests/fixtures/order-service` suite.
  - Live end-to-end validation inside third-party desktop/CLI harnesses (Claude Code, Codex, Cursor, Windsurf, Gemini CLI, VS Code) requires those external host applications and has not been executed inside this container.
