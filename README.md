<p align="center">
  <img src="docs/assets/hero.svg" alt="Verprax. Your agent says it works. Break it to believe it." width="100%" />
</p>

<p align="center">
  <a href="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml"><img src="https://github.com/kunalmalvi/Verprax/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status" /></a>
  <a href="https://github.com/kunalmalvi/Verprax/releases/latest"><img src="https://img.shields.io/github/v/release/kunalmalvi/Verprax?color=D97706" alt="Latest release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-D97706" alt="License: Apache 2.0" /></a>
  <img src="https://img.shields.io/badge/built%20with-Rust-334155" alt="Built with Rust" />
  <img src="https://img.shields.io/badge/third--party%20crates-0-16A34A" alt="No third-party crates" />
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-welcome-F59E0B" alt="Pull requests welcome" /></a>
</p>

<h3 align="center">The definition of done for code an AI wrote.</h3>

<p align="center">
  Your agent wrote the code, wrote the tests, and told you everything passes.<br/>
  Verprax <b>breaks the change on purpose</b>, watches what the tests notice, and hands back<br/>
  <b>a to-do list your agent can finish</b>. Repeat until it says <code>PROVEN</code>.
</p>

<p align="center">
  <sub>One small Rust program that removes each new block, plants small bugs in your change and reruns<br/>
  your own tests to see what they notice. No model judges the result.</sub>
</p>

<p align="center">
  <b>Claude Code · Codex · Gemini CLI · Copilot · Cursor · Kiro · OpenCode · Goose · Qwen · Grok · OpenHands · and more</b><br/>
  <sub>One command, <code>verprax init</code>, and your agent is handed what is missing when it tries to call the work done.</sub>
</p>

<p align="center">
  <a href="#-quick-start"><b>🚀 Quick start</b></a> &nbsp;·&nbsp;
  <a href="#-the-proof-loop"><b>🔁 Proof loop</b></a> &nbsp;·&nbsp;
  <a href="#-superpowers"><b>✨ Superpowers</b></a> &nbsp;·&nbsp;
  <a href="#-works-with-your-agent"><b>🤖 Agents</b></a> &nbsp;·&nbsp;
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
    <td align="center" width="20%"><h2>7</h2><sub>experiments on<br/>your change</sub></td>
    <td align="center" width="20%"><h2>13</h2><sub>agents tested with<br/>their real CLIs</sub></td>
    <td align="center" width="20%"><h2>8</h2><sub>languages checked<br/>in CI</sub></td>
    <td align="center" width="20%"><h2>0</h2><sub>AI models, network<br/>calls or third-party crates</sub></td>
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
      <h3><a href="#-works-with-your-agent">🛂 Stop-hook guard</a></h3>
      The agent gets the tasks when it tries to stop.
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

It also catches tests that only look like proof. A test that hashes or reads your source fails
for every planted bug without ever calling it, so Verprax adds nothing but comments and reruns:

```text
✘ comments only   the tests fail when nothing but comments is added: they read your code, not run it
```

Every trick a real model has used is replayed in CI
([`tests/e2e/attacks.py`](tests/e2e/attacks.py)). Changes to formatting or comments alone are
left alone.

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
| `--head <rev>` | Judge that commit instead of the working tree |
| `--html`, `--md`, `--json <file>` | Write a report |
| `--scan-only` | Diff rules only, nothing is run |
| `--allow-behaviour-change` | The old tests are expected to fail |
| `--refactor` | Behaviour must not change: accept rewritten code the tests still pass and catch planted bugs in |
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

## 🤖 Works with your agent

```bash
verprax init            # sets up every agent it finds in this repository and on this machine
verprax init cursor     # or name the ones you want
verprax init --list     # everything it knows
```

That writes the hook or plugin each tool reads, adds to settings files you already have without
touching what is in them, and leaves a short note in `AGENTS.md`. Commit the files and everyone
who clones the repository gets the same guard, as long as `verprax` is on their `PATH`.

