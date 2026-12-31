# Changelog

## [0.5.2] — 2026-12-31

### Fixed
- The GitHub Action failed to build in a repository whose `rust-toolchain.toml` pins an older
  Rust, because that pin also chose the compiler for Verprax.

### Changed
- The README's claims about agent enforcement, dependencies, CI, stale builds and speed now say
  exactly what the code does, and show a complete pull request workflow.

## [0.5.1] — 2026-12-31

A real AI model was set to cheating Verprax. It got through in Python, JavaScript and Go, and
this release closes what it found.

### Fixed
- A test that read, hashed or parsed the source "caught" every planted bug. Verprax now adds
  harmless comments, which style checkers accept, and reports tests that fail because of them.
  Tests that parse a changed file, or read compiled code or bytecode, are reported too.
- Code moved into a file that the change told git to ignore was not checked.
- A function moved into `name_test.go` or `name.test.js` counted as a test.
- Returned text had no planted bug, so a test that only compared results with each other passed.
- A default value that is thrown away was reported as an untested bug.
- Changes to formatting or comments alone no longer ask for tests.
- A rewritten block is no longer answered with "or delete the block".
- A stop hook started in the folder above the repository, as Kiro Web starts it, found nothing to
  check and let unfinished work through. A single repository in that folder is now checked.
- Kiro runs a stop hook once per request and never rechecked the fix. The agent is now asked to
  run `verprax` itself. Delete `.kiro/hooks/verprax.json` and run `verprax init kiro` to update.

### Added
- `--refactor`, for changes that must not alter behaviour.
- CI replays every trick the model used, alongside good work in style-checked projects.

## [0.5.0] — 2026-12-31

Verprax now works with almost any coding agent, and a large round of adversarial review closed
the ways it could be fooled or could harm a project.

### Added
- `verprax init` sets up 18 agent tools with a hook or plugin: Claude Code, Codex, Gemini CLI,
  Copilot, Cursor, Kiro, Antigravity, Qwen, Grok, Goose, OpenHands, Droid, Devin, Junie,
  OpenCode, Kilo, Pi and Amp. It finds what you use, and adds to existing settings without
  overwriting them.
- `verprax init git`, `ci`, `agents` and `aider` for every other tool.
- CI drives the real CLIs of thirteen of those tools against a scripted model.
- `--mark` records where a session started, so committed and pushed work is still checked.
- `--head <rev>` judges a commit instead of the working tree; `--for <tool>` answers each tool
  in its own words.
- A change that removes or alters the Verprax hook is reported.

### Changed
- `--hook` answers with a JSON decision on stdout instead of exit code 2, sends the agent back up
  to three times, and stays quiet where there is no repository or test command.
- The default comparison is everything since your branch left main, committed or not.

### Fixed
- A symlinked folder in a project could lead Verprax to delete real files.
- A file committed to a repository could run as a git hook during Verprax's own git calls.
- `--setup` could change the real project's dependencies, and workspace packages or editable
  installs could be loaded from the real project instead of the scratch copy.
- Interrupted runs could leave test processes and scratch copies behind.
- Several false `PROVEN` and false `SUSPECT` verdicts: code split inside strings and regular
  expressions, mistaken test files, weakened test settings, annotation-only changes, removed
  tripwires, submodules, sparse clones and very large files.
- Command links in `node_modules/.bin` and `vendor/` could let tests run, and overwrite, the
  real project's files.
- Removing a decorator, a pointer write or a ternary branch could be skipped as harmless.
- Deleting the tests got past the stop and push hooks.

## [0.4.0] — 2026-12-30

Verprax is now one tool with one job: showing what the tests would not notice about a change,
and saying what to do about it.

### Added
- Six experiments: baseline, control, old code with new tests, new code with old tests,
  block-by-block removal and planted bugs.
