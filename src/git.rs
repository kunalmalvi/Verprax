//! A small, hardened wrapper around the `git` executable.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Variables that redirect git at another repository. Git sets them inside hooks,
/// so every git call and every test run must start without them. Otherwise a
/// reset in the scratch copy could land on the real working tree.
pub const GIT_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_PREFIX",
];

pub fn command(dir: &Path) -> Command {
    let mut c = Command::new("git");
    for var in GIT_ENV {
        c.env_remove(var);
    }
    // An absolute path that cannot hold hooks. A relative one would be looked up
    // inside the repository, turning committed files into hooks.
    let no_hooks = if cfg!(windows) {
        "core.hooksPath=NUL"
    } else {
        "core.hooksPath=/dev/null"
    };
    c.arg("-C").arg(dir).args([
        "-c",
        "core.quotePath=false",
        "-c",
        "core.fsmonitor=false",
        "-c",
        no_hooks,
    ]);
    // Partial clones must not reach for the network.
    c.env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    c.stdin(Stdio::null());
    c
}

pub fn output(mut c: Command) -> Result<Vec<u8>, String> {
    let out = c.output().map_err(|e| format!("could not run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

fn text(c: Command) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&output(c)?).trim().to_string())
}

/// One changed path between two trees.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: String,
    pub old_mode: String,
    pub new_mode: String,
    pub old_oid: String,
    pub new_oid: String,
}

impl Entry {
    pub fn added(&self) -> bool {
        self.old_mode == "000000"
    }
    pub fn deleted(&self) -> bool {
        self.new_mode == "000000"
    }
}

/// Copies an index and keeps its timestamp. Git compares that time with file
/// times to notice same-second edits; a newer copy would hide them.
fn copy_index(from: &Path, to: &Path) -> std::io::Result<()> {
    let written = std::fs::metadata(from)?.modified()?;
    std::fs::copy(from, to)?;
    std::fs::File::options()
        .write(true)
        .open(to)?
        .set_modified(written)
}

#[derive(Debug, Clone)]
pub struct Repo {
    pub root: PathBuf,
    /// Where verprax was started, relative to the root. Commands run there too.
    pub prefix: PathBuf,
    /// Objects of the snapshot, kept out of the user's repository.
    scratch_objects: OnceLock<PathBuf>,
}

impl Repo {
    pub fn discover(start: &Path) -> Result<Self, String> {
        let mut c = command(start);
        c.args(["rev-parse", "--show-toplevel"]);
        let root = text(c).map_err(|_| format!("{} is not a git repository", start.display()))?;
        let mut c = command(start);
        c.args(["rev-parse", "--show-prefix"]);
        Ok(Self {
            root: PathBuf::from(root),
            prefix: PathBuf::from(text(c)?),
            scratch_objects: OnceLock::new(),
        })
    }

    fn git(&self, args: &[&str]) -> Command {
        let mut c = command(&self.root);
        c.args(args);
        if let Some(objects) = self.scratch_objects.get() {
            c.env("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects);
        }
        c
    }

    /// A file inside the repository's git directory.
    pub fn git_path(&self, name: &str) -> Result<PathBuf, String> {
        let relative = text(self.git(&["rev-parse", "--git-path", name]))?;
        Ok(self.root.join(relative))
    }

    /// Where the person's git hooks are, as their own settings say. Every other
    /// git call here switches hooks off, so this one is made without that.
    pub fn hooks_dir(&self) -> Result<PathBuf, String> {
        let mut c = Command::new("git");
        for var in GIT_ENV {
            c.env_remove(var);
        }
        c.arg("-C").arg(&self.root).args([
            "-c",
            "core.fsmonitor=false",
            "rev-parse",
            "--git-path",
            "hooks",
        ]);
        Ok(self.root.join(text(c)?))
    }

    /// The git directory that all worktrees of this repository share.
    pub fn common_dir(&self) -> Result<PathBuf, String> {
        let relative = text(self.git(&["rev-parse", "--git-common-dir"]))?;
        Ok(self.root.join(relative))
    }

    /// The ignore rule that hides `path`: the file it is written in and the rule.
    pub fn ignore_rule(&self, path: &str) -> Option<(String, String)> {
        let raw = text(self.git(&["check-ignore", "-v", "--no-index", "--", path])).ok()?;
        let mut parts = raw.split('\t').next()?.splitn(3, ':');
        let (file, _line) = (parts.next()?, parts.next()?);
        Some((file.replace('\\', "/"), parts.next()?.to_string()))
    }

    pub fn commit(&self, rev: &str) -> Option<String> {
        let spec = format!("{rev}^{{commit}}");
        text(self.git(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &spec,
        ]))
        .ok()
        .filter(|s| !s.is_empty())
    }

