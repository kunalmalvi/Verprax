<!-- BEGIN VERPRAX MCP INSTRUCTIONS -->
## Verprax Runtime Behaviour Intelligence (Gemini CLI)

Verprax is attached via MCP and identifies the active repository automatically.
- Start non-trivial tasks with `verprax_get_workspace_context` and `verprax_get_relevant_context`.
- Investigate failures via `verprax_investigate_failure` and `verprax_find_related_failures`.
- After code edits, request `verprax_analyze_change` and `verprax_get_verification_plan`, execute real tests with Gemini CLI's shell tool, submit observed results to `verprax_record_verification_result`, and check `verprax_get_completion_evidence` before closing.
- Skip Verprax on trivial text/typo changes.
<!-- END VERPRAX MCP INSTRUCTIONS -->
