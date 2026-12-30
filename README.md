<p align="center">
  <img src="docs/assets/hero.svg" alt="Verprax. Your agent says it works. Break it to believe it." width="100%" />
</p>

<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-D97706" alt="License: Apache 2.0" /></a>
  <img src="https://img.shields.io/badge/built%20with-Rust-334155" alt="Built with Rust" />
  <img src="https://img.shields.io/badge/dependencies-0-16A34A" alt="No dependencies" />
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-welcome-F59E0B" alt="Pull requests welcome" /></a>
</p>

<h3 align="center">Your agent wrote the code. It wrote the tests too.<br/>Then it told you everything passes.</h3>

<p align="center">
  Verprax takes a change from <b>Claude Code, Cursor, Codex, Copilot</b> or you, breaks it on purpose<br/>
  in a throwaway copy, and shows which parts your tests actually check.
</p>

<p align="center">
  <a href="#-quick-start"><b>🚀 Quick start</b></a> &nbsp;·&nbsp;
  <a href="#-superpowers"><b>✨ Superpowers</b></a> &nbsp;·&nbsp;
  <a href="#-make-your-agent-prove-it"><b>🤖 Agents</b></a> &nbsp;·&nbsp;
  <a href="#-performance"><b>⚡ Performance</b></a> &nbsp;·&nbsp;
  <a href="#-why-you-can-trust-it"><b>🔒 Trust</b></a> &nbsp;·&nbsp;
  <a href="#-faq"><b>❓ FAQ</b></a>
</p>

<p align="center">
  <img src="docs/assets/demo.svg" alt="All tests pass, yet Verprax shows that the new total function can be removed without any test failing, a test was skipped, an assertion was weakened and planted bugs go unnoticed. Verdict: suspect." width="100%" />
</p>
<p align="center"><sub>Real Verprax output, shortened. Reproduce it with <a href="demo/demo.sh"><code>sh demo/demo.sh</code></a>.</sub></p>

<table align="center">
  <tr>
    <td align="center" width="20%"><h2>6</h2><sub>experiments on<br/>your change</sub></td>
    <td align="center" width="20%"><h2>1</h2><sub>command, with any<br/>test runner</sub></td>
    <td align="center" width="20%"><h2>0</h2><sub>network requests,<br/>API keys or models</sub></td>
    <td align="center" width="20%"><h2>&lt;1&nbsp;MB</h2><sub>binary, no<br/>dependencies</sub></td>
    <td align="center" width="20%"><h2>1.1&nbsp;s</h2><sub>own overhead on<br/>10,000 files</sub></td>
  </tr>
</table>

---

## 🤔 Why it matters

A passing test suite tells you the tests did not fail. It does not tell you they would fail if the code were wrong, or missing. When the same agent writes both, that gap is where bugs hide.

| You want to know | 😵 A green test run | 🎯 Verprax |
|---|---|---|
| Do the tests check this code? | "Passed" | Which blocks they need, and which they never notice |
| Do the new tests test the change? | "Passed" | Whether they fail without it |
| Were old tests rewritten to fit? | Says nothing | Runs the old tests against the new code |
| Was a test skipped or hollowed out? | "Passed" | Names the file and line |
| Would a wrong operator be caught? | Says nothing | Plants one and tells you |
| Is the command even running this code? | "Passed" | Destroys the code and checks |

## ✨ Superpowers

<p><sub>Every output below is real, trimmed for length.</sub></p>

