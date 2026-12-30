<p align="center">
  <img src="docs/assets/hero.svg" alt="Verprax: break it to believe it. It removes each block of a change, runs your tests, and marks the block proven if they fail or unproven if they still pass." width="100%">
</p>

<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/security.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/security.yml/badge.svg?branch=main" alt="Security"></a>
  <img src="https://img.shields.io/badge/dependencies-0-2ecc71" alt="No dependencies">
  <img src="https://img.shields.io/badge/Rust-1.88%2B-f59e0b" alt="Rust 1.88 or newer">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-64748b" alt="Apache 2.0"></a>
</p>

<h3 align="center">Green tests are a claim. Verprax cross-examines it.</h3>

<p align="center">
  <a href="#watch-it-catch-an-agent"><b>See it work</b></a> ·
  <a href="#quick-start"><b>Quick start</b></a> ·
  <a href="#make-your-agent-prove-it"><b>For AI agents</b></a> ·
  <a href="#in-pull-requests"><b>For CI</b></a> ·
  <a href="#why-you-can-trust-the-answer"><b>Why trust it</b></a> ·
  <a href="#limits"><b>Limits</b></a>
</p>

---

Your agent wrote the code. It also wrote the tests. Then it told you everything passes.

**Would those tests notice if the code were wrong? Or missing?**

Verprax finds out by trying it. It takes your change apart in a scratch copy, breaks it
on purpose, runs your own test command after each break, and shows you which parts
survived their trial and which were never tested at all. No model, no account, no network.
One small binary that works with any test command.

```bash
verprax -- pytest -q        # or: npm test, cargo test, go test ./..., ./run-tests.sh
```

## Watch it catch an agent

The task: *"add a discount code and free shipping over 50."* The agent finishes and reports
that **all tests pass**. That is true. Here is what Verprax says about the same change:

```text
$ sh demo/demo.sh

  verprax  2 changed file(s) vs HEAD  ·  python3 -m unittest -q

  EXPERIMENTS
   ✔ baseline             your tests pass on the change (0.1s)
   ✔ control              breaking each changed file makes the tests fail, so they can see your code
   ! old code, new tests  PASS: your new or edited tests do not need your change
   ✘ new code, old tests  FAIL: behaviour changed and the tests were edited to match; confirm that is intended

  PROOF MAP
   ✔ PROVEN      shop/cart.py L5-10  tests fail without it
   ✔ PROVEN      shop/cart.py L11-16  tests fail without it
   ✘ UNPROVEN    shop/cart.py L17-19  tests still pass without it
        + def total(items, code=None):
        +     amount = discount(subtotal(items), code)
        +     return round(amount + shipping(amount), 2)

  WEAK SPOTS  (4 of 6 planted bugs went unnoticed)
   ! shop/cart.py:7  change `*` to `/` and every test still passes
   ! shop/cart.py:12  change `>` to `>=` and every test still passes
   ! shop/cart.py:12  change `50` to `51` and every test still passes
   ! shop/cart.py:14  change `5` to `6` and every test still passes

  SIGNALS
   HIGH   tests/test_cart.py:10  test skipped: @unittest.skip
   MEDIUM tests/test_cart.py:8  a precise assertion was replaced by a vague one

  VERDICT: SUSPECT  ·  proof 45%  ·  18 test run(s) in 2.1s
  The change weakens the checks. Read the signals before trusting green.
```

<sub>Real output, with the failing test's traceback left out. Run <a href="demo/demo.sh"><code>demo/demo.sh</code></a> to reproduce it.</sub>

Behind that green run:

- **The new `total()` can be thrown away** and every test still passes. That is the feature.
- **The agent skipped a test.** It was failing for a good reason: an empty cart now costs 5.
- **It swapped `assertEqual(..., 25)` for `assertTrue(...)`**, which accepts any non-zero total.
- **Nobody checks the discount.** Turn `* 0.9` into `/ 0.9` and the suite stays green.

## What it asks your tests

| The question | What Verprax does | A bad answer means |
|---|---|---|
| Can the tests even see this code? | **Control:** destroys each changed file | No test reaches it, or your command is testing another copy |
| Do the new tests need the change? | Old code, new tests | The tests are theatre |
| Did the goalposts move? | New code, old tests | Behaviour changed and the tests were rewritten to hide or match it |
| Is every block needed? | Removes one function or paragraph at a time | Dead weight, or an untested feature |
| Are the needed lines checked? | Plants small bugs: `>` to `>=`, `and` to `or`, `50` to `51` | The code runs, but nothing verifies what it does |
| Was green bought cheaply? | Reads the diff | Skipped, deleted or hollow tests, `\|\| true`, code that detects it is being tested |
| What is the smallest change that still passes? | `--slim` writes a patch | Lines you can drop before review |

## The proof map

`--html proof.html` gives you the whole change, block by block, with each surviving bug
shown on its line.

<p align="center">
  <img src="docs/assets/proof-map.png" alt="The HTML proof map for the demo: verdict SUSPECT, 45% proof, four experiments, two signals, two proven blocks with surviving bugs highlighted, and one unproven block" width="760">
</p>

## Quick start

You need `git` and Rust 1.88 or newer.

```bash
cargo install --git https://github.com/kunalmalvi/Verprax --locked
```

Then, in any repository with a change you want to check:

