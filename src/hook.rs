//! Agent hooks, for Claude Code and Kiro.
//!
//! `--mark` runs when a session starts and records where it started, so that
//! work the agent commits or pushes is still checked. `--hook` runs when the
//! agent is about to stop. It answers with a JSON decision on stdout, which both
//! tools understand, and sends the agent back at most `ROUNDS` times in a row.

use crate::git::Repo;
use crate::report::quote;
use std::fs;
use std::path::{Path, PathBuf};

const ROUNDS: u32 = 3;
/// Session notes kept before the oldest are removed.
const KEPT: usize = 100;

/// The string value of a top-level key, without a full JSON parser.
pub fn string_field(json: &str, key: &str) -> Option<String> {
    let after = &json[json.find(&format!("\"{key}\""))? + key.len() + 2..];
    let after = after.trim_start().strip_prefix(':')?.trim_start();
    let value = after.strip_prefix('"')?;
    Some(value[..value.find('"')?].to_string())
}

/// True when the agent is already continuing because a stop hook asked it to.
fn already_continued(json: &str) -> bool {
    let compact: String = json.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("\"stop_hook_active\":true")
}

/// A session id that is safe to use as a file name; the input is untrusted.
fn session(payload: &str) -> String {
    let id: String = string_field(payload, "session_id")
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(80)
        .collect();
    if id.is_empty() { "default".into() } else { id }
}

fn prune(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(KEPT);
    for (_, path) in files.into_iter().take(extra) {
        let _ = fs::remove_file(path);
    }
}

/// `--mark`: remember the commit this session started from. The first mark of a
/// session stays, since tools report a session start again after compaction.
pub fn mark(dir: &Path, payload: &str) -> Result<(), String> {
    let repo = Repo::discover(dir)?;
    let folder = repo.git_path("verprax")?;
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let file = folder.join(format!("{}.base", session(payload)));
    if !file.exists() {
        let commit = repo.commit("HEAD").unwrap_or_else(|| "empty".into());
        fs::write(&file, commit).map_err(|e| e.to_string())?;
    }
    prune(&folder);
    Ok(())
}

/// What the hook knows about one session.
#[derive(Debug)]
pub struct Session {
    folder: PathBuf,
    id: String,
    continued: bool,
}

/// What was last sent back: the state judged and how often in a row.
#[derive(Debug, Default)]
struct Blocked {
    rounds: u32,
    state: String,
}

impl Session {
    pub fn new(folder: PathBuf, payload: &str) -> Self {
        Self {
            folder,
            id: session(payload),
            continued: already_continued(payload),
        }
    }

    fn file(&self, kind: &str) -> PathBuf {
        self.folder.join(format!("{}.{kind}", self.id))
    }

    /// Where the session started, if `--mark` ran.
    pub fn since(dir: &Path, payload: &str) -> Option<String> {
        let folder = Repo::discover(dir).ok()?.git_path("verprax").ok()?;
        let text = fs::read_to_string(folder.join(format!("{}.base", session(payload)))).ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    fn blocked(&self) -> Blocked {
        let text = fs::read_to_string(self.file("blocked")).unwrap_or_default();
        let (rounds, state) = text.split_once('\n').unwrap_or(("0", ""));
        Blocked {
            rounds: rounds.parse().unwrap_or(0),
            state: state.to_string(),
        }
    }

    fn remember(&self, kind: &str, content: &str) -> bool {
        fs::create_dir_all(&self.folder).is_ok() && fs::write(self.file(kind), content).is_ok()
    }

    /// `Some(reason)` when this state needs no new check.
    pub fn settled(&self, state: &str) -> Option<&'static str> {
        if fs::read_to_string(self.file("accepted")).is_ok_and(|s| s == state) {
            return Some("already accepted");
        }
        let blocked = self.blocked();
        if !blocked.state.is_empty() && blocked.state == state {
            return Some("nothing changed since the last check");
        }
        None
    }

    pub fn accept(&self, state: &str) {
        self.remember("accepted", state);
        let _ = fs::remove_file(self.file("blocked"));
    }

