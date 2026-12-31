//! The agent tools Verprax plugs into: the files each one reads, what it sends
//! a hook, and the answer it understands.

use crate::json::{self, Value};
use crate::report::quote;
use std::path::PathBuf;

/// How a tool is told to keep working.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// `{"decision":"block"}`, as Claude Code reads it. Most tools copy it.
    Block,
    /// `{"decision":"deny"}`: Gemini CLI.
    Deny,
    /// `deny` with exit code 2: OpenHands.
    DenyAndFail,
    /// `{"decision":"continue"}`: Antigravity.
    Continue,
    /// `{"followup_message"}`: Cursor.
    FollowUp,
}

#[derive(Debug)]
pub struct File {
    /// Inside the repository, or inside the home folder for a `user` tool.
    pub path: &'static str,
    pub content: &'static str,
}

#[derive(Debug)]
pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub reply: Reply,
    pub files: &'static [File],
    /// The tool only reads hooks from the home folder.
    pub user: bool,
    /// What the person still has to do, or should know.
    pub note: &'static str,
    /// Programs on `PATH` that show the tool is in use.
    pub programs: &'static [&'static str],
    /// Folders, in the repository or the home folder, that show the same.
    pub folders: &'static [&'static str],
}

/// The git hook `init git` writes.
pub const PRE_PUSH: &str = r#"#!/bin/sh
# verprax: nothing leaves this machine unproven. Written by `verprax init git`.
# Skip it once with `git push --no-verify`.
if ! command -v verprax >/dev/null 2>&1; then
  echo "verprax is not installed, so this push was not checked" >&2
  exit 0
