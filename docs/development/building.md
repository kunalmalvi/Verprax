# Building, Testing & Releasing Verprax

## Prerequisites
- Stable Rust toolchain (Edition 2024, MSRV `1.88+`) with `rustfmt` and `clippy`.
- Zero external database or Docker dependencies.

## Build & Quality Commands
```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

## Release Artifacts
Tagged releases (`v*`) trigger `.github/workflows/release.yml`, producing cross-platform `verprax` binaries with SHA-256 checksums for:
- `x86_64-unknown-linux-gnu`
- `aarch64-unknown-linux-gnu`
- `x86_64-apple-darwin`
- `aarch64-apple-darwin`
- `x86_64-pc-windows-msvc`

> **Container Compatibility Note:** Production Verprax is 100% Rust. The Node.js/TypeScript harness in this workspace exists solely for protocol conformance testing in containers lacking `rustc`/`cargo`.
