# Verprax — Universal Runtime Behaviour Intelligence Platform

**Verprax** (`VER-praks`) gives AI coding agents and software engineering teams an evidence-backed, continuously evolving model of how software actually behaves during execution.

> **Provisional Brand Status:** Preliminary live web and registry screening across 36 candidates found zero exact-name conflicts for `Verprax` (`docs/brand-research.md`). Formal registrar RDAP checks and trademark counsel clearance (WIPO Global Brand Database, IP India, USPTO/EUIPO) are required prior to commercial release. All naming derives from `brand/brand.toml`.

## Architecture (100% First-Party Rust Workspace)

- `brand/brand.toml` & `crates/brand`: Single source of truth for brand identity, CLI command, crate prefix, MCP namespace (`verprax_*`), and contract filename (`verprax.reality.yaml`).
- `crates/domain`: Pure framework-independent newtypes, canonical events, strict evidence provenance (`Observed | Declared | Simulated | Inferred | Unknown`), graph entities, and regression types.
- `crates/security`: Default-deny secret/PII redaction, production replay protection, SSRF URL filter, and workspace path confinement.
- `crates/telemetry`: OTLP normalization, SHA-256 deduplication, and trace correlation.
- `crates/intelligence`: Workflow discovery, behaviour graph construction, Reality Contract YAML validator, 17-category deterministic scenario generator, drift comparison, and change-impact assessment.
- `crates/database` & `migrations/0001_initial_schema.sql`: Parameterized SQLx PostgreSQL persistence and transactional durable job queue.
- `apps/api`: Axum 0.8 REST & OTLP HTTP server.
- `apps/mcp-server`: Official `rmcp` 3.13 Rust MCP server (STDIO + Streamable HTTP).
- `apps/cli`: Native `clap` CLI (`verprax`).
- `apps/worker`: Tokio durable background worker.
- `apps/web`: Leptos 0.8 SSR + WASM web interface.
- `apps/sample-system`: Instrumented Rust commerce/auth validation service with controlled `BUG_SKIP_EXPIRY_CHECK=1` regression.

## Native Rust Build & Test Commands

```bash
# Build all Rust crates and binaries
cargo build --workspace

# Run unit and integration tests
cargo test --workspace

# Enforce formatting and lint checks
cargo fmt --check
cargo clippy --workspace --all-targets

# Start local PostgreSQL, OTel Collector, MinIO, API, and MCP stack
docker compose up -d

# Run the MCP server (STDIO or Streamable HTTP)
cargo run -p verprax-mcp-server -- stdio
cargo run -p verprax-mcp-server -- http
```