fi
result=0
while read -r local_ref local_sha remote_ref remote_sha; do
  case "$remote_ref" in refs/tags/*) continue ;; esac
  case "$local_sha" in *[!0]*) ;; *) continue ;; esac
  base=
  case "$remote_sha" in
    *[!0]*) git cat-file -e "$remote_sha^{commit}" 2>/dev/null && base="--base $remote_sha" ;;
  esac
  if [ -z "$base" ]; then
    # A new branch: everything that no remote has yet.
    oldest=$(git rev-list --reverse --topo-order "$local_sha" --not --remotes | head -n 1)
    [ -n "$oldest" ] || continue
    git rev-parse -q --verify "$oldest~1" >/dev/null && base="--base $oldest~1"
  fi
  status=0
  # shellcheck disable=SC2086
  verprax --head "$local_sha" $base </dev/null || status=$?
  case $status in
    0) ;;
    4 | 64) echo "verprax could not judge this push; letting it through" >&2 ;;
    *) result=$status ;;
  esac
done
exit $result
"#;

/// The Claude Code hook layout, which many tools share.
macro_rules! claude_shape {
    ($args:literal) => {
        concat!(
            r#"{
  "hooks": {
    "SessionStart": [
      { "hooks": [ { "type": "command", "command": "verprax --mark"#,
            $args,
            r#"" } ] }
    ],
    "Stop": [
      { "hooks": [ { "type": "command", "command": "verprax --hook"#,
            $args,
            r#"", "timeout": 600 } ] }
    ]
  }
}
"#
        )
    };
}

const GEMINI: &str = r#"{
  "hooks": {
    "SessionStart": [
      { "hooks": [ { "type": "command", "command": "verprax --mark --for gemini", "timeout": 30000 } ] }
    ],
    "AfterAgent": [
      { "hooks": [ { "type": "command", "command": "verprax --hook --for gemini", "timeout": 600000 } ] }
    ]
  }
}
"#;

const ANTIGRAVITY: &str = r#"{
  "verprax": {
    "PreInvocation": [
      { "type": "command", "command": "verprax --mark --for antigravity", "timeout": 30 }
    ],
    "Stop": [
      { "type": "command", "command": "verprax --hook --for antigravity", "timeout": 600 }
    ]
  }
}
"#;

const COPILOT: &str = r#"{
  "version": 1,
  "hooks": {
    "sessionStart": [
      {
        "type": "command",
        "bash": "verprax --mark --for copilot",
        "powershell": "verprax --mark --for copilot",
        "timeoutSec": 30
      }
    ],
    "agentStop": [
      {
        "type": "command",
        "bash": "verprax --hook --for copilot",
        "powershell": "verprax --hook --for copilot",
        "timeoutSec": 600
      }
    ]
  }
}
"#;

const CURSOR: &str = r#"{
  "version": 1,
  "hooks": {
    "sessionStart": [ { "command": "verprax --mark --for cursor" } ],
    "stop": [ { "command": "verprax --hook --for cursor", "timeout": 600 } ]
  }
}
"#;

const KIRO: &str = r#"{
  "version": "v1",
  "hooks": [
    {
      "name": "verprax-mark",
      "trigger": "SessionStart",
      "action": { "type": "command", "command": "verprax --mark --for kiro" },
      "timeout": 30
    },
    {
      "name": "verprax-proof",
      "trigger": "Stop",
      "action": { "type": "command", "command": "verprax --hook --for kiro" },
      "timeout": 600
    }
  ]
}
"#;

const DEVIN: &str = r#"{
  "SessionStart": [
    { "hooks": [ { "type": "command", "command": "verprax --mark --for devin" } ] }
  ],
  "Stop": [
    { "hooks": [ { "type": "command", "command": "verprax --hook --for devin", "timeout": 600 } ] }
  ]
}
"#;

const GOOSE_MANIFEST: &str = concat!(
    "{\n  \"name\": \"verprax\",\n  \"version\": \"",
    env!("CARGO_PKG_VERSION"),
    "\",\n  \"description\": \"Breaks your change on purpose to see whether your tests notice\"\n}\n"
);

const OPENCODE: &str = include_str!("plugins/opencode.js");
const PI: &str = include_str!("plugins/pi.js");
const AMP: &str = include_str!("plugins/amp.ts");

/// Every tool with a hook or plugin that can hold the agent.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "claude",
        title: "Claude Code",
        reply: Reply::Block,
        files: &[File {
            path: ".claude/settings.json",
            content: claude_shape!(""),
        }],
        user: false,
        note: "",
        programs: &["claude"],
        folders: &[".claude"],
    },
    Tool {
        name: "codex",
        title: "Codex CLI",
        reply: Reply::Block,
        files: &[File {
            path: ".codex/hooks.json",
            content: claude_shape!(" --for codex"),
        }],
        user: false,
        note: "Trust the project, then approve the hook with /hooks.",
        programs: &["codex"],
        folders: &[".codex"],
    },
    Tool {
        name: "gemini",
        title: "Gemini CLI",
        reply: Reply::Deny,
        files: &[File {
            path: ".gemini/settings.json",
            content: GEMINI,
        }],
        user: false,
        note: "Trust the folder when Gemini CLI asks.",
        programs: &["gemini"],
        folders: &[".gemini/settings.json"],
    },
    Tool {
        name: "copilot",
        title: "GitHub Copilot CLI",
        reply: Reply::Block,
        files: &[File {
            path: ".github/hooks/verprax.json",
            content: COPILOT,
        }],
        user: false,
        note: "Trust the folder when Copilot asks.",
        programs: &["copilot"],
        folders: &[".copilot"],
    },
    Tool {
        name: "cursor",
        title: "Cursor",
        reply: Reply::FollowUp,
        files: &[File {
            path: ".cursor/hooks.json",
            content: CURSOR,
        }],
        user: false,
        note: "Print mode (cursor-agent -p) does not run stop hooks; add `verprax init git` for that.",
        programs: &["cursor", "cursor-agent"],
        folders: &[".cursor"],
    },
    Tool {
        name: "kiro",
        title: "Kiro",
        reply: Reply::Block,
        files: &[File {
            path: ".kiro/hooks/verprax.json",
            content: KIRO,
        }],
        user: false,
        note: "Trust the workspace when Kiro asks. Kiro runs stop hooks once per request.",
        programs: &["kiro", "kiro-cli"],
        folders: &[".kiro"],
    },
    Tool {
        name: "antigravity",
        title: "Antigravity",
        reply: Reply::Continue,
        files: &[File {
            path: ".agents/hooks.json",
            content: ANTIGRAVITY,
        }],
        user: false,
        note: "Trust the workspace when asked.",
        programs: &["agy", "antigravity"],
        folders: &[".gemini/antigravity-cli", ".antigravity"],
    },
    Tool {
        name: "qwen",
        title: "Qwen Code",
        reply: Reply::Block,
        files: &[File {
            path: ".qwen/settings.json",
            content: claude_shape!(" --for qwen"),
        }],
        user: false,
        note: "Qwen Code runs project hooks only in trusted folders (security.folderTrust).",
        programs: &["qwen"],
        folders: &[".qwen"],
    },
    Tool {
        name: "grok",
        title: "Grok Build",
        reply: Reply::Block,
        files: &[File {
            path: ".grok/hooks/verprax.json",
            content: claude_shape!(" --for grok"),
        }],
        user: false,
        note: "Run /hooks-trust once in Grok.",
        programs: &["grok"],
        folders: &[".grok"],
    },
    Tool {
        name: "goose",
        title: "Goose",
        reply: Reply::Block,
        files: &[
            File {
                path: ".agents/plugins/verprax/plugin.json",
                content: GOOSE_MANIFEST,
            },
            File {
                path: ".agents/plugins/verprax/hooks/hooks.json",
                content: claude_shape!(" --for goose"),
            },
        ],
        user: false,
        note: "Start Goose from the top of the repository.",
        programs: &[],
        folders: &[".goose", ".config/goose"],
    },
    Tool {
        name: "openhands",
        title: "OpenHands",
        reply: Reply::DenyAndFail,
        files: &[File {
            path: ".openhands/hooks.json",
            content: claude_shape!(" --for openhands"),
        }],
        user: false,
        note: "A project hooks file replaces the one in ~/.openhands.",
        programs: &["openhands"],
        folders: &[".openhands"],
    },
    Tool {
        name: "droid",
        title: "Factory Droid",
        reply: Reply::Block,
        files: &[File {
            path: ".factory/hooks.json",
            content: claude_shape!(" --for droid"),
        }],
        user: false,
        note: "",
        programs: &[],
        folders: &[".factory"],
    },
    Tool {
        name: "devin",
        title: "Devin",
        reply: Reply::Block,
        files: &[File {
            path: ".devin/hooks.v1.json",
            content: DEVIN,
        }],
        user: false,
        note: "",
        programs: &["devin"],
        folders: &[".devin"],
    },
    Tool {
        name: "junie",
        title: "Junie",
        reply: Reply::Block,
        files: &[File {
            path: ".junie/config.json",
            content: claude_shape!(" --for junie"),
        }],
        user: true,
        note: "Set up for your user, so it applies to every project you open.",
        programs: &["junie"],
        folders: &[".junie"],
    },
    Tool {
        name: "opencode",
        title: "OpenCode",
        reply: Reply::Block,
        files: &[File {
            path: ".opencode/plugins/verprax.js",
            content: OPENCODE,
        }],
        user: false,
        note: "OpenCode 1 leaves `opencode run` before a plugin can answer; its apps and OpenCode 2 do not.",
        programs: &["opencode"],
        folders: &[".opencode", ".config/opencode"],
    },
    Tool {
        name: "kilo",
        title: "Kilo Code",
        reply: Reply::Block,
        files: &[File {
            path: ".kilo/plugin/verprax.js",
            content: OPENCODE,
        }],
        user: false,
        note: "`kilo run` leaves before a plugin can answer; the Kilo apps do not.",
        programs: &["kilo", "kilocode"],
        folders: &[".kilo", ".kilocode", ".config/kilo"],
    },
    Tool {
        name: "pi",
        title: "Pi",
        reply: Reply::Block,
        files: &[File {
            path: ".pi/extensions/verprax.js",
            content: PI,
        }],
        user: false,
        note: "Approve the project when Pi asks.",
        programs: &[],
        folders: &[".pi"],
    },
    Tool {
        name: "amp",
        title: "Amp",
        reply: Reply::Block,
        files: &[File {
            path: ".amp/plugins/verprax.ts",
            content: AMP,
        }],
        user: false,
        note: "",
        programs: &[],
        folders: &[".amp", ".config/amp"],
    },
];

pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// Whether this is a file that can wire Verprax into a tool.
pub fn is_hook_file(path: &str) -> bool {
    TOOLS.iter().flat_map(|t| t.files).any(|f| f.path == path)
        || [".factory/settings.json", ".claude/settings.local.json"].contains(&path)
}

/// Where a settings entry runs `verprax`.
fn runs_verprax(value: &Value) -> bool {
    match value {
        Value::Object(entries) => entries.iter().any(|(key, v)| {
            ["command", "bash", "powershell"].contains(&key.as_str())
                && v.text().is_some_and(|s| s.contains("verprax"))
                || runs_verprax(v)
        }),
        Value::Array(items) => items.iter().any(runs_verprax),
        _ => false,
    }
}

/// The parts of a list entry that concern Verprax, with keys in a fixed order,
/// so that reformatting a file or editing a neighbour changes nothing.
fn essence(value: &Value) -> Value {
    match value {
        Value::Object(entries) => {
            let mut kept: Vec<_> = entries
                .iter()
                .map(|(k, v)| (k.clone(), essence(v)))
                .collect();
            kept.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(kept)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .filter(|i| runs_verprax(i))
                .map(essence)
                .collect(),
        ),
        other => other.clone(),
    }
}

fn entries(value: &Value, at: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(members) => {
            for (key, v) in members {
                entries(v, &format!("{at}.{key}"), found);
            }
        }
        Value::Array(items) => {
            for item in items.iter().filter(|i| runs_verprax(i)) {
                found.push(format!("{at} {}", essence(item).pretty()));
            }
        }
        _ => {}
    }
}

/// Every way a hook file calls Verprax: in a settings file, the event it is
/// filed under with the whole entry; a plugin, all of it.
pub fn hook_calls(path: &str, content: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(content).replace('\r', "");
    if !text.contains("verprax") || !text.contains("--hook") {
        return Vec::new();
    }
    if !path.ends_with(".json") {
        return vec![text];
    }
    let mut found = Vec::new();
    match json::parse(&text) {
        Some(value) => entries(&value, "", &mut found),
        // Comments, say: compare the lines that make the call.
        None => found.extend(
            text.lines()
                .filter(|l| l.contains("verprax") && l.contains("--hook"))
                .map(|l| l.trim().to_string()),
        ),
    }
    found.retain(|entry| entry.contains("--hook"));
    found
}

/// Whether two texts differ only in how their lines end.
pub fn same_text(a: &[u8], b: &[u8]) -> bool {
    let plain = |t: &[u8]| {
        t.iter()
            .copied()
            .filter(|&c| c != b'\r')
            .collect::<Vec<u8>>()
    };
    plain(a) == plain(b)
}

/// A file as `init` writes it: not part of anyone's change. A settings file
/// that existed before is always looked at, or a command could be quietly put
/// back to the default.
pub fn is_ours(path: &str, old: &[u8], new: &[u8]) -> bool {
    if path == ".husky/pre-push" {
        return old.is_empty() && same_text(PRE_PUSH.as_bytes(), new);
    }
    TOOLS
        .iter()
        .filter(|t| !t.user)
        .flat_map(|t| t.files)
        .any(|f| f.path == path && same_text(f.content.as_bytes(), new))
        && (old.is_empty() || !path.ends_with(".json"))
}

impl Tool {
    /// The answer that sends the agent back to work.
    pub fn send_back(&self, reason: &str) -> (String, u8) {
        // Kiro does not run a stop hook again on the turn that the hook started.
        let again = if self.name == "kiro" {
            "Kiro asks this only once per request. When you have done that, run `verprax` \
             in the repository and repeat until it ends in PROVEN.\n"
        } else {
            ""
        };
        let reason = quote(&format!("{reason}{again}"));
        let answer =
            |decision: &str| format!("{{\"decision\":\"{decision}\",\"reason\":{reason}}}\n");
        match self.reply {
            Reply::Block => (answer("block"), 0),
            Reply::Deny => (answer("deny"), 0),
            Reply::DenyAndFail => (answer("deny"), 2),
            Reply::Continue => (answer("continue"), 0),
            Reply::FollowUp => (format!("{{\"followup_message\":{reason}}}\n"), 0),
        }
    }

    /// What to print when there is nothing to say.
    pub fn quiet(&self) -> &'static str {
        match self.reply {
            Reply::Deny | Reply::Continue | Reply::FollowUp => "{}\n",
            Reply::Block | Reply::DenyAndFail => "",
        }
    }
}

/// What a tool wrote to a hook's stdin. It is data from outside: nothing in it
/// is trusted beyond naming a session and a folder.
#[derive(Debug)]
pub struct Payload(Value);

impl Payload {
    pub fn new(text: &str) -> Self {
        Self(json::parse(text).unwrap_or(Value::Null))
    }

    fn text(&self, keys: &[&str]) -> Option<&str> {
        keys.iter()
            .filter_map(|k| self.0.get(k).and_then(Value::text))
            .find(|s| !s.is_empty())
    }

    /// The session id, made safe to use as a file name.
    pub fn session(&self) -> String {
        let id: String = self
            .text(&[
                "session_id",
                "sessionId",
                "conversation_id",
                "conversationId",
            ])
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(80)
            .collect();
        if id.is_empty() { "default".into() } else { id }
    }

    /// The agent is already working because a hook sent it back.
    pub fn continued(&self) -> bool {
        ["stop_hook_active", "stopHookActive", "continuationActive"]
            .iter()
            .any(|k| self.0.get(k) == Some(&Value::Bool(true)))
            || matches!(self.0.get("loop_count"), Some(Value::Number(n)) if n != "0")
    }

    /// The project folder, for tools that start their hooks somewhere else.
    pub fn workspace(&self) -> Option<PathBuf> {
        let listed = ["workspace_roots", "workspacePaths"]
            .iter()
            .filter_map(|k| self.0.get(k)?.first()?.text())
            .next();
        self.text(&["cwd", "working_dir", "project_path"])
            .or(listed)
            .map(PathBuf::from)
    }

    /// The turn ended because someone stopped it or it failed, so there is no
    /// finished work to judge.
    pub fn cut_short(&self, tool: &Tool) -> bool {
        matches!(self.text(&["status"]), Some("aborted" | "error"))
            || tool.name == "grok" && self.text(&["reason"]).is_some_and(|r| r != "end_turn")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hook_file_is_valid_and_calls_the_hook() {
        for tool in TOOLS {
            for file in tool.files {
                if file.path.ends_with(".json") && !file.path.ends_with("plugin.json") {
                    assert!(json::parse(file.content).is_some(), "{}", file.path);
                }
                if !file.path.ends_with("plugin.json") {
                    assert!(file.content.contains("--hook"), "{}", file.path);
                    assert!(file.content.contains("--mark"), "{}", file.path);
                }
            }
        }
    }

    #[test]
    fn knows_its_own_files_whatever_the_line_endings() {
        let path = ".opencode/plugins/verprax.js";
        let crlf = OPENCODE.replace('\n', "\r\n");
        assert!(is_ours(path, b"", crlf.as_bytes()));
        assert!(!is_ours(
            path,
            b"",
            format!("{OPENCODE}evil()\n").as_bytes()
        ));
        assert!(!is_ours("src/opencode.js", b"", OPENCODE.as_bytes()));
        let claude = tool("claude").unwrap().files[0].content.as_bytes();
        assert!(is_ours(".claude/settings.json", b"", claude));
        assert!(!is_ours(".claude/settings.json", b"{}", claude));
    }

    #[test]
    fn finds_the_calls_in_a_hook_file() {
        let path = ".claude/settings.json";
        let calls = |text: &str| hook_calls(path, text.as_bytes());
        let base = calls(tool("claude").unwrap().files[0].content);
        assert_eq!(base.len(), 1);
        let same = r#"{"hooks":{"Stop":[{"hooks":[{"timeout":600,"command":"verprax --hook",
            "type":"command"},{"type":"command","command":"mine"}]}]},"x":1}"#;
        assert_eq!(calls(same), base, "order and neighbours do not matter");
        for weaker in [
            same.replace("600", "1"),
            same.replace("\"Stop\"", "\"Off\""),
            same.replace("verprax --hook", "true || verprax --hook"),
        ] {
            assert_ne!(calls(&weaker), base, "{weaker}");
        }
        assert!(calls(r#"{"permissions":{"allow":["Bash(verprax --hook)"]}}"#).is_empty());
    }

    #[test]
    fn names_are_unique_and_known_to_the_hook() {
        for tool in TOOLS {
            assert_eq!(TOOLS.iter().filter(|t| t.name == tool.name).count(), 1);
        }
        assert!(tool("cursor").is_some() && tool("nope").is_none());
    }

    #[test]
    fn each_tool_is_answered_in_its_own_words() {
        let answer = |name: &str| tool(name).unwrap().send_back("x\n");
        assert_eq!(
            answer("claude"),
            ("{\"decision\":\"block\",\"reason\":\"x\\n\"}\n".into(), 0)
        );
        assert_eq!(
            answer("gemini").0,
            "{\"decision\":\"deny\",\"reason\":\"x\\n\"}\n"
        );
        assert_eq!(answer("openhands").1, 2);
        assert!(answer("kiro").0.contains("run `verprax`"));
        assert_eq!(
            answer("antigravity").0,
            "{\"decision\":\"continue\",\"reason\":\"x\\n\"}\n"
        );
        assert_eq!(answer("cursor").0, "{\"followup_message\":\"x\\n\"}\n");
        assert_eq!(tool("cursor").unwrap().quiet(), "{}\n");
        assert_eq!(tool("claude").unwrap().quiet(), "");
    }

    #[test]
    fn reads_what_the_tools_send() {
        let claude = Payload::new(
            r#"{ "session_id" : "ab-1", "stop_hook_active": true, "cwd": "C:\\work" }"#,
        );
        assert_eq!(claude.session(), "ab-1");
        assert!(claude.continued());
        assert_eq!(claude.workspace(), Some(PathBuf::from("C:\\work")));
        let cursor = Payload::new(
            r#"{"conversation_id":"c2","workspace_roots":["/w"],"loop_count":0,"status":"aborted"}"#,
        );
        assert_eq!(cursor.session(), "c2");
        assert!(!cursor.continued());
        assert_eq!(cursor.workspace(), Some(PathBuf::from("/w")));
        assert!(cursor.cut_short(tool("cursor").unwrap()));
        let grok = Payload::new(r#"{"sessionId":"g","reason":"shutdown"}"#);
        assert!(grok.cut_short(tool("grok").unwrap()));
        assert!(!grok.cut_short(tool("claude").unwrap()));
        assert_eq!(
            Payload::new(r#"{"session_id":"../../etc"}"#).session(),
            "etc"
        );
        // A value inside a message must not be taken for the field.
        let quoted = Payload::new(r#"{"message":"\"session_id\":\"no\"","session_id":"yes"}"#);
        assert_eq!(quoted.session(), "yes");
        assert_eq!(Payload::new("not json").session(), "default");
    }
}
