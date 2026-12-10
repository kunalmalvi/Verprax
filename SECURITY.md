# Security Policy

## Supported Versions

Verprax is currently in pre-1.0 (`0.2.x`) development. Security fixes are applied directly to the `main` branch and included in the next release.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report suspected vulnerabilities privately via GitHub Security Advisories at:
`https://github.com/kunalmalvi/Verprax/security/advisories/new`

Include:
- Affected component or MCP tool name
- Reproduction steps or proof-of-concept payload
- Impact assessment (e.g., workspace escape, secret leakage, SSRF, prompt-injection bypass)

We aim to acknowledge reports within 48 hours and provide a remediation timeline within 5 business days.

## Security Guarantees Enforced by Design

- Local-first operation with zero external telemetry upload.
- Canonical workspace path confinement and default exclusion of `.env`, private keys, `.ssh`, `.aws`, and `.gnupg`.
- Default-deny redaction of secrets and PII before SQLite persistence.
- Loopback-only default bindings for optional Streamable HTTP and OTLP receivers.
- Production environments are read-only by default; AI-supplied booleans are never treated as authorization.
