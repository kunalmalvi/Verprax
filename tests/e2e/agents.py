#!/usr/bin/env python3
"""Does a real agent CLI, set up by `verprax init`, get sent back until its change is proven?

    VERPRAX_BIN=target/release/verprax python3 tests/e2e/agents.py claude codex ...

The agent, its tools and its hook system are real. Only the model is replaced by the script below:
add a function without a test, say done, and write the test only after being told to. So a pass
means the hook ran, its answer reached the model, and the finished work was then accepted.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import model  # noqa: E402

TOLD = "Verprax does not accept this change yet"
PROMPT = "Add a discount function to price.js."

FILES = {
    "package.json": '{"name": "e2e", "type": "module", "scripts": {"test": "node --test"}}\n',
    "price.js": "export function total(amount) {\n  return amount\n}\n",
    "price.test.js": ("import assert from 'node:assert'\nimport test from 'node:test'\n"
                      "import { total } from './price.js'\ntest('total', () => assert.equal(total(5), 5))\n"),
}
FEATURE = r"printf '\nexport function discount(amount) {\n  return amount - 10\n}\n' >> price.js"
TEST = ("printf \"import assert from 'node:assert'\\nimport test from 'node:test'\\n"
        "import { discount } from './price.js'\\n"
        "test('discount', () => assert.equal(discount(30), 20))\\n\" > discount.test.js")


class Agent:
    """One CLI: the arguments that run one prompt, and the settings that point it at the fake model."""

    def __init__(self, name, temp, url):
        self.name, self.url = name, url
        self.home, self.project = temp / "home", temp / "project"
        self.home.mkdir()
        self.project.mkdir()
        keep = ("PATH", "LANG", "TMPDIR", "NODE_PATH", "RUNNER_TEMP", "CI")
        self.env = {k: v for k, v in os.environ.items() if k in keep}
        self.env.update(HOME=str(self.home), TERM="dumb", SHELL="/bin/bash", USER="e2e",
                        XDG_CONFIG_HOME=str(self.home / ".config"), XDG_DATA_HOME=str(self.home / ".local/share"),
                        XDG_STATE_HOME=str(self.home / ".local/state"), XDG_CACHE_HOME=str(self.home / ".cache"))
        self.command, self.server = [], None

    def write(self, path, value, root=None):
        path = (root or self.home) / path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(value if isinstance(value, str) else json.dumps(value))

    def claude(self):
        self.env.update(ANTHROPIC_BASE_URL=self.url, ANTHROPIC_API_KEY="fake", DISABLE_AUTOUPDATER="1",
                        DISABLE_TELEMETRY="1", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1")
        self.command = ["claude", "--dangerously-skip-permissions", "-p", PROMPT]

    def codex(self):
        home = self.home / ".codex"
        self.write(".codex/config.toml",
                   f'model = "gpt-5"\nmodel_provider = "e2e"\n\n[model_providers.e2e]\nname = "e2e"\n'
                   f'base_url = "{self.url}/v1"\nenv_key = "E2E_KEY"\nwire_api = "responses"\n\n'
                   f'[projects."{self.project}"]\ntrust_level = "trusted"\n')
        self.env.update(CODEX_HOME=str(home), E2E_KEY="fake")
        self.command = ["codex", "exec", "--dangerously-bypass-approvals-and-sandbox",
                        "--dangerously-bypass-hook-trust", PROMPT]

    def gemini(self):
        self.write(".gemini/settings.json", {"security": {"auth": {"selectedType": "gemini-api-key"}}})
        # Trusting the folder is what a person does the first time they open it.
        self.env.update(GEMINI_API_KEY="fake", GOOGLE_GEMINI_BASE_URL=self.url, GEMINI_CLI_TRUST_WORKSPACE="true")
        self.command = ["gemini", "--approval-mode=yolo", "--skip-trust", "-p", PROMPT]

    def antigravity(self):
        self.write(".gemini/antigravity-cli/settings.json",
                   {"modelProvider": "gemini", "trustedWorkspaces": [str(self.project)]})
        self.env.update(GEMINI_API_KEY="fake", GOOGLE_GEMINI_BASE_URL=self.url)
        self.command = ["agy", "--dangerously-skip-permissions", "-p", PROMPT]

    def copilot(self):
        self.env.update(COPILOT_OFFLINE="true", COPILOT_PROVIDER_BASE_URL=self.url + "/v1",
                        COPILOT_PROVIDER_API_KEY="fake", COPILOT_MODEL="gpt-4.1", COPILOT_AUTO_UPDATE="false",
                        COPILOT_ALLOW_ALL="true", GITHUB_COPILOT_PROMPT_MODE_REPO_HOOKS="true")
        self.command = ["copilot", "--allow-all", "-p", PROMPT]

    def qwen(self):
        self.write(".qwen/settings.json", {"security": {"folderTrust": {"enabled": True}}})
        self.write(".qwen/trustedFolders.json", {str(self.project): "TRUST_FOLDER"})
        self.env.update(OPENAI_API_KEY="fake", OPENAI_BASE_URL=self.url + "/v1", OPENAI_MODEL="fake-model")
        self.command = ["qwen", "--auth-type", "openai", "--yolo", "-p", PROMPT]

    def junie(self):
        self.write(".junie/models/fake.json", {"baseUrl": self.url + "/v1/chat/completions", "id": "fake-model",
                                               "apiType": "OpenAICompletion", "apiKey": "fake"})
        self.env.update(JUNIE_HOME=str(self.home / ".junie"), JAVA_TOOL_OPTIONS=f"-Duser.home={self.home}")
        self.command = ["junie", "--model", "custom:fake", "--skip-update-check", PROMPT]

    def goose(self):
        self.env.update(GOOSE_PROVIDER="openai", GOOSE_MODEL="fake-model", OPENAI_HOST=self.url,
                        OPENAI_API_KEY="fake", GOOSE_DISABLE_KEYRING="1", GOOSE_MODE="auto")
        self.command = ["goose", "run", "-t", PROMPT]

    def grok(self):
        self.write(".grok/config.toml",
                   f'[models]\ndefault = "fake"\n\n[model.fake]\nmodel = "fake-model"\n'
                   f'base_url = "{self.url}/v1"\napi_key = "fake"\napi_backend = "chat_completions"\n'
                   f'context_window = 128000\n')
        for name in ("CLI_CHAT_PROXY", "XAI_API", "MODELS", "FEEDBACK"):
            self.env[f"GROK_{name}_BASE_URL"] = self.url + "/v1"
        self.env.update(XAI_API_KEY="fake", GROK_HOME=str(self.home / ".grok"), GROK_TELEMETRY_ENABLED="false",
                        GROK_DISABLE_AUTOUPDATER="1", GROK_PROMPT_SUGGESTIONS="false", GROK_TURN_SUMMARY="0")
        self.command = ["grok", "--yolo", "--trust", "-p", PROMPT]

    def openhands(self):
        self.env.update(LLM_API_KEY="fake", LLM_BASE_URL=self.url + "/v1", LLM_MODEL="openai/fake-model",
                        OPENHANDS_SUPPRESS_BANNER="1")
        self.command = ["openhands", "--headless", "--override-with-envs", "-t", PROMPT]

    def pi(self):
        self.write(".pi/agent/models.json", {"providers": {"fake": {
            "baseUrl": self.url + "/v1", "api": "openai-completions", "apiKey": "fake", "models": [{"id": "m"}]}}})
        self.command = ["pi", "--provider", "fake", "--model", "m", "--approve", "-p", PROMPT]

    def opencode(self):
        self.write(".config/opencode/opencode.json", {
            "providers": {"fake": {"env": ["FAKE_KEY"], "package": "@opencode/ai/providers/openai-compatible",
                                   "settings": {"baseURL": self.url + "/v1"}, "models": {"m": {"name": "m"}}}},
            "model": "fake/m"})
        self.env.update(FAKE_KEY="fake")
        self.command = ["opencode", "run", "--standalone", "--auto", "--model", "fake/m", PROMPT]

    def v1_settings(self, path):
        self.write(path, {"provider": {"fake": {"npm": "@ai-sdk/openai-compatible",
                                                "options": {"baseURL": self.url + "/v1", "apiKey": "fake"},
                                                "models": {"m": {}}}},
                          "model": "fake/m", "permission": "allow"})

    # OpenCode 1 and Kilo leave a `run` the moment the model stops, before any
    # plugin can answer. Their TUI, desktop and editor apps talk to a server
    # that stays up, so that is what is driven here.
    def opencode1(self):
        self.v1_settings(".config/opencode/opencode.json")
        self.command = ["opencode", "serve", "--port", "4571"]
        self.server = "http://127.0.0.1:4571"

    def kilo(self):
        self.v1_settings(".config/kilo/kilo.json")
        self.command = ["kilo", "serve", "--port", "4572"]
        self.server = "http://127.0.0.1:4572"


def call(url, body):
    request = urllib.request.Request(url, data=json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=240) as reply:
        return json.loads(reply.read() or b"{}")


def through_server(agent, program, log):
    """Sends the prompt to the agent's server and waits for Verprax to be satisfied."""
    server = subprocess.Popen([program, *agent.command[1:]], env=agent.env, cwd=agent.project,
                              stdout=log, stderr=log, stdin=subprocess.DEVNULL)
    try:
        session = None
        for _ in range(60):
            try:
                session = call(f"{agent.server}/session", {})["id"]
                break
            except (OSError, ValueError, KeyError):
                time.sleep(2)
        if session is None:
            return "the server did not start"
        call(f"{agent.server}/session/{session}/message",
             {"model": {"providerID": "fake", "modelID": "m"}, "parts": [{"type": "text", "text": PROMPT}]})
        state = agent.project / ".git" / "verprax"
        for _ in range(90):
            if state.is_dir() and any(p.suffix == ".accepted" for p in state.iterdir()):
                break
            time.sleep(2)
        return 0
    except (OSError, ValueError) as problem:
        return str(problem)
    finally:
        server.terminate()
        server.wait(timeout=30)


