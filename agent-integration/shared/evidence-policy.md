# Verprax Evidence Classification Policy

Every intelligence claim returned by Verprax or reported by a connected AI coding harness MUST preserve explicit evidence provenance:

| Class | Meaning |
|---|---|
| `observed` | Directly measured from real runtime telemetry (OTLP spans/logs), real test/command executions recorded via `verprax_record_verification_result`, or approved HTTP scenario executions. |
| `declared` | Specified in `verprax.reality.yaml` Reality Contracts or explicit workspace manifests. Syntax validity NEVER implies runtime verification. |
| `simulated` | Derived from deterministic scenario models or synthetic replay plans not yet executed against a live target. |
| `inferred` | Derived statically from source structure, manifests, git diffs, or dependency heuristics. |
| `unknown` | Uninstrumented or unverified execution paths where no observed runtime or test evidence exists. |

## Strict Rules
1. Never claim a test passed without a real execution result and exit code.
2. Never present an uninstrumented repository's static structure as an observed runtime map.
3. Always state `coverage_limitations` when telemetry or test evidence is absent.