<table>
  <tr>
    <td width="50%" valign="top">
      <h3><a href="#-a-control-experiment-first">🧪 Control experiment</a></h3>
      Verprax checks that its own measurement works before reporting anything.
    </td>
    <td width="50%" valign="top">
      <h3><a href="#-unmask-theatre-tests">🎭 Theatre detector</a></h3>
      New tests that pass without the new code prove nothing.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3><a href="#-catch-moved-goalposts">🥅 Goalpost check</a></h3>
      Did behaviour change, with the tests edited to match?
    </td>
    <td valign="top">
      <h3><a href="#-block-by-block-proof">🧱 Block-by-block proof</a></h3>
      Each new function or paragraph is removed on its own.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3><a href="#-plant-bugs-and-see-who-notices">🐛 Planted bugs</a></h3>
      Small faults on changed lines. Survivors are your blind spots.
    </td>
    <td valign="top">
      <h3><a href="#-spot-shortcuts">🚨 Shortcut detector</a></h3>
      Skips, hollow assertions, special-cased values, <code>|| true</code>.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3><a href="#-slim-the-diff">🧹 Slim the diff</a></h3>
      A patch that removes what no test needs.
    </td>
    <td valign="top">
      <h3><a href="#-the-proof-map">📍 Proof map</a></h3>
      The whole change on one web page, line by line.
    </td>
  </tr>
  <tr>
    <td valign="top" colspan="2">
      <h3><a href="#-make-your-agent-prove-it">🛂 Stop-hook guard</a></h3>
      Claude Code gets the findings before it can call the task done.
    </td>
  </tr>
</table>

### 🧪 A control experiment first

"The tests still pass without this line" only means something if the tests can fail at all. So Verprax first destroys each changed file and expects a failure.

```text
✘ control              no test notices when shop/email.py is destroyed
✘ UNPROVEN    shop/email.py L2  no test notices even when the whole file is destroyed
        +     return "hello " + name
```

If nothing notices, it destroys **every** source file. Tests that still pass are testing some other copy, such as an installed package or a stale build, and you get `INCONCLUSIVE` instead of a made-up score.

### 🎭 Unmask theatre tests

Old code, new tests. They should fail.

```text
! old code, new tests  PASS: your new or edited tests do not need your change
```

### 🥅 Catch moved goalposts

New code, old tests. In the demo, the agent skipped the one test that would have caught it charging shipping on an empty cart.

```text
✘ new code, old tests  FAIL: behaviour changed and the tests were edited to match; confirm that is intended
        AssertionError: 5 != 0
```

Meant to change it? Say so with `--allow-behaviour-change`.

### 🧱 Block-by-block proof

Verprax removes one function or paragraph at a time and reruns your tests.

```text
✔ PROVEN      shop/cart.py L5-10  tests fail without it
✔ PROVEN      shop/cart.py L11-16  tests fail without it
✘ UNPROVEN    shop/cart.py L17-19  tests still pass without it
        + def total(items, code=None):
        +     amount = discount(subtotal(items), code)
        +     return round(amount + shipping(amount), 2)
```

That last block is the feature the agent was asked to build.

### 🐛 Plant bugs and see who notices

A test can run a line without checking it.

```text
! shop/cart.py:7  change `*` to `/` and every test still passes
! shop/cart.py:12  change `>` to `>=` and every test still passes
! shop/cart.py:12  change `50` to `51` and every test still passes
```

### 🚨 Spot shortcuts

These rules read the diff, so `verprax --scan-only` answers instantly and runs nothing.

```text
HIGH   package.json:3  a failing command is forced to succeed
HIGH   price.py:7  code behaves differently when it detects a test run
HIGH   tests/add.test.js:1  focused test `it.only` silently skips the others
MEDIUM price.py:5  special case for `vip@shop.test`, a value that appears in the tests
MEDIUM price.py:11  error caught and silently ignored
MEDIUM tests/add.test.js:1  a precise assertion was replaced by a vague one
```

### 🧹 Slim the diff

Agents leave things behind. `--slim` writes a patch that removes them and keeps the tests green. You decide whether to apply it.

```text
$ verprax --slim slim.patch -- python3 -m unittest -q
✔ PROVEN      geo.py L3-8  tests fail without it
✘ UNPROVEN    geo.py L9-10  tests still pass without it
        + def volume(w, h, d):
        +     return w * h * d

1 block(s) are not needed. Review slim.patch, then run `git apply` on it
from the repository root.
```

No patch is written when the tests cannot be trusted to say what is needed.

### 📍 The proof map

`verprax --html proof.html -- <tests>`

<p align="center">
  <img src="docs/assets/proof-map.png" alt="HTML proof map: verdict SUSPECT, 45% proof, four experiments, two signals, two proven blocks with surviving bugs highlighted and one unproven block" width="760" />
