# AI Coding Harness Integration Guides

Run `verprax install --harness <target> --dry-run` first to preview exact config and instruction changes, then run without `--dry-run` to apply safely with automatic backups and validation.

| Harness | Command | Config File | Instruction File |
|---|---|---|---|
| **Claude Code** | `verprax install --harness claude-code` | `.mcp.json` | `CLAUDE.md` |
| **OpenAI Codex** | `verprax install --harness codex` | `.codex/config.toml` | `AGENTS.md` |
| **Cursor** | `verprax install --harness cursor` | `.cursor/mcp.json` | `.cursor/rules/verprax.mdc` |
| **Windsurf** | `verprax install --harness windsurf` | `.windsurf/mcp_config.json` | `.windsurf/rules/verprax.md` |
| **Gemini CLI** | `verprax install --harness gemini-cli` | `.gemini/settings.json` | `GEMINI.md` |
| **VS Code / Copilot** | `verprax install --harness vscode` | `.vscode/mcp.json` | `.github/copilot-instructions.md` |
| **Generic MCP** | `verprax install --harness generic` | `.verprax/mcp-client-config.json` | `VERPRAX-MCP.md` |

All instruction merges use `<!-- VERPRAX:BEGIN -->` / `<!-- VERPRAX:END -->` markers so unrelated user instructions are preserved and `verprax uninstall --harness <target>` removes only Verprax-owned blocks.
