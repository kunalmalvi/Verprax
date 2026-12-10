# Verprax Coding Agent Skill (Cross-Agent Protocol)

Use this workflow with any MCP-compatible coding agent (Claude Code, OpenAI Codex, Cursor, Windsurf, VS Code, Gemini CLI).

1. Call `verprax_project_overview` to identify active environments and telemetry coverage.
2. Call `verprax_get_system_map` and `verprax_get_workflow` for services you plan to modify.
3. Call `verprax_list_contracts` and `verprax_get_failure_history` to inspect known invariants and past incidents.
4. Before editing code, call `verprax_assess_change` with your target branch/services.
5. After editing code, request `verprax_get_verification_plan` and execute approved non-production scenarios via `verprax_run_scenario`.
6. Call `verprax_compare_behaviour` and `verprax_get_regressions` to report verified evidence and explicitly disclose any unverified assumptions.
