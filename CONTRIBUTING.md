# Contributing to Verprax

Thank you for contributing to Verprax!

## Core Engineering Rules

1. **100% Pure Rust, Zero External Dependencies:** All code lives in the Rust workspace (`crates/*`, `apps/mcp-server`, `tests/fixtures/*`). Do **not** add crates.io dependencies, C libraries, Node.js/TypeScript files, or external runtime services (Postgres, Redis, Docker, SQLite).
2. **Zero `unsafe` Code:** The workspace enforces `#![forbid(unsafe_code)]`.
3. **No Mocks or Fake Claims:** Never hardcode `runtime_verified: true`, skip security checks, or fabricate test evidence.
4. **Cross-Platform Paths:** Always normalize workspace-relative display paths to forward slashes (`/`).

## Local Verification Gate

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```
