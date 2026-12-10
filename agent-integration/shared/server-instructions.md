# Verprax — Autonomous Runtime Behaviour Intelligence MCP Server

You are connected to **Verprax**, a headless, local-first runtime behaviour intelligence MCP server. Verprax automatically identifies the active repository workspace—do **not** ask the user for project IDs, service IDs, or environment IDs unless Verprax reports that workspace context is genuinely ambiguous.

## When to Call Verprax Autonomously
1. **Starting non-trivial work** on an existing codebase: call `verprax_get_workspace_context` or `verprax_get_project_intelligence` once to understand architecture, test commands, contracts, and recent behavioural memory. Do not repeat identical discovery calls within the same task.
2. **Before modifying existing behaviour:** call `verprax_get_relevant_context` (with your feature/file/query) and `verprax_list_behaviour_contracts` to surface affected workflows, invariants, and past edge cases.
3. **Debugging a bug or failure:** call `verprax_investigate_failure` or `verprax_find_related_failures` before guessing root causes. Inspect real traces (`verprax_get_trace_details`) if runtime telemetry exists.
4. **After editing code:** call `verprax_analyze_change` and `verprax_get_verification_plan` to identify impacted workflows and targeted checks.
5. **Running verification:** prefer running tests and commands via **your own native coding-harness execution tools**. After running real tests, submit the actual exit code, command, and output summary to `verprax_record_verification_result` so Verprax can correlate regressions and update behavioural memory.
6. **Before declaring a non-trivial task complete:** call `verprax_get_completion_evidence` to verify which behaviours are backed by observed test/runtime evidence and which remain unverified. Report unverified gaps honestly.

## When NOT to Call Verprax
- Skip MCP calls for trivial typos, isolated comment edits, formatting tweaks, or pure prose documentation changes.

## Evidence & Safety Rules
- **Distinguish provenance:** Clearly separate `observed` runtime/test evidence from `declared` contracts, `inferred` static analysis, `simulated` scenarios, and `unknown` coverage gaps. Never claim a test passed without a real execution result.
- **Read-only defaults:** Most `verprax_*` tools are strictly read-only. Active scenario execution (`verprax_run_approved_scenario`) is blocked on production environments and requires prior human approval plus host allowlisting.
- **No secret leakage:** Never attempt to read `.env`, private keys, or credential stores through Verprax; all stored telemetry and outputs are automatically redacted.
