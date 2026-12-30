use crate::time::now_filename_stamp;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static BACKUP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Normalizes a relative or display path to forward slashes (`/`) across Linux, macOS, and Windows.
pub fn normalize_rel_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Resolves the OS-local Verprax data directory without external `dirs` crate.
/// Priority: `VERPRAX_DATA_DIR` -> `VERPRAX_DB_PATH` parent -> OS local app-data directory.
pub fn default_data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("VERPRAX_DATA_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(legacy) = std::env::var("VERPRAX_DB_PATH") {
        let trimmed = legacy.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            return if p.extension().is_some() {
                p.parent().map(Path::to_path_buf).unwrap_or(p)
            } else {
                p
            };
        }
    }
    #[cfg(target_os = "windows")]
    if let Ok(local) = std::env::var("LOCALAPPDATA")
        && !local.trim().is_empty()
    {
        return PathBuf::from(local).join("verprax");
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("verprax");
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("verprax");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("verprax");
    }
    PathBuf::from(".verprax-data")
}

/// Atomically writes `bytes` to `target` via temporary file + `sync_all()` + `rename()`.
pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let seq = BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.tmp.{}.{}",
        target.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id(),
        seq
    );
    let tmp_path = target.with_file_name(tmp_name);
    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    if let Err(err) = fs::rename(&tmp_path, target) {
        // On Windows rename cannot replace an existing file cleanly in some cases
        if target.exists() {
            let _ = fs::remove_file(target);
            if let Err(err2) = fs::rename(&tmp_path, target) {
                let _ = fs::remove_file(&tmp_path);
                return Err(err2);
            }
        } else {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    }
    Ok(())
}

/// Generates a guaranteed-unique timestamped backup path (millisecond + monotonic counter).
pub fn unique_backup_path(original: &Path) -> PathBuf {
    let stamp = now_filename_stamp();
    let seq = BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        "{}.verprax.bak.{stamp}-{seq}",
        original.file_name().unwrap_or_default().to_string_lossy()
    );
    original.with_file_name(name)
}

/// Cross-process advisory lock file guard using atomic `create_new`.
#[derive(Debug)]
pub struct FileLockGuard {
    path: PathBuf,
}

impl FileLockGuard {
    pub fn acquire(lock_path: &Path, timeout_ms: u64) -> io::Result<Self> {
        if let Some(parent) = lock_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let start = std::time::Instant::now();
        loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(lock_path)
            {
                Ok(mut f) => {
                    let _ = writeln!(f, "{}", std::process::id());
                    return Ok(Self {
                        path: lock_path.to_path_buf(),
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    // Recover stale lock files immediately if owning PID is gone (Unix) or older than 30s
                    let owner_dead = is_lock_owner_dead(lock_path);
                    let aged_out = fs::metadata(lock_path)
                        .and_then(|m| m.modified())
                        .and_then(|t| t.elapsed().map_err(io::Error::other))
                        .is_ok_and(|age| age.as_secs() > 30);
                    if owner_dead || aged_out {
                        let _ = fs::remove_file(lock_path);
                        continue;
                    }
                    if start.elapsed().as_millis() as u64 >= timeout_ms {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!("timed out acquiring lock '{}'", lock_path.display()),
                        ));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn is_lock_owner_dead(lock_path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        if Path::new("/proc").is_dir()
            && let Ok(raw) = fs::read_to_string(lock_path)
            && let Ok(pid) = raw.trim().parse::<u32>()
            && pid > 0
        {
            return !Path::new(&format!("/proc/{pid}")).exists();
        }
    }
    let _ = lock_path;
    false
}