    /// Records that the agent is being sent back. `false` means let it stop:
    /// it has had its rounds, or nothing could be recorded to count them.
    pub fn send_back(&self, state: &str) -> bool {
        let blocked = self.blocked();
        let rounds = blocked.rounds + 1;
        if rounds > ROUNDS {
            // Stay quiet about this state, and start counting again after it.
            self.remember("blocked", &format!("0\n{state}"));
            return false;
        }
        // Without a record the only safe guard is the tool's own flag.
        self.remember("blocked", &format!("{rounds}\n{state}")) || !self.continued
    }
}

/// The answer that sends the agent back to work, in the form Claude Code and
/// Kiro both accept.
pub fn decision(reason: &str) -> String {
    format!("{{\"decision\":\"block\",\"reason\":{}}}\n", quote(reason))
}

const CLAUDE: &str = r#"{
  "hooks": {
    "SessionStart": [
      { "hooks": [ { "type": "command", "command": "verprax --mark" } ] }
    ],
    "Stop": [
      { "hooks": [ { "type": "command", "command": "verprax --hook", "timeout": 600 } ] }
    ]
  }
}
"#;

const KIRO: &str = r#"{
  "version": "v1",
  "hooks": [
    {
      "name": "verprax-mark",
      "trigger": "SessionStart",
      "action": { "type": "command", "command": "verprax --mark" },
      "timeout": 30
    },
    {
      "name": "verprax-proof",
      "trigger": "Stop",
      "action": { "type": "command", "command": "verprax --hook" },
      "timeout": 600
    }
  ]
}
"#;

/// `verprax init <tool>`: writes the hook file, never over an existing one.
pub fn init(dir: &Path, tool: &str) -> Result<String, String> {
    let repo = Repo::discover(dir)?;
    let (name, content) = match tool {
        "claude" => (".claude/settings.json", CLAUDE),
        "kiro" => (".kiro/hooks/verprax.json", KIRO),
        other => return Err(format!("unknown tool `{other}`; use `claude` or `kiro`")),
    };
    let path = repo.root.join(name);
    if let Ok(existing) = fs::read_to_string(&path) {
        return Ok(if existing.contains("verprax --hook") {
            format!("Verprax is already set up in {name}.\n")
        } else {
            format!("{name} exists, so it was left alone. Add this to it:\n\n{content}")
        });
    }
    let fail = |e: std::io::Error| format!("cannot write {name}: {e}");
    fs::create_dir_all(path.parent().unwrap_or(&repo.root)).map_err(fail)?;
    fs::write(&path, content).map_err(fail)?;
    Ok(format!(
        "Wrote {name}. Start a new {} session here; it now has to satisfy Verprax before it stops.\n",
        if tool == "kiro" {
            "Kiro"
        } else {
            "Claude Code"
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hook_payloads() {
        let p = r#"{ "hook_event_name": "Stop", "session_id" : "ab-1", "stop_hook_active": true }"#;
        assert_eq!(session(p), "ab-1");
        assert!(already_continued(p));
        assert_eq!(session(r#"{"session_id":"../../etc"}"#), "etc");
        assert_eq!(session("not json"), "default");
    }

    #[test]
    fn sends_an_agent_back_a_limited_number_of_times() {
        let temp = crate::sandbox::TempDir::new().unwrap();
        let s = Session::new(temp.0.join("v"), "{}");
        assert_eq!(s.settled("a"), None);
        assert!(s.send_back("a"));
        assert!(s.settled("a").is_some(), "unchanged work is not rechecked");
        assert!(s.send_back("b") && s.send_back("c"));
        assert!(!s.send_back("d"), "three rounds, then it may stop");
        assert!(s.send_back("e"), "and new work is checked again");
        s.accept("f");
        assert_eq!(s.settled("f"), Some("already accepted"));
    }

    #[test]
    fn the_decision_is_valid_json() {
        assert_eq!(
            decision("fix \"x\"\n"),
            "{\"decision\":\"block\",\"reason\":\"fix \\\"x\\\"\\n\"}\n"
        );
    }
}
