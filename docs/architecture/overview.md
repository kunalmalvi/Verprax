# Verprax Architecture Overview

**Verprax v0.3.0** is a 100% pure-Rust, zero-external-dependency, `#![forbid(unsafe_code)]` headless MCP server compiled into a single self-contained binary (`verprax`).

```text
AI Coding Harness (Claude Code / Codex / Cursor / Windsurf / Gemini CLI / VS Code)
        │  STDIO (primary, clean JSON-RPC stdout / stderr logs)
        │  or Loopback Stateless Streamable HTTP (/mcp)
        ▼
apps/mcp-server (pure-Rust MCP JSON-RPC 2.0: 31 tools, 7 resources, 7 prompts)
  ├── crates/intelligence (BM25 retrieval, trace trees, critical path, live contracts, z-score regressions)
  ├── crates/workspace    (canonical root, AST-lite symbols, git diff/co-changes, blast radius, JUnit/TAP/JSON verifier)
  ├── crates/telemetry    (OTLP/HTTP JSON traces + logs, route normalization, dedup, loopback HTTP/1.1 receiver)
  ├── crates/store        (crash-safe CRC32 WAL + atomic snapshot compaction + file lock + backups)
  ├── crates/security     (linear-time recursive redaction, hardened SSRF guard, path confinement, injection scanner)
  ├── crates/installation (non-destructive JSON/TOML/Markdown config merger with unique backups + rollback)
  ├── crates/domain       (7-level provenance, UntrustedEvidenceEnvelope, typed domain models)
  └── crates/core         (JSON, YAML, TOML, SHA-256, HMAC-SHA256, CRC32, UUID v4, RFC 3339, HTTP/1.1, Schema, Log)
```

## Key Design Principles
- **Zero external dependencies:** No crates.io packages, no C libraries, no Node.js/TypeScript, no Python, no PostgreSQL/SQLite/Redis/Docker, no cloud services.
- **No mocks or fakes:** Contracts start `runtime_verified: false` and are promoted only when real observed telemetry or corroborated artifacts satisfy every requirement.
- **Strict workspace isolation:** Every record is scoped by deterministic `ws-<sha256(canonical_root)[..16]>`.