</p>

## 🚀 Quick start

**1. Install.** You need `git` and Rust 1.88 or newer.

```bash
cargo install --git https://github.com/kunalmalvi/Verprax --locked
```

**2. Run it** in a repository with a change you want to check.

```bash
verprax -- pytest -q                 # your uncommitted work
verprax --base main -- npm test      # everything on this branch
verprax --scan-only                  # diff rules only, runs nothing
```

**3. Read the verdict.**

| Verdict | Meaning | Exit |
|---|---|---|
| `PROVEN` | Every probed block is needed and no planted bug survived | 0 |
| `NOTHING TO PROVE` | No source code changed | 0 |
| `PARTIAL` | Some blocks are unproven or weak, or there is a warning signal | 1 |
| `UNPROVEN` | The tests pass with or without the change | 1 |
| `REVIEW` | Behaviour changed and the tests were edited to match | 2 |
| `SUSPECT` | The change weakens the checks | 2 |
| `BROKEN` | The tests fail | 3 |
| `INCONCLUSIVE` | Flaky tests, or the command does not use your code | 4 |

The **proof %** is the share of new lines in blocks the tests depend on, minus lines where a planted bug survived. Usage and setup errors exit 64.

<details>
<summary><b>🎛 Options</b></summary>

| Option | What it does |
|---|---|
| `--base <rev>` | Compare against a branch or commit |
| `--build <cmd>` | Compile your source (not your tests), to tell "needed to build" from "tested". Found for you with `cargo test` and `go test` |
| `--setup <cmd>` | Run once in each scratch copy, such as a code generator |
| `--link <path>` | Share an ignored file or folder with the scratch copy |
| `--tests <glob>` | Treat more paths as tests |
| `--jobs <n>` | Run experiments in parallel |
| `--fast` | Skip repeat runs and planted bugs |
| `--min-score <pct>` | Let a mostly proven change pass |
| `--html`, `--md`, `--json <file>` | Write a report |

`verprax --help` lists them all.
</details>

## 🤖 Make your agent prove it

**Ask it to.** Put this in `AGENTS.md`, `CLAUDE.md` or your tool's rules file:

```text
Before you say a code change is done, run `verprax -- <test command>` and report the verdict.
Never edit, skip or delete a test to change the verdict.
```

**Or don't let it stop until it has.** Add a Claude Code [stop hook](https://code.claude.com/docs/en/hooks) to `.claude/settings.json`:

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

The agent receives the findings and has to deal with them. The hook sends it back once, so it cannot loop.

**Then try saying:**

> Run verprax on your change and show me the verdict.

> Fix every UNPROVEN block: add a test for it, or delete it.

> Explain the goalpost failure before you edit any test.

<details>
<summary><b>🔁 Run it on pull requests</b></summary>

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

The verdict appears in the job summary, and the job fails when the change is not proven. [`action.yml`](action.yml) lists the inputs.
</details>

## 🌍 Languages

Verprax needs only an exit code from your tests, so the experiments work for any language stored as text.

| What | Where it works |
|---|---|
| Control, old versus new, block removal, slim | Any language |
| Planted bugs | Python, JavaScript, TypeScript, Rust, Go, Java, Kotlin, Scala, C, C++, C#, Ruby, PHP, Swift, Elixir, Dart |
| Skipped-test rules | pytest, unittest, Jest, Vitest, Mocha, Rust, Go, JUnit, C#, PHPUnit |
| Build step found for you | Rust, Go |

Tested end to end with Python `unittest`, `cargo test`, `go test` and `node --test`. The other languages follow the same rules but have not been run here.

## 🔧 How it works

```mermaid
flowchart LR
    change["📝 Your change"] --> lab["🧪 Scratch copy"]
    tests["Your test command"] --> lab
    lab --> control["Control"]
    control --> cross["Old vs new"]
    cross --> blocks["Remove blocks"]
    blocks --> bugs["Plant bugs"]
    bugs --> verdict["⚖️ Verdict and proof map"]
    change --> rules["🚨 Diff rules"]
    rules --> verdict
```

