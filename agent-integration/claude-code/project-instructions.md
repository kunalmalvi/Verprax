<!-- BEGIN VERPRAX MCP INSTRUCTIONS (managed section — unrelated content preserved) -->
## Verprax Runtime Behaviour Intelligence (MCP)

Verprax is connected via MCP and automatically detects this repository. Do not ask the user for project IDs or trace IDs.

- **Non-trivial tasks:** Call `verprax_get_workspace_context` once at task start, and `verprax_get_relevant_context` before changing existing workflows.
- **Debugging:** Call `verprax_investigate_failure` and `verprax_find_related_failures` before guessing causes.
- **Post-change verification:** Call `verprax_analyze_change` and `verprax_get_verification_plan`, run real tests with Claude Code's native Bash tool, then record actual outcomes via `verprax_record_verification_result`.
- **Before finishing:** Call `verprax_get_completion_evidence` and report observed vs unverified behaviours honestly.
- **Skip for trivial edits:** Do not invoke Verprax for typo, comment, or formatting-only edits.
<!-- END VERPRAX MCP INSTRUCTIONS -->
