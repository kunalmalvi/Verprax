<!-- BEGIN VERPRAX MCP INSTRUCTIONS -->
## Verprax MCP Intelligence (.github/copilot-instructions.md)

Verprax is registered in `.vscode/mcp.json` and automatically resolves the active workspace.
- Query `verprax_get_workspace_context` and `verprax_get_relevant_context` before non-trivial behaviour changes.
- Query `verprax_investigate_failure` when troubleshooting test or runtime errors.
- After editing, call `verprax_analyze_change` and `verprax_get_verification_plan`, run real tests through VS Code's integrated terminal/test runner, and log observed outcomes via `verprax_record_verification_result`.
- Call `verprax_get_completion_evidence` before declaring completion; distinguish observed vs unverified evidence.
<!-- END VERPRAX MCP INSTRUCTIONS -->
