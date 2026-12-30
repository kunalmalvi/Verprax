//! Disposable copies of the repository. All experiments happen here.

use crate::git::{self, Repo};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static SERIAL: AtomicU64 = AtomicU64::new(1);

/// A private directory that is deleted on drop. Removal never follows symlinks.
#[derive(Debug)]
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "verprax-{}-{nanos}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(&path)
            .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug)]
pub struct Sandbox {
    pub dir: PathBuf,
    /// Directory the test command runs in, mirroring where verprax was started.
    pub cwd: PathBuf,
    pub log: PathBuf,
    _temp: TempDir,
}

fn link_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(from, to);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_dir(from, to);
}

impl Sandbox {
    /// `required` links must work; `optional` ones are skipped if they cannot be made.
    pub fn create(
        repo: &Repo,
        tree: &str,
        required: &[String],
        optional: &[String],
    ) -> Result<Self, String> {
        let temp = TempDir::new()?;
        let dir = temp.0.join("w");
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        repo.export(tree, &dir, &temp.0)?;

        let cwd = dir.join(&repo.prefix);
        fs::create_dir_all(&cwd).map_err(|e| e.to_string())?;
        let sandbox = Self {
            cwd,
            dir,
            log: temp.0.join("output.log"),
            _temp: temp,
        };
        let mut init = git::command(&sandbox.dir);
        init.args(["init", "-q"]);
        git::output(init)?;
        sandbox.git(&["add", "-A", "-f"])?;
        sandbox.git(&[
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
            "snapshot",
        ])?;

        let mut excluded = String::new();
        let links = required
            .iter()
            .map(|l| (l, true))
            .chain(optional.iter().map(|l| (l, false)));
        for (link, needed) in links {
            let relative = Path::new(link);
            if relative.is_absolute() || link.split(['/', '\\']).any(|s| s == "..") {
                return Err(format!(
                    "--link must be a path inside the repository: {link}"
                ));
            }
            let (from, to) = (repo.root.join(relative), sandbox.dir.join(relative));
            if !from.exists() {
                return Err(format!("--link {link}: no such directory"));
            }
            // An exported submodule leaves an empty directory behind.
            let _ = fs::remove_dir(&to);
            if fs::symlink_metadata(&to).is_ok() {
                continue;
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            if let Err(e) = link_dir(&from, &to) {
                if needed {
                    return Err(format!(
                        "cannot link {link}: {e} (install it with --setup instead)"
                    ));
                }
                continue;
            }
            excluded.push_str(&format!("/{}\n", link.trim_end_matches('/')));
        }
        let info = sandbox.dir.join(".git/info");
        fs::create_dir_all(&info).map_err(|e| e.to_string())?;
        fs::write(info.join("exclude"), excluded).map_err(|e| e.to_string())?;
        Ok(sandbox)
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

    /// Restores the snapshot. Ignored files (build caches) are kept.
    pub fn reset(&self) -> Result<(), String> {
        self.git(&["reset", "-q", "--hard", "HEAD"])?;
        self.git(&["clean", "-q", "-f", "-d"])?;
        Ok(())
    }

    /// Writes (or removes) one file and gives it a new, strictly later timestamp,
    /// so that build tools which compare modification times always rebuild it.
    #[cfg_attr(not(unix), allow(unused_variables))]
    pub fn write(&self, path: &str, content: Option<&[u8]>, mode: &str) -> Result<(), String> {
        let target = self.dir.join(path);
        let fail = |e: std::io::Error| format!("cannot write {path} in scratch copy: {e}");
        let Some(content) = content else {
            // The path may be a folder in this version; then there is no file to remove.
            if fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
                return Ok(());
            }
            return match fs::remove_file(&target) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(fail(e)),
                _ => Ok(()),
            };
        };
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(fail)?;
        }
        // Another version had a folder here. It is empty of tracked files by now.
        if fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
            fs::remove_dir_all(&target).map_err(fail)?;
        }
        // Never write through a symlink that the repository may contain.
        if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
            fs::remove_file(&target).map_err(fail)?;
        }
        #[cfg(unix)]
        if mode == "120000" {
            let _ = fs::remove_file(&target);
            let link = String::from_utf8_lossy(content).into_owned();
            return std::os::unix::fs::symlink(link, &target).map_err(fail);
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
