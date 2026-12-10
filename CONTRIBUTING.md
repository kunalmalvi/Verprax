# Contributing to Verprax

Thank you for contributing to **Verprax** (`https://github.com/kunalmalvi/Verprax`).

## Engineering Principles

1. **Rust-first production runtime:** All first-party production features belong in the Rust Cargo workspace (`crates/*`, `apps/mcp-server`). Never introduce mandatory Node.js, PostgreSQL, Redis, or web dashboard dependencies.
2. **Evidence honesty:** Never mark unexecuted contracts as `runtime_verified`, never promote AI self-reported test runs to `runtime_observed`, and never fabricate impact mappings when telemetry is absent.
3. **Single authoritative tool surface:** Every tool referenced in `agent-integration/` or `README.md` MUST be registered, schema-validated, and tested in `apps/mcp-server`.
4. **Security by default:** Preserve workspace confinement, secret file exclusions, default-deny redaction, untrusted-data envelopes, and loopback defaults.

## Development Workflow

- **Rust Toolchain:** Stable Rust, Edition 2024, MSRV `1.88`.
- **Before opening a pull request:**
  ```bash
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```
- Add unit or integration tests for every new behaviour, migration, or security invariant.
- Update `CHANGELOG.md` and affected docs under `docs/` in the same pull request.
