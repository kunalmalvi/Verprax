# Verprax Privacy Policy

- **Local-First & Zero Cloud:** Verprax never sends repository code, git history, telemetry, or verification results to external servers or LLM APIs.
- **Early Linear-Time Redaction:** Incoming OTLP traces/logs and harness verification outputs pass through `verprax_security::redact_attributes` and `redact_text` before hitting `wal.log`. Redacted field names are recorded explicitly.
- **Secret-File Exclusion:** Workspace discovery, symbol indexing, diff mapping, and artifact verification unconditionally refuse `.env*` (except `.example`/`.sample`/`.template`), `.npmrc`, `.netrc`, `.pypirc`, `.pgpass`, `.docker/config.json`, `.kube/config`, SSH/GPG/AWS/Azure/GCloud credentials, private keys, and `terraform.tfstate*`.
- **Retention & Deletion:** Run `verprax prune --retention-days <N>` to remove expired raw telemetry while preserving contracts and memory, or delete the local store directory (`~/.local/share/verprax/` or `$VERPRAX_DATA_DIR`) at any time.
