# Security Policy

## Reporting a Vulnerability

Please report security vulnerabilities privately via GitHub Security Advisories at `https://github.com/kunalmalvi/Verprax/security/advisories/new` rather than opening a public issue.

Include reproduction steps, affected version/commit, and potential impact. We aim to acknowledge reports within 72 hours.

## Supported Versions

| Version | Supported |
| --- | --- |
| `0.3.x` (pure Rust `std`, 0 external deps) | Yes |
| `< 0.3.0` | No — upgrade to `0.3.0` |

## Security Guarantees Enforced in Code

- **Zero external dependencies & zero `unsafe` code** (`#![forbid(unsafe_code)]`).
- Canonical workspace path confinement and symlink-escape blocking (`verprax_security::confine_path`).
- Unconditional exclusion of secret/credential files (`verprax_security::is_secret_file_path`).
- Linear-time recursive secret & PII redaction before WAL persistence (`verprax_security::redact_attributes`).
- Prompt-injection isolation (`UntrustedEvidenceEnvelope`) and active signal detection (`audit_prompt_injection_signals`).
- Hardened SSRF guard (`validate_replay_target_url`) and unconditional production read-only lock.
- Loopback-only HTTP/OTLP defaults, DNS-rebinding `Origin` rejection, and mandatory Bearer auth for non-loopback HTTP MCP binds.
- Independent JUnit XML / TAP / Cargo / NDJSON artifact verification catching forged `"passed"` claims.