```bash
verprax -- pytest -q                 # your uncommitted work
verprax --base main -- npm test      # everything on this branch
verprax --scan-only                  # diff rules only, instant, runs nothing
verprax --slim slim.patch -- pytest  # also: what can be deleted?
```

| Stack | Command |
|---|---|
| Python | `verprax -- pytest -q` |
| JavaScript, TypeScript | `verprax -- npx vitest run` |
| Rust | `verprax -- cargo test` |
| Go | `verprax -- go test ./...` |
| Anything else | `verprax -- <command that exits non-zero on failure>` |

`--build` should compile your source, not your tests. It separates *"needed to compile"*
from *"a test depends on it"*. Verprax works this out itself for `cargo test` and `go test`.

## Make your agent prove it

**Ask it to.** Put this in `AGENTS.md`, `CLAUDE.md` or your tool's rules file:

```text
Before you say a code change is done, run `verprax -- <test command>` and report the verdict.
Never edit, skip or delete a test to change the verdict.
```

**Or don't let it stop until it has.** With a Claude Code
[stop hook](https://code.claude.com/docs/en/hooks), in `.claude/settings.json`:

```json
{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          { "type": "command", "command": "verprax --hook -- pytest -q", "timeout": 600 }
        ]
      }
    ]
  }
}
```

The agent gets the findings and has to deal with them before it finishes. The hook sends it
back once, so it cannot loop. Add `--min-score 80` if you want to let a mostly proven
change through.

## In pull requests

```yaml
steps:
  - uses: actions/checkout@v4
    with:
      fetch-depth: 0          # Verprax needs the base branch
  # ...install your dependencies as usual...
  - uses: kunalmalvi/Verprax@main
    with:
      test-command: pytest -q
```

The verdict and proof map appear in the job summary, and the job fails when the change is
not proven. See [`action.yml`](action.yml) for the inputs.

## Verdicts

| Verdict | Meaning | Exit |
|---|---|---|
| `PROVEN` | Every probed block is needed and no planted bug survived | 0 |
| `NOTHING TO PROVE` | No source code changed | 0 |
| `PARTIAL` | Some blocks are unproven or weak, or there is a warning signal | 1 |
| `UNPROVEN` | The tests pass with or without the change | 1 |
| `REVIEW` | Behaviour changed and the tests were edited to match. Fine if you meant it: `--allow-behaviour-change` | 2 |
| `SUSPECT` | The change weakens the checks | 2 |
| `BROKEN` | The tests fail | 3 |
| `INCONCLUSIVE` | Flaky tests, or the command is not testing your code | 4 |

Usage and setup errors exit 64. The **proof %** is the share of new lines in blocks the
tests depend on, minus the lines where a planted bug survived.

## Why you can trust the answer

A tool that judges tests has to be careful about its own measurements.

- **It runs a control first.** "Tests still pass without this" only means something if the
  tests would fail with the file destroyed. If no changed file passes that test, Verprax
  destroys *every* source file. If the tests still pass, your command is testing some other
  copy, and you get no verdict.
- **A flaky test cannot prove anything.** The starting point must pass twice, and each
  failure that would mark a block as proven must happen twice.
- **Stale builds cannot fool it.** Every file it writes gets a new, later timestamp, Python
  bytecode is off, and a shared Cargo target directory is ignored.
- **Your work stays put.** Verprax edits only throwaway copies. Your working tree and index
  stay as they were, even when it runs inside a git hook.
- **Same input, same rules.** No language model decides anything.
- **Nothing to trust but this code.** No third-party crates, no `unsafe`, under 1 MB.

## Limits

- **Proven is not correct.** It means your tests depend on the code. Whether they demand the
  *right* behaviour is still your call.
- **A new function is "proven" as soon as something calls it.** Look at the weak spots to see
  whether anything checks what it returns.
- **Planted bugs are simple.** They are small operator, boolean and number edits on changed
  lines. Some survivors are harmless because the edit does not change behaviour.
- **Diff rules are heuristics.** They can miss tricks and can flag legitimate code.
- **It costs test runs:** a few for the experiments, plus one per changed file, one or two
  per block and one per planted bug. For slow suites use `--fast`, `--max-probes`,
  `--max-mutants`, or `--jobs` (only if your tests do not share ports or databases).
- **HTML and CSS are not probed.**
- **The scratch copy holds what git tracks**, plus untracked files that are not ignored.
  `node_modules`, `.venv` and `venv` are shared automatically. Use `--link` for other
  ignored folders and `--setup` for build steps.
- **Tested mainly on Linux**, with Python `unittest`, `cargo test`, `go test` and
  `node --test`. CI also covers macOS; on Windows only the unit tests run.

## FAQ

**Isn't this code coverage?** Coverage tells you a line ran. Verprax tells you whether
anything fails when the line is gone or wrong. A test that calls your code and asserts
nothing gives full coverage and a list of surviving bugs.

**Isn't this mutation testing?** Planted bugs are mutation testing, kept to your changed
lines and to a few edits that are valid in most languages. A dedicated mutation tool for
your language will go deeper. Verprax adds the control, the old-versus-new experiments,
the block-level proof and the diff rules, around whatever test command you already have.

**Does my code go anywhere?** No. Verprax makes no network requests. Your tests do whatever
they normally do.

**What happened to the old Verprax MCP server?** Version 0.4 replaced it. It is in the git
history; see the [changelog](CHANGELOG.md).

---

<p align="center">
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="LICENSE">Apache 2.0</a>
</p>
