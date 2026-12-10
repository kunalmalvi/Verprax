## Summary
- Briefly describe the behaviour or fix implemented.

## Checklist
- [ ] All production changes are implemented in Rust (`crates/*` / `apps/mcp-server`).
- [ ] `cargo fmt --all -- --check` passes.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes.
- [ ] `cargo test --workspace` passes.
- [ ] Any new/changed MCP tools are reflected in `agent-integration/shared/server-instructions.md` and `README.md`.
- [ ] Evidence provenance and security/privacy invariants (redaction, confinement, production protection) remain intact.
