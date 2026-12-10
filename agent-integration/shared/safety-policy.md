# Verprax Security & Autonomy Boundaries

## Autonomous Read-Only Operations (Permitted Automatically)
- Detecting active workspace root and repository metadata (excluding secret files).
- Reading behavioural memory, redacted runtime traces, contracts, and git diffs.
- Computing change impact assessments, verification plans, and candidate scenario proposals.
- Recording real test outcomes submitted by the AI harness (`verprax_record_verification_result`).

## Operations Requiring Explicit Human / Host Approval
- Modifying source code or host configuration files (`CLAUDE.md`, `AGENTS.md`, `.cursor/mcp.json`, etc.).
- Promoting a candidate Reality Contract into an authoritative workspace contract.
- Running active HTTP scenarios (`verprax_run_approved_scenario` requires `approved: true`, non-production environment, and allowlisted host).

## Unconditionally Blocked Operations
- Executing active scenarios or replays against production environments.
- Reading `.env`, `.env.*` (other than `.example`/`.sample`), private keys (`*.pem`, `*.key`, `id_rsa`), `.ssh`, `.aws`, or credential stores.
- Traversing paths outside authorized workspace roots or contacting cloud metadata IPs (`169.254.169.254`).
