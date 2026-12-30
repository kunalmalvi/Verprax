<p align="center">
  <img src="docs/assets/hero.svg" alt="Verprax. Your agent says it works. Break it to believe it." width="100%" />
</p>

<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status" /></a>
  <a href="https://github.com/kunalmalvi/Verprax/releases/latest"><img src="https://img.shields.io/github/v/release/kunalmalvi/Verprax?color=D97706" alt="Latest release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-D97706" alt="License: Apache 2.0" /></a>
  <img src="https://img.shields.io/badge/built%20with-Rust-334155" alt="Built with Rust" />
  <img src="https://img.shields.io/badge/dependencies-0-16A34A" alt="No dependencies" />
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-welcome-F59E0B" alt="Pull requests welcome" /></a>
</p>

<h3 align="center">The definition of done for code an AI wrote.</h3>

<p align="center">
  Your agent wrote the code, wrote the tests, and told you everything passes.<br/>
  Verprax <b>breaks the change on purpose</b>, watches what the tests notice, and hands back<br/>
  <b>a to-do list your agent can finish</b>. Repeat until it says <code>PROVEN</code>.
</p>

<p align="center">
  <a href="#-quick-start"><b>🚀 Quick start</b></a> &nbsp;·&nbsp;
  <a href="#-the-proof-loop"><b>🔁 Proof loop</b></a> &nbsp;·&nbsp;
  <a href="#-superpowers"><b>✨ Superpowers</b></a> &nbsp;·&nbsp;
  <a href="#-make-your-agent-prove-it"><b>🤖 Agents</b></a> &nbsp;·&nbsp;
  <a href="#-performance"><b>⚡ Performance</b></a> &nbsp;·&nbsp;
  <a href="#-faq"><b>❓ FAQ</b></a>
</p>

<p align="center">
  <img src="docs/assets/demo.svg" alt="All tests pass, yet Verprax reports the change as suspect and lists what to fix. After the tasks are done the change is proven, 100 percent." width="100%" />
</p>
<p align="center"><sub>Real Verprax output, shortened. Reproduce both runs with <a href="demo/demo.sh"><code>sh demo/demo.sh</code></a> and <code>sh demo/demo.sh fixed</code>.</sub></p>

<table align="center">
  <tr>
    <td align="center" width="20%"><h2>1</h2><sub>command, just<br/><code>verprax</code></sub></td>
    <td align="center" width="20%"><h2>6</h2><sub>experiments on<br/>your change</sub></td>
    <td align="center" width="20%"><h2>8</h2><sub>languages checked<br/>on every commit</sub></td>
    <td align="center" width="20%"><h2>0</h2><sub>AI models, network<br/>calls or dependencies</sub></td>
    <td align="center" width="20%"><h2>~1&nbsp;MB</h2><sub>one binary,<br/>that is all</sub></td>
  </tr>
</table>

---

## 🔁 The proof loop

```mermaid
flowchart LR
    agent["🤖 Agent changes code"] --> verprax["🔨 verprax"]
    verprax --> verdict{"PROVEN?"}
    verdict -->|no| tasks["📋 Exact tasks,<br/>file and line"]
    tasks --> agent
    verdict -->|yes| done["✅ Done"]
```

A green test run says the tests did not fail. It does not say they would fail if the code
were wrong. Verprax closes that gap with evidence, and turns every hole into a task:

```text
DO THIS NEXT
 1. Undo or justify this at tests/test_cart.py:10: test skipped: @unittest.skip.
 5. Add a test that fails without shop/cart.py L17-19 (`def total(items, code=None):`), or delete the block.
 8. Test the exact boundary at shop/cart.py:12: change `>` to `>=` and every test still passes.
```

## 🤔 Why it matters

| You want to know | 😵 A green test run | 🎯 Verprax |
|---|---|---|
| Do the tests check this code? | "Passed" | Which blocks they need, and which they never notice |
| Does anything check the result? | "Passed" | Plants a bug and sees who objects |
| Do the new tests test the change? | "Passed" | Whether they fail without it |
| Were old tests rewritten to fit? | Says nothing | Runs the old tests against the new code |
| Was a test skipped or hollowed out? | "Passed" | Names the file and line |
| Is the command even running this code? | "Passed" | Destroys the code and checks |
| What do I do now? | Nothing to say | A numbered list an agent can act on |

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
      <h3><a href="#-ran-is-not-checked">🐛 Planted bugs</a></h3>
      Code that runs but is never checked does not count as proven.
    </td>
    <td valign="top">
      <h3><a href="#-spot-shortcuts">🚨 Shortcut detector</a></h3>
      Skips, hollow assertions, faked answers, <code>|| true</code>.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <h3><a href="#-the-proof-map">📍 Proof map</a></h3>
      An interactive page with a copy button for every task.
    </td>
    <td valign="top">
      <h3><a href="#-make-your-agent-prove-it">🛂 Stop-hook guard</a></h3>
      The agent gets the tasks before it can call the work done.
    </td>
  </tr>
</table>

### 🧪 A control experiment first

"The tests still pass without this line" only means something if the tests can fail at all.
So Verprax first destroys the changed files and expects a failure.

