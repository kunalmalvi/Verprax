//! Disposable copies of the repository. All experiments happen here.
//!
//! Nothing here may reach outside the copy: no write or removal goes through a
//! symlink, and everything is deleted even when Verprax itself is killed.

use crate::git::{self, Repo};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static SERIAL: AtomicU64 = AtomicU64::new(1);
/// The one temporary folder of this process.
static ROOT: OnceLock<PathBuf> = OnceLock::new();
/// Process groups of commands that are running now.
static GROUPS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Runs in its own process group and waits for Verprax to go away, however it
/// does so. Then it stops running tests and removes the temporary folder.
#[cfg(unix)]
const WATCHDOG: &str = r#"cat >/dev/null
for g in $(cat "$1/groups" 2>/dev/null); do kill -s KILL -- "-$g" 2>/dev/null; done
while IFS= read -r f; do rm -f -- "$f"; done 2>/dev/null <"$1/lock"
rm -rf -- "$1""#;

fn nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

fn root() -> Result<&'static Path, String> {
    if let Some(root) = ROOT.get() {
        return Ok(root);
    }
    let path = std::env::temp_dir().join(format!("verprax-{}-{}", std::process::id(), nanos()));
    private_dir(&path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    let root = ROOT.get_or_init(|| {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            static KEEP: OnceLock<std::process::Child> = OnceLock::new();
            // Holding the child keeps its input open until this process ends.
            if let Ok(child) = Command::new("sh")
                .args(["-c", WATCHDOG, "sh"])
                .arg(&path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
            {
                let _ = KEEP.set(child);
            }
        }
        path
    });
    Ok(root)
}

/// Records a running command so the watchdog can stop it.
pub fn track_group(id: u32, running: bool) {
    let Ok(mut groups) = GROUPS.lock() else {
        return;
    };
    groups.retain(|g| *g != id);
    if running {
        groups.push(id);
    }
    if let Some(root) = ROOT.get() {
        let list: String = groups.iter().map(|g| format!("{g}\n")).collect();
        let _ = fs::write(root.join("groups"), list);
    }
}

/// Names the lock this process holds, so that it goes even if Verprax is killed.
pub fn remove_when_gone(file: Option<&Path>) {
    if let Some(root) = ROOT.get() {
        let list = file.map_or_else(String::new, |f| format!("{}\n", f.display()));
        let _ = fs::write(root.join("lock"), list);
    }
}

/// Removes the process folder once everything in it has been dropped.
pub fn cleanup() {
    if let Some(root) = ROOT.get() {
        let _ = fs::remove_file(root.join("lock"));
        let _ = fs::remove_file(root.join("groups"));
        let _ = fs::remove_dir(root);
    }
}

/// A private directory that is deleted on drop. Removal never follows symlinks.
#[derive(Debug)]
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Result<Self, String> {
        let path = root()?.join(SERIAL.fetch_add(1, Ordering::Relaxed).to_string());
        private_dir(&path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Ignored folders that are safe, and costly, to keep between experiments. All
/// other ignored files are removed, so no experiment sees another's output.
const CACHES: &[&str] = &[
    "node_modules",
    ".venv",
    "venv",
    "target",
    ".gradle",
    ".m2",
    ".cache",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".nox",
    "_build",
    ".build",
    ".bundle",
    ".zig-cache",
    "Pods",
];

#[derive(Debug)]
pub struct Sandbox {
    pub dir: PathBuf,
    /// Directory the test command runs in, mirroring where verprax was started.
    pub cwd: PathBuf,
    pub log: PathBuf,
    /// Folders Python should import from, ahead of anything installed.
    pub python_paths: Vec<PathBuf>,
    /// Paths that survive a reset.
    keep: Mutex<Vec<String>>,
    /// Files that experiments wrote and the snapshot does not have.
    created: Mutex<Vec<String>>,
    _temp: TempDir,
}

/// Total bytes, not following symlinks. `None` if it cannot be read.
fn size_of(path: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.is_file() {
        return Some(meta.len());
    }
    if !meta.is_dir() {
        return None;
    }
    let mut total = 0;
    for entry in fs::read_dir(path).ok()? {
        total += size_of(&entry.ok()?.path()).unwrap_or(0);
    }
    Some(total)
}

/// Copies files and folders, leaving out symlinks and nested `.git`.
fn copy_into(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            if entry.file_name() != ".git" {
                copy_into(&entry.path(), &to.join(entry.file_name()))?;
            }
        }
    } else if meta.is_file() {
        fs::copy(from, to)?;
    }
    Ok(())
}

fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(from, to);
    #[cfg(windows)]
    return if from.is_dir() {
        std::os::windows::fs::symlink_dir(from, to)
    } else {
        std::os::windows::fs::symlink_file(from, to)
    };
}

/// Files up to this size are copied into a mirrored dependency folder, not linked.
const COPIED: u64 = 16 * 1024 * 1024;

/// Folders that hold links into the project, or code that finds the project
/// from where it lies, and so have to be rebuilt entry by entry.
fn must_mirror(dir: &Path, name: &str) -> bool {
    // Scopes, command shims, and Composer's autoloader.
    name.starts_with('@')
        || [".bin", "bin", "composer"].contains(&name)
        || fs::read_dir(dir).is_ok_and(|entries| {
            entries
                .filter_map(Result::ok)
                .any(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
        })
}

/// Rebuilds `node_modules` or `vendor` as links to each package. Whatever leads
/// back into the repository (workspaces, path packages, their commands) is
/// pointed at the scratch copy instead, so that the tests load the code under
/// test and can never write into the user's files.
fn mirror_packages(from: &Path, to: &Path, repo: &Path, copy: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            let real = fs::canonicalize(&source).unwrap_or_else(|_| source.clone());
            let inside = real.strip_prefix(repo).ok().filter(|p| {
                !p.components()
                    .any(|c| c.as_os_str() == "node_modules" || c.as_os_str() == "vendor")
            });
            match inside {
                Some(relative) => link(&copy.join(relative), &target)?,
                None => link(&real, &target)?,
            }
        } else if kind.is_dir() && must_mirror(&source, &name) {
            mirror_packages(&source, &target, repo, copy)?;
        } else if kind.is_file() && entry.metadata()?.len() <= COPIED {
            fs::copy(&source, &target)?;
        } else {
            link(&source, &target)?;
        }
    }
    Ok(())
}

