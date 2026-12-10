<!-- BEGIN VERPRAX MCP INSTRUCTIONS (managed section — unrelated content preserved) -->
## Verprax MCP Server — Autonomous Runtime Behaviour Intelligence

Verprax is registered in `[mcp_servers.verprax]` and resolves this workspace automatically.

1. When starting substantial feature or bugfix work, call `verprax_get_workspace_context` and `verprax_get_relevant_context`.
2. When investigating failures, call `verprax_investigate_failure` before modifying code.
3. After editing code, call `verprax_analyze_change` and `verprax_get_verification_plan`, run tests with Codex's native shell tool, and submit real outcomes to `verprax_record_verification_result`.
4. Before reporting completion, call `verprax_get_completion_evidence` and report what was observed vs unverified.
5. Skip Verprax for trivial typo, comment, or formatting changes.
<!-- END VERPRAX MCP INSTRUCTIONS -->
