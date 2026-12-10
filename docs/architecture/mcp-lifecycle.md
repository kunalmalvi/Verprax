# Verprax MCP Protocol Lifecycle

- **SDK:** Official Rust MCP SDK (`rmcp 3.12`), supporting MCP `2026-07-28` and negotiated compatibility with prior MCP specs (`2025-06-18`, `2025-03-26`, `2024-11-05`).
- **Primary Transport (STDIO):** Host spawns `verprax serve --transport stdio`. Protocol JSON-RPC messages write exclusively to `stdout`; all structured tracing writes to `stderr`.
- **Secondary Transport (Stateless Streamable HTTP):** `verprax serve --transport http --bind 127.0.0.1:8090` configures RMCP `StreamableHttpServerConfig { stateful_mode: false, .. }` bound strictly to loopback by default with a 4 MiB body limit.
- **Capabilities Advertised:** 31 tools (`verprax_*`), 7 active workspace resources (`verprax://workspace/*`), 7 workflow prompts, and canonical server-wide instructions (`agent-integration/shared/server-instructions.md`).
