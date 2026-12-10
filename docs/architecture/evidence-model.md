# Verprax Evidence Provenance Model

Every intelligence claim, memory record, contract, and verification run carries one of **7 strict provenance classifications**:

| Classification | Meaning | Independently Verified? |
|---|---|---|
| `runtime_observed` | Directly captured from runtime execution or OTLP spans. | Yes |
| `artifact_correlated` | Supported by captured test/execution artifacts with verified SHA-256 digests. | Yes |
| `harness_reported` | Submitted by an AI coding harness without independent execution attestation. | No (self-reported) |
| `declared` | Explicitly authored in a Reality Contract (`verprax.reality.yaml`) or scenario definition. | No (specification only) |
| `simulated` | Produced within a controlled synthetic simulation. | No |
| `inferred` | Derived statically from manifests, git diffs, or file heuristics. | No |
| `unknown` | Insufficient evidence; explicitly reported as a coverage gap. | No |

- Schema-valid Reality Contracts remain `runtime_verified: false` until actual runtime/corroborated verification exists.
- Self-reported harness test runs are stored as `harness_reported` and never silently upgraded to `runtime_observed`.
