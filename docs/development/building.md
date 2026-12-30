# Building, Testing & Releasing Verprax

## Prerequisites
- Stable Rust toolchain (Edition 2024, MSRV `1.94+`) with `rustfmt` and `clippy`.
- **Zero external dependencies:** no crates.io downloads, no C libraries, no Node.js, no Python, no database server, and no Docker required.

## Build & Quality Commands
```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

## Release Artifacts
Tagged releases (`v*`) trigger `.github/workflows/release.yml`, producing cross-platform self-contained `verprax` binaries with SHA-256 checksums for:
- `x86_64-unknown-linux-gnu`
- `x86_64-apple-darwin`
- `aarch64-apple-darwin`
- `x86_64-pc-windows-msvc`
