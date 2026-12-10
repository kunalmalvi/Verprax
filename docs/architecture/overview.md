# Verprax Architecture Overview

## Core Principle
A coding agent should understand what software **actually does during execution**, not merely what its source code appears to describe.

## Workspace Layers
1. **Brand Configuration (`crates/brand`, `brand/brand.toml`)**: Single source of truth for naming, CLI command, MCP tool namespace (`verprax_*`), default contract file (`verprax.reality.yaml`), and environment variable prefix (`VERPRAX_`).
2. **Domain Core (`crates/domain`)**: Pure, framework-independent Rust newtypes (`ProjectId`, `EnvironmentId`, `WorkflowId`, `ContractId`, `ScenarioId`), canonical telemetry event envelopes, strict provenance (`Observed | Declared | Simulated | Inferred | Unknown`), graph entities, and regression findings.
3. **Security & Privacy (`crates/security`)**: Default-deny secret/PII redaction (`Authorization`, `Cookie`, passwords, JWTs, API keys, emails), production replay protection, SSRF host/CIDR allowlist validation, and workspace path confinement.
4. **Telemetry Ingestion (`crates/telemetry`)**: High-throughput OTLP batch normalization, SHA-256 deduplication, and trace correlation.
5. **Intelligence Engines (`crates/intelligence`)**: Deterministic workflow discovery, system behaviour graph construction, Reality Contract YAML parser & semantic validator (which never falsely marks unexecuted YAML as runtime-verified), 17-category deterministic scenario generator, behaviour drift comparison, and change-impact assessment.
6. **Persistence (`crates/database`, `migrations/0001_initial_schema.sql`)**: Parameterized SQLx PostgreSQL repositories with project isolation indexes and transactional `FOR UPDATE SKIP LOCKED` durable job claiming.
7. **Binaries (`apps/*`)**:
   - `apps/api`: Axum 0.8 REST & OTLP API server.
   - `apps/mcp-server`: Official `rmcp` 3.13 MCP server (STDIO + Streamable HTTP).
   - `apps/cli`: Native `clap` CLI (`verprax`).
   - `apps/worker`: Durable Tokio PostgreSQL worker.
   - `apps/web`: Leptos 0.8 SSR + WASM web interface.
   - `apps/sample-system`: Instrumented Rust sample service with toggleable regression (`BUG_SKIP_EXPIRY_CHECK=1`).