/// In-repository folders that editable Python installs point at.
fn editable_paths(repo: &Repo, copy: &Path) -> Vec<PathBuf> {
    let root = fs::canonicalize(&repo.root).unwrap_or_else(|_| repo.root.clone());
    let mut found = Vec::new();
    for base in [root.clone(), root.join(&repo.prefix)] {
        for venv in [".venv", "venv"] {
            let Ok(versions) = fs::read_dir(base.join(venv).join("lib")) else {
                continue;
            };
            for version in versions.filter_map(Result::ok) {
                let Ok(entries) = fs::read_dir(version.path().join("site-packages")) else {
                    continue;
                };
                for pth in entries.filter_map(Result::ok) {
                    if pth.path().extension().is_none_or(|e| e != "pth") {
                        continue;
                    }
                    for line in fs::read_to_string(pth.path()).unwrap_or_default().lines() {
                        if let Ok(relative) = Path::new(line.trim()).strip_prefix(&root) {
                            found.push(copy.join(relative));
                        }
                    }
                }
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

impl Sandbox {
    /// `required` links must work; `optional` ones are skipped if they cannot be made.
    pub fn create(
        repo: &Repo,
        tree: &str,
        required: &[String],
        optional: &[String],
        pinned: bool,
    ) -> Result<Self, String> {
        let temp = TempDir::new()?;
        let dir = temp.0.join("w");
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        repo.export(tree, &dir, &temp.0)?;

        // Submodules are exported as empty folders. A commit under judgement gets
        // the commit it records; the working tree gets what is checked out.
        for (mode, oid, path) in repo.tree_entries(tree)? {
            let source = repo.root.join(&path);
            if mode != "160000" || !source.is_dir() {
                continue;
            }
            let recorded = pinned
                .then(|| Repo::discover(&source).ok())
                .flatten()
                .filter(|sub| sub.prefix.as_os_str().is_empty())
                .and_then(|sub| {
                    let tree = sub.tree_of(&sub.commit(&oid)?).ok()?;
                    Some((sub, tree))
                });
            match recorded {
                Some((sub, tree)) => sub.export(&tree, &dir.join(&path), &temp.0)?,
                None => copy_into(&source, &dir.join(&path))
                    .map_err(|e| format!("cannot copy submodule {path}: {e}"))?,
            }
        }

        let cwd = dir.join(&repo.prefix);
        fs::create_dir_all(&cwd).map_err(|e| e.to_string())?;
        let mut sandbox = Self {
            cwd,
            python_paths: Vec::new(),
            log: temp.0.join("output.log"),
            keep: Mutex::new(CACHES.iter().map(|c| c.to_string()).collect()),
            created: Mutex::new(Vec::new()),
            dir,
            _temp: temp,
        };
        sandbox.python_paths = editable_paths(repo, &sandbox.dir);
        let mut init = git::command(&sandbox.dir);
        init.args(["init", "-q"]);
        git::output(init)?;
        sandbox.git(&["add", "-A", "-f"])?;
        sandbox.commit("snapshot")?;

        let canonical = fs::canonicalize(&repo.root).unwrap_or_else(|_| repo.root.clone());
        let links = required
            .iter()
            .map(|l| (l, true))
            .chain(optional.iter().map(|l| (l, false)));
        let mut excluded = String::new();
        for (name, needed) in links {
            let relative = Path::new(name);
            if relative.is_absolute() || name.split(['/', '\\']).any(|s| s == "..") {
                return Err(format!(
                    "--link must be a path inside the repository: {name}"
                ));
            }
            let (from, to) = (repo.root.join(relative), sandbox.dir.join(relative));
            if !from.exists() {
                return Err(format!("--link {name}: no such file or directory"));
            }
            // An exported submodule may have left an empty directory behind.
            let _ = fs::remove_dir(&to);
            if fs::symlink_metadata(&to).is_ok() || !sandbox.real_parents(name, true)? {
                continue;
            }
            let packages = relative
                .file_name()
                .is_some_and(|n| n == "node_modules" || n == "vendor");
            let result = if packages && from.is_dir() {
                mirror_packages(&from, &to, &canonical, &sandbox.dir)
            } else {
                link(&from, &to)
            };
            if let Err(e) = result {
                if needed {
                    return Err(format!(
                        "cannot link {name}: {e} (install it with --setup instead)"
                    ));
                }
                continue;
            }
            let name = name.trim_end_matches('/');
            excluded.push_str(&format!("/{name}\n"));
            sandbox.preserve(&format!("/{name}"));
        }
        let info = sandbox.dir.join(".git/info");
        fs::create_dir_all(&info).map_err(|e| e.to_string())?;
        fs::write(info.join("exclude"), excluded).map_err(|e| e.to_string())?;
        Ok(sandbox)
    }

    fn preserve(&self, pattern: &str) {
        if let Ok(mut keep) = self.keep.lock() {
            keep.push(pattern.to_string());
        }
    }

    fn commit(&self, message: &str) -> Result<(), String> {
        self.git(&[
            "-c",
            "user.name=verprax",
            "-c",
            "user.email=verprax@localhost",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "--no-verify",
            "-m",
            message,
        ])?;
        Ok(())
    }

    /// Keeps what `--setup` produced when the scratch copy is reset.
    pub fn commit_all(&self) -> Result<(), String> {
        self.git(&["add", "-A"])?;
        self.commit("setup")?;
        let ignored = self.git(&[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ])?;
        for path in ignored.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            let path = String::from_utf8_lossy(path);
            self.preserve(&format!("/{}", path.trim_end_matches('/')));
        }
        Ok(())
    }

    /// Copies small git-ignored files and folders from the project. Copies, not
    /// links, so that tests cannot change the originals. Returns what was copied.
    pub fn adopt(&self, root: &Path, entries: &[String]) -> Result<Vec<String>, String> {
        let mut left = 20 * 1024 * 1024u64;
        let mut copied = Vec::new();
        for entry in entries {
            let (from, to) = (root.join(entry), self.dir.join(entry));
            if fs::symlink_metadata(&to).is_ok()
                || size_of(&from).is_none_or(|n| n > left)
                || !self.real_parents(entry, true)?
            {
                continue;
            }
            left -= size_of(&from).unwrap_or(0);
            copy_into(&from, &to).map_err(|e| format!("cannot copy {entry}: {e}"))?;
            self.preserve(&format!("/{entry}"));
            copied.push(entry.clone());
        }
        Ok(copied)
    }

    /// Git pinned to the scratch repository, so it cannot discover any other one.
    fn command(&self) -> Command {
        let mut c = git::command(&self.dir);
        c.arg(format!("--git-dir={}", self.dir.join(".git").display()))
            .arg(format!("--work-tree={}", self.dir.display()))
            .args(["-c", "core.autocrlf=false"]);
        c
    }

    pub fn git(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let mut c = self.command();
        c.args(args);
        git::output(c)
    }

    /// Restores the snapshot, keeping caches and what was set up on purpose.
    pub fn reset(&self) -> Result<(), String> {
        let created = self.created.lock().map(|mut c| std::mem::take(&mut *c));
        for path in created.unwrap_or_default() {
            if self.real_parents(&path, false)? {
                let _ = fs::remove_file(self.dir.join(&path));
            }
        }
        self.git(&["reset", "-q", "--hard", "HEAD"])?;
        let keep = self.keep.lock().map(|k| k.clone()).unwrap_or_default();
        let mut args = vec!["clean", "-q", "-f", "-d", "-x"];
        for pattern in &keep {
            args.extend(["-e", pattern]);
        }
        self.git(&args)?;
        Ok(())
    }

    /// Makes sure every folder leading to `path` is a real folder of the copy.
    /// With `create`, a symlink in the way is replaced; otherwise `false` says
    /// the path does not exist inside the copy.
    fn real_parents(&self, path: &str, create: bool) -> Result<bool, String> {
        let fail = |e: std::io::Error| format!("cannot write {path} in scratch copy: {e}");
        let parts: Vec<&str> = path.split('/').collect();
        if parts
            .iter()
            .any(|p| *p == ".." || p.contains('\\') && cfg!(windows))
        {
            return Err(format!("refusing the path {path}"));
        }
        let mut current = self.dir.clone();
        for part in &parts[..parts.len() - 1] {
            current.push(part);
            match fs::symlink_metadata(&current) {
                Ok(meta) if meta.is_dir() => continue,
                Ok(_) if create => fs::remove_file(&current).map_err(fail)?,
                Err(_) if create => {}
                _ => return Ok(false),
            }
            fs::create_dir(&current).map_err(fail)?;
        }
        Ok(true)
    }

    /// Writes (or removes) one file and gives it a new, strictly later timestamp,
    /// so that build tools which compare modification times always rebuild it.
    #[cfg_attr(not(unix), allow(unused_variables))]
    pub fn write(&self, path: &str, content: Option<&[u8]>, mode: &str) -> Result<(), String> {
        let target = self.dir.join(path);
        let fail = |e: std::io::Error| format!("cannot write {path} in scratch copy: {e}");
        let kind = |p: &Path| fs::symlink_metadata(p).ok().map(|m| m.file_type());
        let Some(content) = content else {
            // Behind a symlink, or a folder in this version: nothing to remove.
            if !self.real_parents(path, false)? || kind(&target).is_some_and(|k| k.is_dir()) {
                return Ok(());
            }
            return match fs::remove_file(&target) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(fail(e)),
                _ => Ok(()),
            };
        };
        self.real_parents(path, true)?;
        match kind(&target) {
            // Another version had a folder here.
            Some(k) if k.is_dir() => fs::remove_dir_all(&target).map_err(fail)?,
            // Never write through a symlink; replace it.
            Some(k) if k.is_symlink() => fs::remove_file(&target).map_err(fail)?,
            Some(_) => {}
            None => {
                if let Ok(mut created) = self.created.lock() {
                    created.push(path.to_string());
                }
            }
        }
        #[cfg(unix)]
        if mode == "120000" {
            let _ = fs::remove_file(&target);
            let destination = String::from_utf8_lossy(content).into_owned();
            return std::os::unix::fs::symlink(destination, &target).map_err(fail);
        }
        fs::write(&target, content).map_err(fail)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let bits = if mode == "100755" { 0o755 } else { 0o644 };
            fs::set_permissions(&target, fs::Permissions::from_mode(bits)).map_err(fail)?;
        }
        let stamp = SystemTime::now() + Duration::from_secs(SERIAL.fetch_add(1, Ordering::Relaxed));
        fs::File::options()
            .write(true)
            .open(&target)
            .and_then(|f| f.set_modified(stamp))
            .map_err(fail)
    }
}
