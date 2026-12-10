---
name: verprax-runtime-intelligence
description: Autonomous workflow for querying Verprax MCP runtime behaviour intelligence, investigating failures, generating verification plans, and recording real test evidence during software engineering tasks.
---

# Verprax Runtime Intelligence Skill

1. Resolve active workspace context automatically via `verprax_get_workspace_context` (never prompt the user for project or environment IDs).
2. Before modifying existing flows, query `verprax_get_relevant_context` and `verprax_list_behaviour_contracts`.
3. When investigating bugs, call `verprax_investigate_failure` and `verprax_find_related_failures`.
4. After edits, call `verprax_analyze_change` and `verprax_get_verification_plan`.
5. Execute tests using the host's native terminal/test tool and persist real exit codes and redacted output via `verprax_record_verification_result`.
6. Call `verprax_get_completion_evidence` before claiming completion and clearly separate `observed`, `declared`, `inferred`, and `unknown` evidence.
