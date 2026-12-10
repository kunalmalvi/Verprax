# Verprax — Truthful AI Harness Compatibility Matrix

> **Honesty Policy:** Never mark a harness as live-tested unless verified inside that actual client. Entries below reflect real current verification status.

| Harness | MCP Connection | Tools (31) | Server Instructions | Host Rules / Skills | Native Hooks | Automated / Live Test Status |
|---|---|---|---|---|---|---|
| **Claude Code** | STDIO (`.mcp.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `CLAUDE.md` + `agent-integration/claude-code/skills/` | Optional (host-configured) | Config installer & protocol tested; live desktop/CLI harness run pending on host |
| **OpenAI Codex** | STDIO (`.codex/config.toml`) | Implemented (`verprax_*`) | First 512 chars self-contained | `AGENTS.md` | N/A | Config installer & protocol tested; live Codex run pending on host |
| **Cursor** | STDIO (`.cursor/mcp.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `.cursor/rules/verprax.mdc` | N/A | Config installer & protocol tested; live Cursor run pending on host |
| **Windsurf** | STDIO (`.windsurf/mcp_config.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `.windsurf/rules/verprax.md` | N/A | Config installer & protocol tested; live Windsurf run pending on host |
| **Gemini CLI** | STDIO (`.gemini/settings.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `GEMINI.md` | N/A | Config installer & protocol tested; live Gemini CLI run pending on host |
| **VS Code / Copilot** | STDIO (`.vscode/mcp.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `.github/copilot-instructions.md` | N/A | Config installer & protocol tested; live VS Code run pending on host |
| **Generic MCP Client** | STDIO + Stateless Streamable HTTP (`/mcp`) | Implemented (`verprax_*`) | Negotiated support | `VERPRAX-MCP.md` | N/A | Automated STDIO & HTTP JSON-RPC conformance tests passing |
