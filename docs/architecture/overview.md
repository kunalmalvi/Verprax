# Verprax Architecture Overview

Verprax is structured as a single native Rust binary (`apps/mcp-server`, compiled to `verprax`) layered over pure, independently testable domain and intelligence crates:

```text
crates/domain  ──▶  crates/security, crates/intelligence
                          │
                          ├──▶ crates/workspace (canonical root + secret filter)
                          ├──▶ crates/telemetry (OTLP JSON parser + loopback receiver)
                          ├──▶ crates/database (SQLite + formal SQLx migrations)
                          ├──▶ crates/installation (safe non-destructive host installer)
                          └──▶ apps/mcp-server (thin RMCP 3.12 adapter: 31 tools, 7 resources, 7 prompts)
```

- **Zero external daemons:** Embedded SQLite replaces Postgres, Redis, and MinIO.
- **Zero standalone dashboard:** AI coding harnesses operate Verprax directly over STDIO (primary) or optional loopback stateless Streamable HTTP.
- **Clean dependency direction:** `crates/domain` has zero dependency on `rmcp`, `sqlx`, or `axum`.