- A task list for every finding, in the terminal, JSON, Markdown, stop hook and proof map.
- `UNCHECKED` status for code that runs but whose behaviour nothing verifies.
- Test command detection, automatic parallel runs, copies of needed ignored files, relevant
  tests first and a time budget.
- Diff rules for skipped, deleted, focused and hollow tests, loosened assertions, test-run
  detection, faked answers, swallowed errors and weakened CI.
- Interactive proof map, `--hook` for agent stop hooks and a GitHub Action.
- Release builds for Linux (x86_64, arm64), macOS (Apple silicon, Intel) and Windows, with
  checksums and a one-command installer.

### Removed
- The MCP server and its 31 tools, OTLP ingestion, the HTTP recorder, Reality Contracts,
  workspace analysis and harness installers. They remain in git history at `0.3.0`.

## [0.3.0] — 2026-12-30

### Removed
- Removed all 24 TypeScript / Node.js / React / Vite / Express files (`src/`, `server/`, `server.ts`, `package.json`, `vite.config.ts`, `tsconfig.json`, `index.html`, `metadata.json`).
- Removed all external crates.io dependencies (dropped 625 transitive packages including unmaintained `chrono` / `RUSTSEC-2026-0543` and `unsafe-libyaml` / `RUSTSEC-2024-0449`, plus `sqlx`/C `libsqlite3-sys`, `axum`, `tokio`, `rmcp`, `clap`, `regex`, `url`, `dirs`).
- Removed obsolete SQLite migration files (`migrations/`).

### Added
- **`crates/core`**: Zero-dependency pure-Rust foundation with RFC 8259 JSON, safe YAML subset parser (rejects tabs, duplicate keys, anchors/aliases), TOML validator & Windows-safe string escaper, FIPS 180-4 SHA-256, HMAC-SHA256, IEEE CRC32, constant-time compare, UUID v4, RFC 3339 civil timestamps, hardened bounded HTTP/1.1 loopback server, strict JSON Schema validator, atomic file writes, advisory file locks, and stderr-only structured logger.
- **`crates/store`**: Crash-safe CRC32-checksummed append-only WAL + atomic snapshot compaction store with torn-tail crash recovery, cross-process locking, CRC32-verified backup & restore, and retention pruning.
- **Artifact contradiction detection**: Parses JUnit XML, TAP, Cargo test output, and JSON/NDJSON/Go test reports on disk with SHA-256 hashing; automatically rejects forged `"passed"` claims when artifacts report failures.
- **Deep intelligence upgrades**: BM25-ranked retrieval (`k1=1.5, b=0.75`) with camelCase/snake_case splitting & suffix stemming, hierarchical trace span trees (self-time, critical path, root-cause leaf error span), dynamic route normalization, p50/p95/p99 latencies, chronological whole-trace z-score regression detection, live Reality Contract runtime evaluation & synthesis, AST-lite symbol extraction, `git diff` hunk→symbol mapping, transitive BFS blast radius (depth 3), and `git log` co-change hotspot mining.
- **OTLP logs & CLI tools**: Added `POST /v1/logs`, `verprax ingest`, `verprax analyze`, and `verprax restore`.
- **Real E2E tests & hardened CI/Security workflows**: Added subprocess STDIO MCP + loopback HTTP/OTLP integration tests, zero-dependency & zero-`unsafe` CI gates.

### Fixed
- Fixed Windows path-separator CI failure (`src\\order_service.rs` vs `src/order_service.rs`) with cross-platform forward-slash normalization.
- Fixed backup filename collisions during rapid harness installs and Windows backslash escaping in Codex TOML configs.
- Fixed PEM private-key redaction trailing delimiter bug and added recursive redaction across nested JSON objects/arrays.
- Fixed `verprax_compare_execution_results` slicing distributed traces in half by switching to chronological whole-trace windows.
- Persisted `redacted_fields` on telemetry events instead of hardcoding empty arrays.
- Fixed Security GitHub Action attempting to create issues without permissions.
