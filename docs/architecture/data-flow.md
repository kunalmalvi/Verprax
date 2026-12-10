# Verprax Data Flow

1. **Workspace Discovery (`crates/workspace`):** Resolves canonical root path, computes deterministic SHA-256 `workspace_id`, profiles manifests/git/contracts while excluding secret files.
2. **Optional Telemetry Ingestion (`crates/telemetry`):** Receives OTLP/HTTP JSON on `127.0.0.1:4318/v1/traces`, enforces 2 MiB / 500-span limits, redacts secrets/PII via `crates/security`, deduplicates via SHA-256 fingerprint, and writes `runtime_observed` events to SQLite.
3. **Intelligence & Analysis (`crates/intelligence`):** Correlates spans into workflows and behaviour graphs, ranks matches by query/limit, evaluates changed files against persisted workflows/contracts/failures, and prepares safe non-production verification scenarios.
4. **Harness Execution & Recording:** The AI harness executes real commands/tests through its native tools and records outcomes via `verprax_record_verification_result` (`harness_reported` by default; `artifact_correlated` when verified artifact digests are attached).
5. **Untrusted Output Framing:** All repository files, logs, errors, and traces returned to harnesses are wrapped in `UntrustedEvidenceEnvelope` to guard against prompt injection.
