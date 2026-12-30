//! Zero-context hunks and exact reconstruction of any subset of them.
//!
//! Reverting a hunk never goes through `git apply`: the file is rebuilt from the
//! old and new contents, so a revert cannot fail to apply or land on the wrong line.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
}

impl Hunk {
    /// Zero-based index of the first old line the hunk replaces.
    pub fn old_index(&self) -> usize {
        if self.old_len == 0 {
            self.old_start
        } else {
            self.old_start.saturating_sub(1)
        }
    }

    /// Zero-based index of the first new line the hunk introduces.
    pub fn new_index(&self) -> usize {
        if self.new_len == 0 {
            self.new_start
        } else {
            self.new_start.saturating_sub(1)
        }
    }

    /// `L12`, `L12-18` or `-L12` (removal) for reports.
    pub fn label(&self) -> String {
        match (self.new_len, self.old_len) {
            (0, 1) => format!("-L{}", self.old_start),
            (0, n) => format!("-L{}-{}", self.old_start, self.old_start + n - 1),
            (1, _) => format!("L{}", self.new_start),
            (n, _) => format!("L{}-{}", self.new_start, self.new_start + n - 1),
        }
    }
}

fn range(s: &str) -> Option<(usize, usize)> {
    match s.split_once(',') {
        Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    }
}

/// Parses the hunk headers of a `-U0` patch. Returns `None` for binary files.
pub fn parse_hunks(patch: &[u8]) -> Option<Vec<Hunk>> {
    let mut hunks = Vec::new();
    for line in patch.split(|b| *b == b'\n') {
        if line.starts_with(b"Binary files ") || line.starts_with(b"GIT binary patch") {
            return None;
        }
        if !line.starts_with(b"@@ -") {
            continue;
        }
        let line = String::from_utf8_lossy(line);
        let mut parts = line.split_whitespace().skip(1);
        let old = range(parts.next()?.strip_prefix('-')?)?;
        let new = range(parts.next()?.strip_prefix('+')?)?;
        hunks.push(Hunk {
            old_start: old.0,
            old_len: old.1,
            new_start: new.0,
            new_len: new.1,
        });
    }
    Some(hunks)
}

/// Lines with their terminators, so CRLF and a missing final newline survive.
pub fn lines(bytes: &[u8]) -> Vec<&[u8]> {
    bytes.split_inclusive(|b| *b == b'\n').collect()
}

/// Rebuilds a file with only the hunks for which `applied(index)` is true.
pub fn splice(old: &[u8], new: &[u8], hunks: &[Hunk], applied: impl Fn(usize) -> bool) -> Vec<u8> {
    let old = lines(old);
    let new = lines(new);
    let mut out = Vec::new();
    let mut cursor = 0;
    for (i, h) in hunks.iter().enumerate() {
        let start = h.old_index().min(old.len());
        for line in old.iter().take(start).skip(cursor) {
            out.extend_from_slice(line);
        }
        let (source, from, len) = if applied(i) {
            (&new, h.new_index(), h.new_len)
        } else {
            (&old, start, h.old_len)
        };
        for line in source.iter().skip(from).take(len) {
            out.extend_from_slice(line);
        }
        cursor = cursor.max(start + h.old_len);
    }
    for line in old.iter().skip(cursor) {
        out.extend_from_slice(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &[u8] = b"a\nb\nc\nd\n";
    const NEW: &[u8] = b"a\nB\nc\nd\ne\n";

    fn hunks() -> Vec<Hunk> {
        parse_hunks(b"@@ -2 +2 @@\n-b\n+B\n@@ -4,0 +5 @@\n+e\n").unwrap()
    }

    #[test]
    fn applies_every_subset_exactly() {
        let h = hunks();
        assert_eq!(splice(OLD, NEW, &h, |_| true), NEW);
        assert_eq!(splice(OLD, NEW, &h, |_| false), OLD);
        assert_eq!(splice(OLD, NEW, &h, |i| i == 0), b"a\nB\nc\nd\n");
        assert_eq!(splice(OLD, NEW, &h, |i| i == 1), b"a\nb\nc\nd\ne\n");
    }

    #[test]
    fn handles_removals_and_missing_final_newline() {
        let h = parse_hunks(b"@@ -2 +1,0 @@\n-b\n").unwrap();
        assert_eq!(splice(b"a\nb\nc", b"a\nc", &h, |_| true), b"a\nc");
        assert_eq!(splice(b"a\nb\nc", b"a\nc", &h, |_| false), b"a\nb\nc");
    }

    #[test]
    fn splits_insertions_at_one_point() {
        let two = [
            Hunk {
                old_start: 0,
                old_len: 0,
                new_start: 1,
                new_len: 1,
            },
            Hunk {
                old_start: 0,
                old_len: 0,
                new_start: 2,
                new_len: 1,
            },
        ];
        assert_eq!(splice(b"", b"x\ny\n", &two, |i| i == 1), b"y\n");
    }

    #[test]
    fn detects_binary_patches() {
        assert!(parse_hunks(b"Binary files a/x and b/x differ\n").is_none());
    }
}
