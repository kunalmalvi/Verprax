# Verprax Security & Autonomy Boundaries

## Autonomous Read-Only Operations (Permitted Automatically)
- Detecting active workspace root and repository metadata (excluding secret files).
- Reading behavioural memory, redacted runtime traces, contracts, and git diffs.
- Computing change impact assessments, verification plans, and candidate scenario proposals.
- Recording real test outcomes submitted by the AI harness (`verprax_record_verification_result`).

## Operations Requiring Explicit Human / Host Approval
- Modifying source code or host configuration files (`CLAUDE.md`, `AGENTS.md`, `.cursor/mcp.json`, etc.).
- Promoting a candidate Reality Contract into an authoritative workspace contract.
- Executing prepared verification scenarios via the coding harness (`verprax_prepare_scenario_execution` prepares non-production steps and preconditions only; Verprax never trusts AI-supplied approval booleans or executes mutating commands autonomously).

## Unconditionally Blocked Operations
- Executing active scenarios or replays against production environments.
- Reading `.env`, `.env.*` (other than `.example`/`.sample`), private keys (`*.pem`, `*.key`, `id_rsa`), `.ssh`, `.aws`, or credential stores.
- Traversing paths outside authorized workspace roots or contacting cloud metadata IPs (`169.254.169.254`).