    pub fn tree_of(&self, commit: &str) -> Result<String, String> {
        let spec = format!("{commit}^{{tree}}");
        text(self.git(&["rev-parse", "--verify", &spec]))
    }

    pub fn empty_tree(&self) -> Result<String, String> {
        text(self.git(&["hash-object", "-t", "tree", "--stdin"]))
    }

    pub fn merge_base(&self, a: &str, b: &str) -> Option<String> {
        text(self.git(&["merge-base", a, b])).ok()
    }

    /// Writes the working tree (tracked and untracked, minus ignored files) as a
    /// tree. The index is private and new objects go to `scratch`, so the user's
    /// repository is left exactly as it was.
    pub fn snapshot(&self, scratch: &Path) -> Result<String, String> {
        let index = scratch.join("snapshot-index");
        let real = self.git_path("index")?;
        if real.exists() {
            copy_index(&real, &index).map_err(|e| format!("cannot copy git index: {e}"))?;
        }
        let objects = scratch.join("objects");
        std::fs::create_dir_all(&objects).map_err(|e| e.to_string())?;
        let shared = self.git_path("objects")?;
        let private = |args: &[&str]| {
            let mut c = command(&self.root);
            c.args(args)
                .env("GIT_INDEX_FILE", &index)
                .env("GIT_OBJECT_DIRECTORY", &objects)
                .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", &shared);
            c
        };
        if let Err(problem) = output(private(&["add", "-A"])) {
            // A nested repository without a commit cannot be added; leave it out.
            let empty: Vec<String> = problem
                .lines()
                .filter(|l| l.contains("does not have a commit checked out"))
                .filter_map(|l| l.split('\'').nth(1))
                .map(|p| format!(":(exclude){}", p.trim_end_matches('/')))
                .collect();
            if empty.is_empty() {
                return Err(problem);
            }
            let mut args = vec!["add", "-A", "--", "."];
            args.extend(empty.iter().map(String::as_str));
            output(private(&args))?;
        }
        let tree = text(private(&["write-tree"]))?;
        let _ = self.scratch_objects.set(objects);
        Ok(tree)
    }

    /// Checks a tree out into `dest` without touching the repository's own files.
    pub fn export(&self, tree: &str, dest: &Path, scratch: &Path) -> Result<(), String> {
        let index = scratch.join("export-index");
        let mut read = self.git(&["-c", "core.autocrlf=false", "read-tree", tree]);
        read.env("GIT_INDEX_FILE", &index);
        output(read)?;

        // Keep a sparse checkout sparse.
        let listed = output(self.git(&["ls-files", "-t", "-z"])).unwrap_or_default();
        let skipped: Vec<u8> = listed
            .split(|b| *b == 0)
            .filter_map(|r| r.strip_prefix(b"S "))
            .flat_map(|p| p.iter().copied().chain([0]))
            .collect();
        if !skipped.is_empty() {
            let mut mark = self.git(&["update-index", "--skip-worktree", "-z", "--stdin"]);
            mark.env("GIT_INDEX_FILE", &index)
                .stdin(Stdio::piped())
                .stdout(Stdio::null());
            let mut child = mark.spawn().map_err(|e| e.to_string())?;
            if let Some(mut input) = child.stdin.take() {
                std::io::Write::write_all(&mut input, &skipped).map_err(|e| e.to_string())?;
            }
            child.wait().map_err(|e| e.to_string())?;
        }

        let dest = dest.to_string_lossy().replace('\\', "/");
        let prefix = format!("--prefix={dest}/");
        let mut checkout = self.git(&[
            "-c",
            "core.autocrlf=false",
            "checkout-index",
            "-a",
            "-f",
            &prefix,
        ]);
        checkout.env("GIT_INDEX_FILE", &index);
        output(checkout)?;
        Ok(())
    }

    /// Size of a blob in bytes.
    pub fn blob_size(&self, oid: &str) -> Result<u64, String> {
        text(self.git(&["cat-file", "-s", oid]))?
            .parse()
            .map_err(|_| format!("cannot size {oid}"))
    }