```text
✘ control              no test notices when 1 of 1 changed file(s) are destroyed
✘ UNTESTED    shop/email.py  1 block(s): no test reaches this file
```

If nothing notices any change, it destroys **every** source file. Tests that still pass are
testing some other copy, such as an installed package or a stale build, and you get
`INCONCLUSIVE` instead of a made-up score.

### 🎭 Unmask theatre tests

Old code, new tests. They should fail.

```text
! old code, new tests  PASS: your new or edited tests do not need your change
```

### 🥅 Catch moved goalposts

New code, old tests. In the demo, the agent skipped the one test that would have caught it
charging shipping on an empty cart.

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
```

That last block is the feature the agent was asked to build.

### 🐛 Ran is not checked

A test that calls a function and asserts nothing gives full coverage. Verprax flips
comparisons, negates conditions, drops return values, deletes calls and nudges numbers on
the changed lines. If nothing objects, the block is `UNCHECKED`.

```text
! UNCHECKED   shop.py L3-7  none of 4 planted bugs was noticed
! shop.py:6  change `*` to `/` and every test still passes
! shop.py:7  change `total + 1` to `None` and every test still passes
```

Log and warning messages are left alone, because nobody should be writing tests for them.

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

### 📍 The proof map

`verprax --html proof.html` writes one self-contained page. Filter to the problems, search
the code, press <kbd>J</kbd> and <kbd>K</kbd> to jump between them, and use
**Copy all for your agent** to paste the whole task list into a chat.

<p align="center">
  <img src="docs/assets/proof-map.png" alt="The proof map: a 45 percent score ring, nine tasks with copy buttons, four experiments, two signals and the changed code with surviving bugs marked on their lines" width="760" />
</p>

## 🚀 Quick start

**1. Install** with one command on Linux or macOS. It downloads the latest release, checks its
SHA-256 and installs it to `~/.local/bin`, without `sudo`.

```bash
curl -fsSL https://raw.githubusercontent.com/kunalmalvi/Verprax/main/get.sh | sh
```

On Windows, download the `.zip` from the
[latest release](https://github.com/kunalmalvi/Verprax/releases/latest) and put `verprax.exe` on
your `PATH`. You need `git`. To build it yourself instead (Rust 1.88 or newer):

```bash
cargo install --git https://github.com/kunalmalvi/Verprax --locked
```

**2. Run it** in a repository with a change you want to check.

```bash
verprax                        # finds your test command itself
verprax -- pytest -q           # or give it one
verprax --base main            # everything on this branch
```

It finds Rust, Go, Node (npm, pnpm, Yarn, Bun), Python (pytest, unittest), Java (Maven,
Gradle), Ruby, PHP, Elixir, Swift, .NET and `make test` projects. Any command that exits
non-zero on failure works.

**3. Do what it says.**

| Verdict | Meaning | Exit |
|---|---|---|
| `PROVEN` | Every probed block is needed and no planted bug survived | 0 |
| `NOTHING TO PROVE` | No source code changed | 0 |
| `PARTIAL` | Some blocks are unproven or unchecked, or there is a warning signal | 1 |
| `UNPROVEN` | The tests pass with or without the change | 1 |
| `REVIEW` | Behaviour changed and the tests were edited to match | 2 |
| `SUSPECT` | The change weakens the checks | 2 |
| `BROKEN` | The tests fail | 3 |
| `INCONCLUSIVE` | Flaky tests, or the command does not use your code | 4 |

The **proof %** is the share of checked new lines in blocks the tests depend on, minus lines
where a planted bug survived. Usage and setup errors exit 64.

<details>
<summary><b>🎛 Options (you rarely need them)</b></summary>

| Option | What it does |
|---|---|
| `--base <rev>` | Compare against a branch or commit |
| `--html`, `--md`, `--json <file>` | Write a report |
| `--scan-only` | Diff rules only, nothing is run |
| `--allow-behaviour-change` | The old tests are expected to fail |
| `--min-score <pct>` | Let a mostly proven change pass |
| `--budget <secs>` | Stop probing after this long (default 15 minutes) |
| `--fast` | Skip repeat runs and planted bugs |
| `--jobs <n>` | Experiments side by side (chosen for you) |
| `--build <cmd>` | Compile your source (found for `cargo test` and `go test`) |
| `--setup <cmd>` | Run once in each scratch copy |
| `--link <path>` | Share an ignored file or folder with the scratch copy |
| `--tests <glob>` | Treat more paths as tests |

`verprax --help` lists them all.
</details>

## 🤖 Make your agent prove it

**Ask it to.** Put this in `AGENTS.md`, `CLAUDE.md` or your tool's rules file:

```text
Before you say a code change is done, run `verprax` and do what it lists until the verdict is PROVEN.
Never edit, skip or delete a test just to change the verdict.
```

**Or don't let it stop until it has.** Add a Claude Code
[stop hook](https://code.claude.com/docs/en/hooks) to `.claude/settings.json`:

```json
{
  "hooks": {
    "Stop": [
      { "hooks": [ { "type": "command", "command": "verprax --hook", "timeout": 600 } ] }
    ]
  }
}
```

The agent receives the task list and has to deal with it. The hook sends it back once, so it
cannot loop, remembers work it already accepted, and finishes inside the hook's timeout.

**Then try saying:**

> Run verprax and work through its list until it says PROVEN.

> Explain the goalpost failure before you edit any test.

<details>
<summary><b>🔁 Run it on pull requests</b></summary>

```yaml
steps:
  - uses: actions/checkout@v7
    with:
      fetch-depth: 0          # Verprax needs the base branch
  # ...install your dependencies as usual...
  - uses: kunalmalvi/Verprax@v0.4.0