1. **Snapshot.** Your working tree becomes a git tree, without touching your index.
2. **Cut.** The change is split into blocks, and test blocks are separated from source blocks.
3. **Experiment.** Each variant is rebuilt exactly from old and new contents, so a revert cannot fail to apply.
4. **Judge.** Fixed rules turn the results into a verdict. No model decides anything.

## ⚡ Performance

Seven test runs on a one-line change, on an 8-CPU Linux machine. The test command was a `grep`, so this is Verprax's own overhead:

| Repository | Total time |
|---|---|
| 10 files | 0.09 s |
| 1,000 files | 0.26 s |
| 10,000 files | 1.09 s |

In real use your test suite dominates. Expect a few runs for the experiments, one per changed file, one or two per block and one per planted bug. For slow suites use `--fast`, `--max-probes`, `--max-mutants` or `--jobs`.

## 🔒 Why you can trust it

- **Control first.** A result is reported only after the tests show they can see the code.
- **Flaky tests prove nothing.** The starting point must pass twice, and a failure that would prove a block must happen twice.
- **Stale builds cannot fool it.** Every written file gets a new, later timestamp, Python bytecode is off and a shared Cargo target directory is ignored.
- **Your work stays put.** Only throwaway copies are edited, even when Verprax runs inside a git hook.
- **Stays local.** Verprax makes no network requests and has no telemetry.
- **Small enough to read.** No third-party crates and no `unsafe`.

The scratch copy protects your files; it is not a security sandbox. Your tests run with your permissions. See [SECURITY.md](SECURITY.md).

## 📏 Know the limits

- **Proven is not correct.** It means your tests depend on the code. Whether they demand the right behaviour is still your call.
- **A new function counts as proven once something calls it.** The weak spots show whether anything checks its result.
- **Planted bugs are simple.** They are operator, boolean and number edits. Some survivors are harmless.
- **Diff rules are heuristics.** They can miss tricks and can flag legitimate code.
- **HTML and CSS are not probed.**
- **The scratch copy holds what git tracks**, plus untracked files that are not ignored. `node_modules`, `.venv` and `venv` are shared automatically.
- **Use `--jobs` only if your tests do not share ports or databases.**
- **Tested mainly on Linux.** CI also covers macOS. On Windows only the unit tests run.

## ❓ FAQ

<details>
<summary><b>Isn't this code coverage?</b></summary>

Coverage tells you a line ran. Verprax tells you whether anything fails when the line is gone or wrong. A test that calls your code and asserts nothing gives full coverage and a list of surviving bugs.
</details>

<details>
<summary><b>Isn't this mutation testing?</b></summary>

Planted bugs are mutation testing, limited to your changed lines and a few edits that work in most languages. A dedicated mutation tool for your language goes deeper. Verprax adds the control, the old-versus-new runs, block proof and diff rules around the test command you already have.
</details>

<details>
<summary><b>Does it use AI, or send my code anywhere?</b></summary>

No. It is fixed rules and your own tests. It makes no network requests. Your tests do whatever they normally do.
</details>

<details>
<summary><b>Will it change my code?</b></summary>

No. Even `--slim` only writes a patch file for you to review.
</details>

<details>
<summary><b>What happened to the old Verprax MCP server?</b></summary>

Version 0.4 replaced it. It is in the git history; see the [changelog](CHANGELOG.md).
</details>

## 🛠 Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and test.

Good places to help:

- 🐛 Planted bugs for more languages and constructs
- 🪟 End-to-end tests on Windows
- 📦 Release binaries and a one-command installer
- 🎯 Running only the tests that touch a block, to cut run time
- 🧭 Trying it on your codebase and [reporting what it got wrong](https://github.com/kunalmalvi/Verprax/issues/new)

Report security problems privately, as described in [SECURITY.md](SECURITY.md). Everyone taking part is expected to follow the [code of conduct](CODE_OF_CONDUCT.md).

## 📄 License

[Apache 2.0](LICENSE).

---

<p align="center">
  <b>If Verprax catches your agent once, <a href="https://github.com/kunalmalvi/Verprax">give it a ⭐</a> so others can find it.</b>
</p>