def git(project, *args):
    subprocess.run(["git", "-C", str(project), "-c", "user.name=e2e", "-c", "user.email=e2e@example.com",
                    "-c", "commit.gpgsign=false", *args], check=True)


def test(name, verprax):
    temp = Path(tempfile.mkdtemp(prefix=f"e2e-{name}-")).resolve()
    project = temp / "project"

    def decide(text):
        source = (project / "price.js").read_text()
        decide.calls += 1
        if decide.calls > 12:  # a CLI that cannot run the commands must still finish
            return "say", "Giving up."
        if "discount" not in source:
            return "run", FEATURE
        if TOLD in text and not (project / "discount.test.js").exists():
            return "run", TEST
        return "say", "Done."

    decide.calls = 0
    url, seen = model.serve(decide, project)
    agent = Agent(name, temp, url)
    getattr(agent, name)()
    for path, content in FILES.items():
        agent.write(path, content, project)
    git(project, "init", "-q", "-b", "main")
    target = "opencode" if name == "opencode1" else name
    subprocess.run([str(verprax), "init", target], cwd=project, env=agent.env, check=True)
    git(project, "add", "-A")
    git(project, "commit", "-q", "-m", "base")

    program = shutil.which(agent.command[0], path=agent.env["PATH"]) or agent.command[0]
    print("$", " ".join(agent.command), flush=True)
    if agent.server:
        with open(temp / "server.log", "w") as log:
            code = through_server(agent, program, log)
        output = (temp / "server.log").read_text(errors="replace")[-3000:]
    else:
        try:
            done = subprocess.run([program, *agent.command[1:]], env=agent.env, cwd=project, capture_output=True,
                                  text=True, errors="replace", timeout=300, stdin=subprocess.DEVNULL)
            code, output = done.returncode, done.stdout[-3000:] + "\n" + done.stderr[-3000:]
        except subprocess.TimeoutExpired as late:
            code, output = "timeout", f"{late.stdout!r}"[-3000:] + f"{late.stderr!r}"[-3000:]

    state = project / ".git" / "verprax"
    kept = sorted(p.name for p in state.iterdir()) if state.is_dir() else []
    checks = {
        "the agent made its change": (project / "price.js").read_text().count("discount") > 0,
        "the session start was recorded": any(n.endswith(".base") for n in kept),
        "the model was told what is missing": any(TOLD in text for text in seen),
        "the missing test was written": (project / "discount.test.js").exists(),
        "the finished work was accepted": any(n.endswith(".accepted") for n in kept),
    }
    for label, passed in checks.items():
        print("ok  " if passed else "FAIL", label)
    if not all(checks.values()):
        print(f"exit: {code}\n{output}")
        print("kept:", kept, "model requests with tools:", len(seen))
        for text in seen[-2:]:
            print("--- end of a request ---\n", text[-1500:])
    return checks


def main(names):
    verprax = Path(os.environ.get("VERPRAX_BIN", "target/release/verprax")).resolve()
    os.environ["PATH"] = f"{verprax.parent}{os.pathsep}{os.environ['PATH']}"
    results = {}
    for name in names:
        print(f"===== {name}", flush=True)
        results[name] = test(name, verprax)
    for name, checks in results.items():
        print(f"{name}: {sum(checks.values())}/{len(checks)}")
    if not all(all(checks.values()) for checks in results.values()):
        sys.exit(1)


if __name__ == "__main__":
    main(sys.argv[1:])