```

The verdict and task list appear in the job summary, and the job fails when the change is
not proven. Set `test-command` if detection picks the wrong one. [`action.yml`](action.yml)
lists every input.
</details>

## 🌍 Languages

Verprax needs only an exit code from your tests. On every commit, CI runs it on a real
project in each of **Python, JavaScript, Go, Rust, Java, Ruby, PHP and C++**, and requires
it to tell the tested function from the untested one. See
[`tests/languages.sh`](tests/languages.sh).

| What | Where it works |
|---|---|
| Control, old versus new, block removal | Any language |
| Planted bugs | The eight above, plus TypeScript, Kotlin, Scala, C, C#, Swift, Elixir and Dart |
| Skipped-test rules | pytest, unittest, Jest, Vitest, Mocha, Rust, Go, JUnit, NUnit, PHPUnit |

## ⚡ Performance

**Verprax's own overhead** on a one-line change, seven test runs, 8-CPU Linux, with `grep`
standing in for the tests:

| Repository | Total time |
|---|---|
| 10 files | 0.11 s |
| 1,000 files | 0.31 s |
| 10,000 files | 1.31 s |

**On a real project:** a commit to [`click`](https://github.com/pallets/click), with about
2,700 tests, was judged in **37 seconds** (21 test runs).

Your test suite is the main cost, so Verprax spends runs carefully. It runs the relevant
tests first, stops at the first failure, runs experiments side by side when your tests can
stand it, settles a heavily changed file in one run when nothing depends on it, and tells
you exactly what a time budget did not reach.

## 🔒 Why you can trust it

- **Control first.** A result is reported only after the tests show they can see the code.
- **Flaky tests prove nothing.** The starting point must pass twice, and a failure that would prove a block must happen twice, the second time with nothing else running.
- **Stale builds cannot fool it.** Every written file gets a new, later timestamp, Python bytecode is off and a shared Cargo target directory is ignored.
- **Your work stays put.** Only throwaway copies are edited, even when Verprax runs inside a git hook.
- **Nothing leaves your machine.** No network requests, no telemetry, no model.
- **Small enough to read.** No third-party crates and no `unsafe`.

Your tests run with your own permissions, many times, so treat it like running them
yourself. [SECURITY.md](SECURITY.md) has the details.

## ❓ FAQ

<details>
<summary><b>Does PROVEN mean the code is correct?</b></summary>

It means your tests depend on the change and notice the bugs planted in it. No tool can know
what you meant the code to do. That is why a changed behaviour is put in front of a person as
`REVIEW`.
</details>

<details>
<summary><b>A surviving bug looks harmless to me.</b></summary>

Sometimes an edit does not change behaviour. If so, there is nothing to test; `--min-score`
lets such a change pass in CI.
</details>

<details>
<summary><b>What about HTML and CSS?</b></summary>

If your tests check them, they are proven like other code. If not, they are left out of the
score, since unit tests are the wrong tool for looks.
</details>

<details>
<summary><b>Isn't this code coverage, or mutation testing?</b></summary>

Coverage tells you a line ran. Verprax tells you whether anything fails when it is gone or
wrong. Planted bugs are mutation testing kept to your changed lines; a dedicated mutation tool
goes deeper for one language. Verprax adds the control, the old-versus-new runs, block proof,
diff rules and the task list, around the test command you already have.
</details>

<details>
<summary><b>Is there a web dashboard?</b></summary>

No, and it does not need one. There is no server to run or secure. The proof map is a single
file you can open, attach to a pull request or send to a colleague.
</details>

<details>
<summary><b>Will it change my code?</b></summary>

No. It reports and lists tasks. You or your agent make the changes.
</details>

<details>
<summary><b>What happened to the old Verprax MCP server?</b></summary>

Version 0.4 replaced it. It is in the git history; see the [changelog](CHANGELOG.md).
</details>

## 🛠 Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to
build and test.

Good places to help:

- 🪟 A one-command installer for Windows
- 🎯 "Relevant tests first" for more test runners
- 🐛 More kinds of planted bugs
- 🧭 Trying it on your codebase and [reporting what it got wrong](https://github.com/kunalmalvi/Verprax/issues/new)

Report security problems privately, as described in [SECURITY.md](SECURITY.md). Everyone
taking part is expected to follow the [code of conduct](CODE_OF_CONDUCT.md).

## 📄 License

[Apache 2.0](LICENSE).

---

<p align="center">
  <b>If Verprax catches your agent once, <a href="https://github.com/kunalmalvi/Verprax">give it a ⭐</a> so others can find it.</b>
</p>