    pub fn changed(&self, base: &str, head: &str) -> Result<Vec<Entry>, String> {
        let raw = output(self.git(&["diff-tree", "-r", "-z", "--no-renames", base, head]))?;
        let mut fields = raw.split(|b| *b == 0);
        let mut out = Vec::new();
        while let Some(meta) = fields.next() {
            if meta.is_empty() {
                continue;
            }
            let Some(path) = fields.next() else { break };
            let meta = String::from_utf8_lossy(meta);
            let parts: Vec<&str> = meta.trim_start_matches(':').split_whitespace().collect();
            if parts.len() < 5 {
                return Err(format!("unexpected git diff-tree record: {meta}"));
            }
            let path = std::str::from_utf8(path)
                .map_err(|_| "a changed path is not valid UTF-8".to_string())?;
            out.push(Entry {
                path: path.to_string(),
                old_mode: parts[0].to_string(),
                new_mode: parts[1].to_string(),
                old_oid: parts[2].to_string(),
                new_oid: parts[3].to_string(),
            });
        }
        Ok(out)
    }

    /// Zero-context patch for one path.
    pub fn patch(&self, base: &str, head: &str, path: &str) -> Result<Vec<u8>, String> {
        output(self.git(&[
            "--literal-pathspecs",
            "diff-tree",
            "-r",
            "-p",
            "-U0",
            "--no-renames",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--diff-algorithm=histogram",
            base,
            head,
            "--",
            path,
        ]))
    }

    pub fn blob(&self, oid: &str) -> Result<Vec<u8>, String> {
        output(self.git(&["cat-file", "blob", oid]))
    }

    /// `(mode, oid, path)` for every entry in a tree.
    pub fn tree_entries(&self, tree: &str) -> Result<Vec<(String, String, String)>, String> {
        let raw = output(self.git(&["ls-tree", "-r", "-z", "--full-tree", tree]))?;
        Ok(raw
            .split(|b| *b == 0)
            .filter_map(|rec| {
                let rec = std::str::from_utf8(rec).ok()?;
                let (meta, path) = rec.split_once('\t')?;
                let mut parts = meta.split_whitespace();
                let mode = parts.next()?;
                let _type = parts.next()?;
                let oid = parts.next()?;
                Some((mode.to_string(), oid.to_string(), path.to_string()))
            })
            .collect())
    }

    /// Paths in `tree` whose content contains `needle`.
    pub fn files_containing(&self, tree: &str, needle: &str) -> Vec<String> {
        let raw = output(self.git(&[
            "grep",
            "-z",
            "-l",
            "-F",
            "--full-name",
            "-e",
            needle,
            tree,
            "--",
        ]))
        .unwrap_or_default();
        raw.split(|b| *b == 0)
            .filter_map(|p| std::str::from_utf8(p).ok())
            .filter_map(|p| p.strip_prefix(tree)?.strip_prefix(':'))
            .map(str::to_string)
            .collect()
    }

    /// Git-ignored files and folders that are not caches or dependency trees.
    pub fn ignored_extras(&self) -> Vec<String> {
        const CACHES: &[&str] = &[
            "node_modules",
            ".venv",
            "venv",
            "target",
            "__pycache__",
            ".pytest_cache",
            ".mypy_cache",
            ".ruff_cache",
            ".cache",
            ".gradle",
            ".next",
            "coverage",
            ".DS_Store",
        ];
        self.ignored()
            .into_iter()
            .filter(|p| {
                !p.split('/').any(|s| CACHES.contains(&s))
                    && !p.ends_with(".pyc")
                    && !p.ends_with(".log")
            })
            .collect()
    }

    /// Ignored paths, with a fully ignored folder listed once.
    fn ignored(&self) -> Vec<String> {
        let raw = output(self.git(&[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ]))
        .unwrap_or_default();
        raw.split(|b| *b == 0)
            .filter_map(|p| std::str::from_utf8(p).ok())
            .map(|p| p.trim_end_matches('/').to_string())
            .filter(|p| !p.is_empty())
            .collect()
    }

    /// Ignored directories that tests usually need, such as `node_modules`.
    pub fn ignored_dependency_dirs(&self) -> Vec<String> {
        const NAMES: &[&str] = &["node_modules", ".venv", "venv", "vendor"];
        self.ignored()
            .into_iter()
            .filter(|p| NAMES.contains(&p.rsplit('/').next().unwrap_or(p)))
            .collect()
    }
}
