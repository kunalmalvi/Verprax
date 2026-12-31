//! What the hooks remember between calls.
//!
//! `--mark` runs when a session starts and records where it started, so that
//! work the agent commits or pushes is still checked. `--hook` runs when the
//! agent is about to stop, and sends it back at most `ROUNDS` times in a row.

use crate::git::Repo;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

const ROUNDS: u32 = 3;
/// Session notes kept before the oldest are removed.
const KEPT: usize = 100;
/// How often a working hook shows that it is alive, and when it counts as dead.
const BEAT: Duration = Duration::from_millis(500);
const DEAD: Duration = Duration::from_secs(5);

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
/// session stays, since tools report a session start again after compaction and
/// some are asked at every prompt.
pub fn mark(dir: &Path, id: &str) -> Result<(), String> {
    let repo = Repo::discover(dir)?;
    let folder = repo.git_path("verprax")?;
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let file = folder.join(format!("{id}.base"));
    // Without a session id, one mark cannot be told from the next session's.
    if !file.exists() || id == "default" {
        let commit = repo.commit("HEAD").unwrap_or_else(|| "empty".into());
        fs::write(&file, commit).map_err(|e| e.to_string())?;
    }
    prune(&folder);
    Ok(())
}

/// Where the session started, if `--mark` ran.
pub fn since(dir: &Path, id: &str) -> Option<String> {
    let folder = Repo::discover(dir).ok()?.git_path("verprax").ok()?;
    let text = fs::read_to_string(folder.join(format!("{id}.base"))).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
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

/// Held while one hook works on a session. Tools that read each other's settings
/// can start two at once; the second must not judge the same work again.
#[derive(Debug)]
pub struct Lock {
    path: Option<PathBuf>,
    alive: Arc<AtomicBool>,
    beat: Option<std::thread::JoinHandle<()>>,
}

impl Lock {
    /// `None` when another hook is at work on this.
    fn take(path: PathBuf) -> Option<Self> {
        let alive = Arc::new(AtomicBool::new(true));
        for _ in 0..2 {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    let running = alive.clone();
                    // Refreshes the open file, so it can never bring back a removed one.
                    let beat = std::thread::spawn(move || {
                        while running.load(Ordering::Relaxed) {
                            let _ = file.set_modified(SystemTime::now());
                            std::thread::park_timeout(BEAT);
                        }
                    });
                    crate::sandbox::remove_when_gone(Some(&path));
                    return Some(Self {
                        path: Some(path),
                        alive,
                        beat: Some(beat),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let age = fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok());
                    if age.is_some_and(|a| a < DEAD) {
                        return None;
                    }
                    // Left by a hook that was killed.
                    let _ = fs::remove_file(&path);
                }
                Err(_) => break,
            }
        }
        // Where no lock can be written, checking twice beats not checking.
        Some(Self {
            path: None,
            alive,
            beat: None,
        })
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Relaxed);
        if let Some(beat) = self.beat.take() {
            beat.thread().unpark();
            let _ = beat.join();
        }
        if let Some(path) = &self.path {
            let _ = fs::remove_file(path);
            crate::sandbox::remove_when_gone(None);
        }
    }
}

impl Session {
    pub fn new(folder: PathBuf, id: String, continued: bool) -> Self {
        Self {
            folder,
            id,
            continued,
        }
    }

    fn file(&self, kind: &str) -> PathBuf {
        self.folder.join(format!("{}.{kind}", self.id))
    }

    pub fn lock(&self) -> Option<Lock> {
        let _ = fs::create_dir_all(&self.folder);
        Lock::take(self.file("running"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_an_agent_back_a_limited_number_of_times() {
        let temp = crate::sandbox::TempDir::new().unwrap();
        let s = Session::new(temp.0.join("v"), "one".into(), false);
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
    fn only_one_hook_works_on_a_session_at_a_time() {
        let temp = crate::sandbox::TempDir::new().unwrap();
        let s = Session::new(temp.0.join("v"), "one".into(), false);
        let first = s.lock().expect("free");
        assert!(s.lock().is_none(), "taken");
        drop(first);
        let again = s.lock().expect("freed");
        drop(again);
        assert!(!temp.0.join("v/one.running").exists());
    }

    #[test]
    fn a_lock_left_behind_is_taken_over() {
        let temp = crate::sandbox::TempDir::new().unwrap();
        let s = Session::new(temp.0.join("v"), "one".into(), false);
        drop(s.lock());
        let file = fs::File::create(temp.0.join("v/one.running")).unwrap();
        file.set_modified(SystemTime::now() - DEAD - BEAT).unwrap();
        assert!(s.lock().is_some());
    }
}
