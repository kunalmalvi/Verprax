# Verprax MCP Lifecycle

- **Protocol Implementation:** Pure-Rust zero-dependency JSON-RPC 2.0 engine (`apps/mcp-server/src/mcp.rs`), negotiating `2026-07-28`, `2025-06-18`, `2025-03-26`, and `2024-11-05`.
- **Primary Transport (STDIO):** `verprax serve --transport stdio` (default). Line-delimited JSON-RPC over stdin/stdout (batch arrays supported, notifications handled silently). All diagnostics write exclusively to `stderr`.
- **Secondary Transport (Stateless Streamable HTTP):** `verprax serve --transport http --bind 127.0.0.1:8090`. Serves `POST /mcp`, `GET /healthz`, and `GET /.well-known/mcp.json` on a bounded `std::net` HTTP/1.1 server with 4 MiB body cap, loopback-only default, non-loopback `Origin` rejection (`403`), and mandatory Bearer authentication for `--allow-non-loopback`.
- **Runtime Argument Validation:** Every `tools/call` invocation is validated against `additionalProperties: false` schemas (types, required keys, enums, integer bounds) before executing.