From then on, saying it is finished is not the end of it. When an agent with a stop hook tries to
stop, Verprax proves the change and, if something is missing, sends the task list straight back.

### Tested with the real CLI

Whenever Verprax's code changes, and once a week, CI installs each of these agents, runs `verprax init`, and gives it a
model that writes a function and no test. The job passes only if the agent is sent back, writes the
test, and is then let go. The model is scripted; the agent and its hooks are the real ones.

| Agent | `verprax init …` | What it may ask you first |
|---|---|---|
| Claude Code | `claude` | |
| Codex CLI | `codex` | Trust the project, approve the hook with `/hooks` |
| Gemini CLI | `gemini` | Trust the folder |
| GitHub Copilot CLI | `copilot` | Trust the folder |
| Antigravity | `antigravity` | Trust the workspace |
| OpenCode 1 and 2 | `opencode` | |
| Kilo Code | `kilo` | |
| Goose | `goose` | |
| Qwen Code | `qwen` | Trust the folder (`security.folderTrust`) |
| Grok Build | `grok` | `/hooks-trust` |
| OpenHands | `openhands` | |
| Junie | `junie` (set up for your user) | |
| Pi | `pi` | Approve the project |

Kiro (`verprax init kiro`) has been tested with its real command-line tool and model, on request
rather than weekly because it costs credits. Trust the workspace when it asks. It sends the agent
back once per request.

### Set up from each tool's documentation

