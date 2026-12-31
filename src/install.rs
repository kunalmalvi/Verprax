//! `verprax init`: writes what each tool needs in order to run Verprax. It adds
//! to files that exist, and prints the lines instead where it cannot do so
//! without risking what is there.

use crate::detect;
use crate::git::Repo;
use crate::harness::{self, TOOLS, Tool};
use crate::json::{self, Value};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const PRE_PUSH: &str = r#"#!/bin/sh
# verprax: nothing leaves this machine unproven. Written by `verprax init git`.
# Skip it once with `git push --no-verify`.
if ! command -v verprax >/dev/null 2>&1; then
  echo "verprax is not installed, so this push was not checked" >&2
  exit 0
fi
result=0
while read -r local_ref local_sha remote_ref remote_sha; do
  case "$local_ref" in refs/tags/*) continue ;; esac
  case "$local_sha" in *[!0]*) ;; *) continue ;; esac
  base=
  case "$remote_sha" in
    *[!0]*) git cat-file -e "$remote_sha^{commit}" 2>/dev/null && base="--base $remote_sha" ;;
  esac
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

const WORKFLOW: &str = concat!(
    r#"# Written by `verprax init ci`. Put the steps your tests need before Verprax.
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
          fetch-depth: 0
      - uses: kunalmalvi/Verprax@v"#,
    env!("CARGO_PKG_VERSION"),
    "\n"
);

const AGENTS_MARK: &str = "<!-- verprax -->";
const AGENTS: &str = "\
<!-- verprax -->
## Before you say a change is done

Run `verprax` at the top of the repository. It breaks your change on purpose to
see whether the tests notice, and lists what is missing. Do what it lists and run
it again until it exits with code 0. Never skip, weaken or delete a test to get
past it.
<!-- /verprax -->
";

const AIDER: &str = "\
# verprax: aider runs it after each edit and reads what it says.
test-cmd: verprax
auto-test: true
";

/// Ways in that do not depend on the tool.
const BACKSTOPS: &[(&str, &str, &str)] = &[
    ("git", "pre-push hook", "stops an unproven push"),
    ("ci", "GitHub Actions", "checks every pull request"),
    ("agents", "AGENTS.md", "tells the agent to run it"),
    ("aider", ".aider.conf.yml", "runs it after every edit"),
];

/// Tools with no hook that can hold them; they are told through `AGENTS.md`.
const TOLD: &[(&str, &str)] = &[
    (
        "cline",
        "Cline stops a plugin hook after 3 seconds, too short to run tests",
    ),
    ("augment", "Augment runs its stop hook in the background"),
    ("windsurf", "Windsurf's hooks cannot keep a turn going"),
    ("crush", "Crush's hooks cannot keep a turn going"),
    ("zed", "Zed has no stop hook"),
    ("warp", "Warp has no stop hook"),
];

enum Done {
    Wrote,
    Added,
    Already,
    /// Left as it was: why, and what to put in by hand.
    Left(&'static str, &'static str),
}

/// Everything `init` needs to know about where it is.
struct Place {
    root: PathBuf,
    home: Option<PathBuf>,
    path: Vec<PathBuf>,
    out: String,
    wrote: bool,
}

impl Place {
    fn line(&mut self, mark: char, title: &str, text: &str) {
        self.out.push_str(&format!("  {mark} {title:<19} {text}\n"));
    }

    fn report(&mut self, title: &str, shown: &str, done: Done, note: &str) {
        match done {
            Done::Wrote | Done::Added => {
                let verb = if matches!(done, Done::Wrote) {
                    "wrote"
                } else {
                    "added to"
                };
                self.line('+', title, &format!("{verb} {shown}"));
                if !note.is_empty() {
                    self.line(' ', "", note);
                }
                self.wrote = true;
            }
            Done::Already => self.line('=', title, &format!("already set up in {shown}")),
            Done::Left(why, lines) => {
                self.line(
                    '!',
                    title,
                    &format!("{shown} {why}. Add this to it yourself:"),
                );
                self.out.push('\n');
                self.out.push_str(lines);
                self.out.push('\n');
            }
        }
    }

    fn installed(&self, program: &str) -> bool {
        self.path.iter().any(|folder| {
            folder.join(program).is_file()
                || cfg!(windows)
                    && ["exe", "cmd", "bat"]
                        .iter()
                        .any(|e| folder.join(format!("{program}.{e}")).is_file())
        })
    }

    fn detected(&self, tool: &Tool) -> bool {
        tool.programs.iter().any(|p| self.installed(p))
            || tool.folders.iter().any(|f| {
                self.root.join(f).exists() || self.home.as_ref().is_some_and(|h| h.join(f).exists())
            })
    }

    /// Where a tool's file goes: in the repository, or in the home folder.
    fn target(&self, tool: &Tool, path: &str) -> Result<(PathBuf, PathBuf, String), String> {
        if tool.user {
            let home = self.home.clone().ok_or("no home folder is set")?;
            let file = match env::var_os("JUNIE_HOME").filter(|_| tool.name == "junie") {
                Some(folder) => PathBuf::from(folder).join("config.json"),
                None => home.join(path),
            };
            let shown = format!("~/{path}");
            return Ok((home, file, shown));
        }
        // Factory Droid reads `settings.json` only while `hooks.json` is absent.
        if path == ".factory/hooks.json"
            && !self.root.join(path).exists()
            && fs::read_to_string(self.root.join(".factory/settings.json"))
                .is_ok_and(|s| s.contains("\"hooks\""))
        {
            let other = ".factory/settings.json";
            return Ok((self.root.clone(), self.root.join(other), other.into()));
        }
        Ok((self.root.clone(), self.root.join(path), path.into()))
    }
}

/// Whether writing to `file` stays inside `base`: a repository can hold links
/// that lead anywhere.
fn stays_inside(base: &Path, file: &Path) -> bool {
    let Ok(base) = fs::canonicalize(base) else {
        return false;
    };
    for existing in file.ancestors() {
        if existing.symlink_metadata().is_ok() {
            // A link that leads nowhere cannot be followed, so it is refused.
            return fs::canonicalize(existing).is_ok_and(|real| real.starts_with(&base));
        }
    }
    false
}

fn write(file: &Path, content: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("cannot write {}: {e}", file.display());
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(fail)?;
    }
    fs::write(file, content).map_err(fail)
}

fn read(file: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", file.display())),
    }
}

/// Adds what `ours` has to `theirs`. `false` when the two are shaped differently.
fn merge(theirs: &mut Value, ours: &Value) -> bool {
    match (theirs, ours) {
        (Value::Object(theirs), Value::Object(ours)) => {
            // Some tools also accept events without the `hooks` wrapper; mixing
            // the two would hide one of them.
            let bare = theirs.iter().any(|(k, _)| {
                ["stop", "sessionstart", "session_start"].contains(&k.to_ascii_lowercase().as_str())
            });
            if bare && ours.iter().any(|(k, _)| k == "hooks") {
                return false;
            }
            for (key, value) in ours {
                match theirs.iter_mut().find(|(k, _)| k == key) {
                    Some((_, existing)) => {
                        if !merge(existing, value) {
                            return false;
                        }
                    }
                    None => theirs.push((key.clone(), value.clone())),
                }
            }
            true
        }
        (Value::Array(theirs), Value::Array(ours)) => {
            theirs.extend(ours.iter().cloned());
            true
        }
        (theirs, ours) => std::mem::discriminant(theirs) == std::mem::discriminant(ours),
    }
}

/// Writes one of a tool's files.
fn put(base: &Path, file: &Path, content: &'static str) -> Result<Done, String> {
    if !stays_inside(base, file) {
        return Ok(Done::Left(
            "leads outside the folder through a link",
            content,
        ));
    }
    let Some(existing) = read(file)? else {
        write(file, content)?;
        return Ok(Done::Wrote);
    };
    if harness::same_text(existing.as_bytes(), content.as_bytes()) {
        return Ok(Done::Already);
    }
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    // Files that are wholly Verprax's are brought up to date.
    if existing.starts_with("// verprax:")
        || name == "plugin.json" && existing.contains("\"verprax\"")
    {
        write(file, content)?;
        return Ok(Done::Wrote);
    }
    if existing.contains("verprax") && existing.contains("--hook") {
        return Ok(Done::Already);
    }
    if !name.ends_with(".json") {
        return Ok(Done::Left("holds something else", content));
    }
    let (Some(mut theirs), Some(ours)) = (json::parse(&existing), json::parse(content)) else {
        return Ok(Done::Left("is not plain JSON", content));
    };
    if !merge(&mut theirs, &ours) {
        return Ok(Done::Left("is laid out differently", content));
    }
    write(file, &theirs.pretty())?;
    Ok(Done::Added)
}

fn hook_tool(place: &mut Place, tool: &Tool) -> Result<(), String> {
    // The last file holds the hooks and is the one worth naming, unless an
    // earlier one needs the person's help.
    let mut outcome = (String::new(), Done::Already);
    for file in tool.files {
        let (base, path, name) = place.target(tool, file.path)?;
        let result = put(&base, &path, file.content)?;
        if !matches!(outcome.1, Done::Left(..)) {
            outcome = (name, result);
        }
    }
    place.report(tool.title, &outcome.0, outcome.1, tool.note);
    Ok(())
}

/// Makes a script runnable; Windows has no such bit.
fn executable(file: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("cannot make {} runnable: {e}", file.display()))?;
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

fn pre_push(place: &mut Place, repo: &Repo) -> Result<(), String> {
    let mut hooks = repo.hooks_dir()?;
    // Husky rewrites its own folder; people's hooks live one level up.
    if hooks.ends_with(".husky/_") {
        hooks.pop();
    }
    let file = hooks.join("pre-push");
    let shown = file
        .strip_prefix(&place.root)
        .unwrap_or(&file)
        .display()
        .to_string();
    let done = match read(&file)? {
        None => {
            write(&file, PRE_PUSH)?;
            executable(&file)?;
            Done::Wrote
        }
        Some(text) if text.contains("verprax") => Done::Already,
        Some(_) => Done::Left(
            "exists",
            "verprax --head HEAD || exit 1   # before the other checks\n",
        ),
    };
    place.report(
        "git pre-push",
        &shown,
        done,
        "Skip it once with `git push --no-verify`.",
    );
    Ok(())
}

/// Adds `block` to the end of a text file unless `already` is in it.
fn append(
    place: &mut Place,
    title: &str,
    name: &str,
    block: &'static str,
    already: &str,
    taken: Option<&str>,
    note: &str,
) -> Result<(), String> {
    let file = place.root.join(name);
    let done = if !stays_inside(&place.root, &file) {
        Done::Left("leads outside the folder through a link", block)
    } else {
        match read(&file)? {
            None => {
                write(&file, block)?;
                Done::Wrote
            }
            Some(text) if text.contains(already) => Done::Already,
            Some(text) if taken.is_some_and(|key| text.lines().any(|l| l.starts_with(key))) => {
                Done::Left("already sets a test command", block)
            }
            Some(text) => {
                let gap = if text.is_empty() || text.ends_with("\n\n") {
                    ""
                } else if text.ends_with('\n') {
                    "\n"
                } else {
                    "\n\n"
                };
                write(&file, &format!("{text}{gap}{block}"))?;
                Done::Added
            }
        }
    };
    place.report(title, name, done, note);
    Ok(())
}

fn backstop(place: &mut Place, repo: &Repo, name: &str) -> Result<(), String> {
    match name {
        "git" => pre_push(place, repo),
        "agents" => append(
            place,
            "AGENTS.md",
            "AGENTS.md",
            AGENTS,
            AGENTS_MARK,
            None,
            "",
        ),
        "aider" => append(
            place,
            "Aider",
            ".aider.conf.yml",
            AIDER,
            "test-cmd: verprax",
            Some("test-cmd:"),
            "",
        ),
        _ => {
            let name = ".github/workflows/verprax.yml";
            let file = place.root.join(name);
            let done = if !stays_inside(&place.root, &file) {
                Done::Left("leads outside the folder through a link", WORKFLOW)
            } else if read(&file)?.is_some() {
                Done::Already
            } else {
                write(&file, WORKFLOW)?;
                Done::Wrote
            };
            place.report(
                "GitHub Actions",
                name,
                done,
                "Add the steps that install what your tests need.",
            );
            Ok(())
        }
    }
}

fn list() -> String {
    let mut out = String::from("Holds the agent until its change is proven:\n\n");
    for tool in TOOLS {
        let home = if tool.user { "~/" } else { "" };
        let path = tool.files.last().map_or("", |f| f.path);
        out.push_str(&format!(
            "  {:<12} {:<19} {home}{path}\n",
            tool.name, tool.title
        ));
    }
    out.push_str("\nWorks with any tool:\n\n");
    for (name, what, does) in BACKSTOPS {
        out.push_str(&format!("  {name:<12} {what:<19} {does}\n"));
    }
    out.push_str(&format!(
        "\nAlso understood, and set up through AGENTS.md: {}\n",
        TOLD.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")
    ));
    out
}

/// `verprax init [NAMES]`. With no name, sets up whatever is found.
pub fn run(dir: &Path, names: &[String]) -> Result<String, String> {
    if names.iter().any(|n| n == "--list") {
        return Ok(list());
    }
    let known = |name: &str| {
        harness::tool(name).is_some()
            || BACKSTOPS.iter().any(|b| b.0 == name)
            || TOLD.iter().any(|t| t.0 == name)
            || name == "all"
    };
    if let Some(name) = names.iter().find(|n| !known(n)) {
        return Err(format!("unknown tool `{name}`; see `verprax init --list`"));
    }
    let repo = Repo::discover(dir)?;
    let mut place = Place {
        root: repo.root.clone(),
        home: env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .filter(|h| !h.is_empty())
            .map(PathBuf::from),
        path: env::var_os("PATH")
            .map(|p| env::split_paths(&p).collect())
            .unwrap_or_default(),
        out: String::new(),
        wrote: false,
    };

    let mut wanted: Vec<&str> = Vec::new();
    let mut hints: Vec<String> = Vec::new();
    if names.is_empty() {
        for tool in TOOLS.iter().filter(|t| place.detected(t)) {
            if tool.user {
                hints.push(format!(
                    "{} found; `verprax init {}` sets it up for your user.",
                    tool.title, tool.name
                ));
            } else {
                wanted.push(tool.name);
            }
        }
        wanted.push("agents");
        hints.push("`verprax init git` also stops unproven pushes, whatever wrote them.".into());
    }
    for name in names {
        if name == "all" {
            wanted.extend(TOOLS.iter().filter(|t| !t.user).map(|t| t.name));
            wanted.push("agents");
        } else if let Some((_, why)) = TOLD.iter().find(|t| t.0 == name) {
            place.line(' ', "", &format!("{why}, so it is told through AGENTS.md."));
            wanted.push("agents");
        } else {
            wanted.push(name);
        }
    }

    let mut done: Vec<&str> = Vec::new();
    for name in wanted {
        if done.contains(&name) {
            continue;
        }
        done.push(name);
        match harness::tool(name) {
            Some(tool) => hook_tool(&mut place, tool)?,
            None => backstop(&mut place, &repo, name)?,
        }
    }

    if place.wrote {
        hints.insert(
            0,
            "Start a new session, and commit the new files to set up everyone who clones.".into(),
        );
    }
    if detect::test_command(&place.root).is_none() {
        hints.push(
            "No test command was detected; add `-- <command>` after `--hook` in the files above."
                .into(),
        );
    }
    let mut out = place.out;
    if !hints.is_empty() {
        out.push('\n');
        for hint in hints {
            out.push_str(&hint);
            out.push('\n');
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merged(theirs: &str, ours: &str) -> Option<String> {
        let mut theirs = json::parse(theirs).unwrap();
        merge(&mut theirs, &json::parse(ours).unwrap()).then(|| theirs.pretty())
    }

    #[test]
    fn adds_to_settings_without_dropping_any() {
        let out = merged(
            r#"{"model":"x","hooks":{"Stop":[{"mine":1}]}}"#,
            r#"{"hooks":{"Stop":[{"ours":2}],"SessionStart":[{"ours":3}]}}"#,
        )
        .unwrap();
        let value = json::parse(&out).unwrap();
        assert_eq!(value.get("model").and_then(Value::text), Some("x"));
        assert!(out.find("mine").unwrap() < out.find("\"ours\": 2").unwrap());
        assert!(out.contains("\"ours\": 3"));
    }

    #[test]
    fn leaves_other_shapes_alone() {
        assert_eq!(merged(r#"{"hooks":[]}"#, r#"{"hooks":{"a":[]}}"#), None);
        assert_eq!(merged(r#"{"stop":[]}"#, r#"{"hooks":{"Stop":[]}}"#), None);
        assert_eq!(merged("[]", r#"{"hooks":{}}"#), None);
    }
}
