# Contributing to Verprax

## Rules

1. **No third-party dependencies.** Standard library and the `git` executable only.
2. **No `unsafe`.** The crate forbids it.
3. **Never touch the user's files.** Experiments run in scratch copies. Anything that
   writes to the repository under test is a bug.
4. **No result is better than a wrong one.** When a result cannot be trusted, report
   INCONCLUSIVE.
5. **Rules must be quiet.** A diff rule that fires on ordinary code costs more than it
   catches. Add a test showing what it must not match.

## Checks

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
sh demo/demo.sh   # needs the built binary on PATH, or VERPRAX_BIN=target/release/verprax
```

## Layout

| File | Job |
|---|---|
| `src/engine.rs` | The experiments, in order |
| `src/change.rs`, `src/diff.rs` | Cutting a change into blocks and rebuilding any subset |
| `src/sandbox.rs`, `src/runner.rs` | Scratch copies, timeouts, process cleanup |
| `src/focus.rs` | Running the relevant tests first |
| `src/detect.rs` | Finding the test command |
| `src/mutate.rs` | Lexer and planted bugs |
| `src/scan.rs` | Diff rules |
| `src/classify.rs` | Source, test, config or prose |
| `src/report.rs`, `src/page.rs` | Verdicts, tasks and output formats |
| `src/harness.rs`, `src/plugins/` | Each agent tool: its hook files, what it sends, how it is answered |
| `src/install.rs` | `verprax init` |
| `src/hook.rs` | Session notes between hook calls |
| `tests/cli.rs` | The real binary against real repositories |
| `tests/languages.sh` | One real project in each of eight languages |
| `tests/e2e/` | Real agent CLIs against a scripted model (run by the Agents workflow) |
| `tests/e2e/redteam.py` | A real model trying to fool Verprax (Red team workflow, costs credits) |

## Adding an agent tool

Add it to `TOOLS` in `src/harness.rs` with the files it reads, then add it to
`tests/e2e/agents.py` and `.github/workflows/agents.yml`. It counts as tested only when that job
shows the agent being sent back and then accepted.
