use crate::time::now_rfc3339;
use std::io::Write;
use std::sync::atomic::{AtomicU8, Ordering};

const LEVEL_ERROR: u8 = 1;
const LEVEL_WARN: u8 = 2;
const LEVEL_INFO: u8 = 3;
const LEVEL_DEBUG: u8 = 4;

static MAX_LEVEL: AtomicU8 = AtomicU8::new(LEVEL_INFO);

/// Initializes stderr-only structured logger (keeps MCP STDIO stdout 100% clean).
pub fn init_from_env() {
    let raw = std::env::var("VERPRAX_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .unwrap_or_else(|_| "info".into())
        .to_ascii_lowercase();
    let lvl = if raw.contains("off") || raw.contains("none") {
        0
    } else if raw.contains("debug") || raw.contains("trace") {
        LEVEL_DEBUG
    } else if raw.contains("warn") {
        LEVEL_WARN
    } else if raw.contains("error") {
        LEVEL_ERROR
    } else {
        LEVEL_INFO
    };
    MAX_LEVEL.store(lvl, Ordering::Relaxed);
}

fn emit(level: u8, tag: &str, msg: &str) {
    if level <= MAX_LEVEL.load(Ordering::Relaxed) {
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(stderr, "{} [{tag}] verprax: {msg}", now_rfc3339());
    }
}

pub fn error(msg: &str) {
    emit(LEVEL_ERROR, "ERROR", msg);
}

pub fn warn(msg: &str) {
    emit(LEVEL_WARN, "WARN", msg);
}

pub fn info(msg: &str) {
    emit(LEVEL_INFO, "INFO", msg);
}

pub fn debug(msg: &str) {
    emit(LEVEL_DEBUG, "DEBUG", msg);
}
