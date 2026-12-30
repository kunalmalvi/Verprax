# Security Policy

## Reporting a vulnerability

Report privately through GitHub Security Advisories:
`https://github.com/kunalmalvi/Verprax/security/advisories/new`.
Include reproduction steps, the affected commit and the impact. We aim to reply within 72 hours.

## Supported versions

| Version | Supported |
| --- | --- |
| `0.4.x` | Yes |
| `< 0.4.0` | No |

## What Verprax does and does not protect

- It runs **your test command, many times, with your permissions**. The scratch copy keeps
  your working tree safe; it is not a security sandbox. Do not run it on code you would not
  run the tests of, and do not point tests at production systems.
- Ignored dependency folders (`node_modules`, `.venv`, `venv`, and any `--link`) are shared
  with the scratch copy, so tests that write into them write into the real ones.
- It makes no network requests of its own and has no third-party dependencies.
- Its git calls disable repository hooks and ignore inherited `GIT_DIR`-style variables.