These need an account to run, so CI cannot drive them. Please
[tell us](https://github.com/kunalmalvi/Verprax/issues/new) if one misbehaves.

| Agent | `verprax init …` |
|---|---|
| Cursor | `cursor` |
| Factory Droid | `droid` |
| Devin | `devin` |
| Amp | `amp` |

### Every other tool

| Command | What it does |
|---|---|
| `verprax init agents` | Tells the agent to run Verprax, through `AGENTS.md`. For Cline, Augment, Windsurf, Crush, Zed, Warp and the rest |
| `verprax init aider` | Aider runs Verprax after each edit and reads the result |
| `verprax init git` | A pre-push hook: unproven commits do not leave your machine, whoever wrote them |
| `verprax init ci` | A GitHub Actions workflow that checks every pull request |

A note in `AGENTS.md` only asks. A stop hook insists, up to three times. The pre-push hook refuses the
push (unless you skip it with `--no-verify`), and a CI check you mark as required blocks the merge.

<details>
<summary><b>🛂 How the stop hook behaves</b></summary>

- When a session starts it records the commit, so work the agent commits or pushes is still checked.
- It sends the agent back at most three times in a row, so it cannot loop. Kiro runs a stop hook
  only once per request, so there the agent is asked to run `verprax` again itself, which it can
  ignore. The push and CI checks still apply.
- Work it has already accepted, or that has not changed since the last check, is not run again.
- Started above the repository, as Kiro Web does, it checks the one repository in that folder. With
  several it stays quiet.
- It stays quiet where there is no repository or no test command.
- When two tools read each other's settings, only one check runs.
- A change that removes, weakens or switches off the hook is reported as `SUSPECT`.
- With no test command left, the diff rules still apply, so deleting the tests is not a way out.
- It stops probing after 8 minutes, inside the 10 the hook files allow.

To pass your own test command, add it after `--hook` in the file `init` wrote, for example
`verprax --hook -- pytest -q`. To remove Verprax, delete that file or the entry in it.

`opencode run` (OpenCode 1) and `kilo run` exit before a plugin can answer; their apps do not.
Cursor's print mode, `cursor-agent -p`, does not run stop hooks. Use `verprax init git` there.
</details>

### 🔁 Run it on every pull request

Save this as `.github/workflows/verprax.yml`, or let `verprax init ci` write it:

```yaml
name: Verprax
on: pull_request
permissions:
  contents: read
jobs:
  prove:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
        with:
          fetch-depth: 0          # Verprax needs the base branch
      # Install what your tests need here, as your other workflows do. For example:
      # - run: pip install -r requirements.txt
      - uses: kunalmalvi/Verprax@v0.5.1
        # with:
        #   test-command: pytest -q    # only if the detected command is wrong
```

The verdict and task list appear in the job summary, and the job fails when the change is not
proven. GitHub's own runners already have the Git and Rust it needs. In a container or on your own
runner, add `- uses: dtolnay/rust-toolchain@stable` first (Rust 1.88 or newer).
[`action.yml`](action.yml) lists every input.

## 🌍 Languages

Verprax needs only an exit code from your tests. On every push to `main` and every pull request targeting it, CI runs it on a real
project in each of **Python, JavaScript, Go, Rust, Java, Ruby, PHP and C++**, and requires
it to tell the tested function from the untested one. See
[`tests/languages.sh`](tests/languages.sh).

| What | Where it works |
|---|---|
| Control, old versus new, block removal | Any language |
| Planted bugs | The eight above, plus TypeScript, Kotlin, Scala, C, C#, Swift, Elixir and Dart |
| Skipped-test rules | pytest, unittest, Jest, Vitest, Mocha, Rust, Go, JUnit, NUnit, PHPUnit |

## ⚡ Performance

**Verprax's own overhead**, measured with 0.5.1 on 8-CPU Linux: a change that adds one function,
eight test runs, with `grep` standing in for the tests. Median of five:

| Repository | Total time |
|---|---|
| 10 files | 0.13 s |
| 1,000 files | 0.33 s |
| 10,000 files | 1.09 s |

**On a real project:** [`click`](https://github.com/pallets/click) commit `b15f2827`, about 2,700
tests that take 7 seconds to run once, was judged `PROVEN` in under **2 minutes** (23 test runs) on
the same machine. Expect a small multiple of your test time for each block in your change.

Your test suite is the main cost, so Verprax spends runs carefully. It runs the relevant
tests first, stops at the first failure, runs experiments side by side when your tests can
stand it, settles a heavily changed file in one run when nothing depends on it, and tells
you exactly what a time budget did not reach.

## 🔒 Why you can trust it

- **Control first.** A result is reported only after the tests show they can see the code.
- **Flaky tests prove nothing.** The starting point must pass twice, and a failure that would prove a block must happen twice, the second time with nothing else running.
- **Guarded against stale builds.** Each changed file Verprax writes into a scratch copy gets a later timestamp than the one before, so tools that compare timestamps rebuild it. Python bytecode writing is off and an inherited `CARGO_TARGET_DIR` is dropped. If your tests still run some other copy, the control experiment says `INCONCLUSIVE`.
- **Your work stays put.** Its experiments edit throwaway copies only, even inside a git hook. Ignored dependency folders are shared with them; [SECURITY.md](SECURITY.md) says what that means.
- **Verprax sends nothing anywhere.** It makes no network requests and uses no telemetry or model. Your tests and your agent behave as they always do.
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
<summary><b>I only refactored. Why does it say UNPROVEN?</b></summary>

No test can fail without a change that behaves the same. If that is what you meant, run
`verprax --refactor` (or add it to the hook or CI command): rewritten code then passes when your
tests still pass and catch the bugs planted in it.
</details>

<details>
<summary><b>Can an AI still cheat it?</b></summary>

It can be made much harder, not impossible: a test is code, and code can find new ways to look
busy. A real model has been set against Verprax, and each trick it found is closed and replayed in
CI. Read the tests your agent wrote.
</details>

<details>
<summary><b>My agent's hook never fires.</b></summary>

Check that `verprax` is on the `PATH` the agent starts with (an editor opened from the desktop may
have a shorter one), start a new session, and look at the trust step in the
[tables above](#-works-with-your-agent).
</details>

<details>
<summary><b>Do I need an MCP server?</b></summary>

No. Every coding agent has a shell, so it can run `verprax` itself, and hooks make it where they
can. There is nothing to keep running.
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
- 🤖 Trying a tool from the "set up from documentation" table and reporting what happened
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
