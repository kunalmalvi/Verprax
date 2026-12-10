# Verprax Privacy Architecture

- **Zero External Upload:** Verprax runs 100% locally. It never uploads source code, traces, verification logs, or workspace profiles to external servers.
- **Early Redaction:** All OTLP spans and harness verification outputs pass through `verprax_security::redact_attributes` before being written to SQLite.
- **Secret File Exclusion:** Workspace discovery never inspects `.env`, private keys, credential stores, or cloud config directories.
- **Data Retention & Deletion:** Raw telemetry events can be pruned cleanly with `verprax prune --retention-days <N>`, and the entire local SQLite store can be deleted at any time without affecting your repository.
