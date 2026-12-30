# Verprax — Truthful AI Harness Compatibility Matrix

> **Honesty Policy:** Never mark a harness as live-tested unless verified inside that actual client. Entries below reflect real current verification status.

| Harness | MCP Connection | Tools (31) | Server Instructions | Host Rules / Skills | Automated / Live Test Status |
|---|---|---|---|---|---|
| **Claude Code** | STDIO (`.mcp.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `CLAUDE.md` + `agent-integration/claude-code/skills/` | Installer & pure-Rust STDIO E2E tests passing; live desktop/CLI run pending on host |
| **OpenAI Codex** | STDIO (`.codex/config.toml`) | Implemented (`verprax_*`) | First 512 chars self-contained | `AGENTS.md` | Installer (with Windows TOML escaping) & STDIO E2E tests passing; live Codex run pending on host |
| **Cursor** | STDIO (`.cursor/mcp.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `.cursor/rules/verprax.mdc` | Installer & STDIO E2E tests passing; live Cursor run pending on host |
| **Windsurf** | STDIO (`.windsurf/mcp_config.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `.windsurf/rules/verprax.md` | Installer & STDIO E2E tests passing; live Windsurf run pending on host |
| **Gemini CLI** | STDIO (`.gemini/settings.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `GEMINI.md` | Installer & STDIO E2E tests passing; live Gemini CLI run pending on host |
| **VS Code / Copilot** | STDIO (`.vscode/mcp.json`) | Implemented (`verprax_*`) | Delivered on `initialize` | `.github/copilot-instructions.md` | Installer & STDIO E2E tests passing; live VS Code run pending on host |
| **Generic MCP Client** | STDIO + Stateless Loopback Streamable HTTP (`/mcp`) | Implemented (`verprax_*`) | Negotiated (`2026-07-28` / `2025-06-18` / `2025-03-26` / `2024-11-05`) | `VERPRAX-MCP.md` | Automated real-binary STDIO & HTTP JSON-RPC E2E tests passing |
