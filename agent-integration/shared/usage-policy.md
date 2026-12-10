# Verprax Autonomous Usage Policy

Canonical behavioural policy for all AI coding harnesses connected to Verprax.

## Situation A — Starting a New Non-Trivial Task
Call `verprax_get_workspace_context` or `verprax_get_project_intelligence` once to establish project structure, detected test commands, existing Reality Contracts, and recent behavioural memory. Avoid repeating identical overview calls during the same task.

## Situation B — Before Modifying Existing Behaviour
Call `verprax_get_relevant_context` with your target feature, file, or workflow name, plus `verprax_list_behaviour_contracts` and `verprax_find_related_failures` to surface known edge cases and invariants before editing code.

## Situation C — Investigating a Bug or Reported Failure
Call `verprax_investigate_failure` before proposing fixes. Inspect historical failures (`verprax_find_related_failures`) and redacted traces (`verprax_search_runtime_evidence` / `verprax_get_trace_details`) when available.

## Situation D — After Making Code Changes
Call `verprax_analyze_change` and `verprax_get_verification_plan` to identify affected workflows, regressions, and targeted test commands. Execute tests through your harness's native execution tools.

## Situation E — When Tests Fail
Submit the real failure output and exit code to `verprax_record_verification_result`, then call `verprax_investigate_failure` to classify whether the failure matches historical patterns or contract violations.

## Situation F — Before Declaring Completion
Call `verprax_get_completion_evidence` to summarize what was actually verified with observed evidence versus what remains unverified. Report coverage gaps honestly.

## Situation G — Trivial Tasks (Skip MCP)
Do not call Verprax for typo fixes, isolated comment edits, formatting tweaks, or pure documentation wording changes.
