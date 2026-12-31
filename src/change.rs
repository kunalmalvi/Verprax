//! The change under test, cut into units that can be applied or withheld one by one.

use crate::classify::{self, Kind};
use crate::diff::{self, Hunk};
use crate::git::{Entry, Repo};
use crate::harness;
use crate::mutate::{self, Lang, Token};
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct Change {
    pub entry: Entry,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
    /// Empty when the file can only be applied as a whole (binary, mode, symlink).
    pub hunks: Vec<Hunk>,
    /// One entry per unit. Rust files can mix source and test units.
    pub kinds: Vec<Kind>,
}

impl Change {
    pub fn path(&self) -> &str {
        &self.entry.path
    }

    /// File content and mode for a selection of units; `None` means "no file".
    pub fn content(&self, applied: impl Fn(usize) -> bool) -> (Option<Vec<u8>>, &str) {
        let total = self.kinds.len();
        let on = (0..total).filter(|&i| applied(i)).count();
        let e = &self.entry;
        if on == total {
            ((!e.deleted()).then(|| self.new.clone()), &e.new_mode)
        } else if on == 0 {
            ((!e.added()).then(|| self.old.clone()), &e.old_mode)
        } else {
            let mode = if e.deleted() {
                &e.old_mode
            } else {
                &e.new_mode
            };
            (
                Some(diff::splice(&self.old, &self.new, &self.hunks, applied)),
                mode,
            )
        }
    }

    pub fn is_binary(&self) -> bool {
        self.hunks.is_empty()
    }

    /// A newly added test file, for tests of the rules that read changes.
    #[cfg(test)]
    pub fn added(path: &str, content: &str) -> Self {
        Self {
            entry: Entry {
                path: path.into(),
                old_mode: "000000".into(),
                new_mode: "100644".into(),
                old_oid: String::new(),
                new_oid: String::new(),
            },
            old: Vec::new(),
            new: content.into(),
            hunks: vec![Hunk {
                old_start: 0,
                old_len: 0,
                new_start: 1,
                new_len: content.lines().count(),
            }],
            kinds: vec![Kind::Test],
        }
    }
}

fn indent(line: &[u8]) -> Option<usize> {
    let width = line
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count();
    (!line[width..].trim_ascii().is_empty()).then_some(width)
}

fn words(lines: &[&[u8]]) -> HashSet<String> {
    lines
        .iter()
        .flat_map(|l| l.split(|b| !(b.is_ascii_alphanumeric() || *b == b'_')))
        .filter(|w| !w.is_empty())
        .map(|w| String::from_utf8_lossy(w).into_owned())
        .collect()
}

/// For each line: whether it starts inside a string or comment, and how many
/// brackets are open there. A block may only be cut where neither would break it.
fn line_states(src: &[u8], lang: Lang) -> Vec<(bool, i32)> {
    let tokens = mutate::tokenize(src, lang);
    let mut states = Vec::new();
    let (mut depth, mut offset) = (0, 0);
    for line in diff::lines(src) {
        let inside = offset > 0 && tokens[offset - 1] != Token::Code;
        states.push((inside, depth));
        for (i, &b) in line.iter().enumerate() {
            if tokens[offset + i] == Token::Code {
                match b {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' => depth -= 1,
                    _ => {}
                }
            }
        }
        offset += line.len();
    }
    states
}

/// Splits a new block into its blank-line separated parts, so that each new
/// function or paragraph is proven (or not) on its own. When the block also
/// replaces old lines, they stay with the part that resembles them most.
fn split_block(
    hunk: Hunk,
    old: &[&[u8]],
    new: &[&[u8]],
    boundaries: &[usize],
    states: &[(bool, i32)],
) -> Vec<Hunk> {
    if hunk.new_len < 2 {
        return vec![hunk];
    }
    let first = hunk.new_index();
    let end = (first + hunk.new_len).min(new.len());
    let Some(outer) = new[first..end].iter().filter_map(|l| indent(l)).min() else {
        return vec![hunk];
    };
    let continues = |line: &[u8]| {
        let t = line.trim_ascii_start();
        [
            &b"}"[..],
            b")",
            b"]",
            b"else",
            b"elif",
            b"except",
            b"finally",
            b"catch",
            b"end",
        ]
        .iter()
        .any(|p| t.starts_with(p))
    };
    let mut cuts = vec![first];
    let mut has_code = false;
    for i in first..end {
        let line = new[i];
        let paragraph = i > first
            && indent(new[i - 1]).is_none()
            && indent(line) == Some(outer)
            && !states[i].0
            && states[i].1 == states[first].1
            && !continues(line);
        // Tests appended to a Rust file must stay separable from the code above them.
        let region = i > first && boundaries.contains(&(i + 1));
        if (paragraph && has_code) || region {
            cuts.push(i);
            has_code = false;
        }
        has_code |= indent(line).is_some();
    }
    cuts.push(end);
    if cuts.len() == 2 {
        return vec![hunk];
    }
    let parts: Vec<(usize, usize)> = cuts.windows(2).map(|w| (w[0], w[1])).collect();
    let at = hunk.old_index();
    let carrier = (hunk.old_len > 0).then(|| {
        let replaced = words(&old[at.min(old.len())..(at + hunk.old_len).min(old.len())]);
        (0..parts.len())
            .max_by_key(|&i| {
                words(&new[parts[i].0..parts[i].1])
                    .intersection(&replaced)
                    .count()
            })
            .unwrap_or(0)
    });
    parts
        .iter()
        .enumerate()
        .map(|(i, &(from, to))| {
            let (old_start, old_len) = match carrier {
                Some(c) if i == c => (hunk.old_start, hunk.old_len),
                Some(c) if i > c => (at + hunk.old_len, 0),
                Some(_) => (at, 0),
                None => (hunk.old_start, 0),
            };
            Hunk {
                old_start,
                old_len,
                new_start: from + 1,
                new_len: to - from,
            }
        })
        .collect()
}

/// Files larger than this are left as they are and named in the report.
const LARGEST_PROBED: u64 = 2 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct Loaded {
    pub changes: Vec<Change>,
    /// What was deliberately not examined.
    pub notes: Vec<String>,
}

pub fn load(repo: &Repo, base: &str, head: &str, test_globs: &[String]) -> Result<Loaded, String> {
    let mut out = Vec::new();
    let mut large = Vec::new();
    let mut submodules = Vec::new();
    for entry in repo.changed(base, head)? {
        // Submodules are pointers to other repositories; there is nothing to probe.
        if entry.old_mode == "160000" || entry.new_mode == "160000" {
            submodules.push(entry.path);
            continue;
        }
        // Caches that a project forgot to ignore are not part of the change.
        if entry.path.ends_with(".pyc")
            || entry
                .path
                .split('/')
                .any(|s| s == "__pycache__" || s == "node_modules")
        {
            continue;
        }
        let too_big = |oid: &str| repo.blob_size(oid).is_ok_and(|n| n > LARGEST_PROBED);
        if (!entry.added() && too_big(&entry.old_oid))
            || (!entry.deleted() && too_big(&entry.new_oid))
        {
            large.push(entry.path);
            continue;
        }
        let old = if entry.added() {
            Vec::new()
        } else {
            repo.blob(&entry.old_oid)?
        };
        let new = if entry.deleted() {
            Vec::new()
        } else {
            repo.blob(&entry.new_oid)?
        };
        // Verprax's own hook files, as `init` wrote them, are not the change.
        if harness::is_ours(&entry.path, &old, &new) {
            continue;
        }
        // Verprax's own report from an earlier run is not part of the change.
        if new.starts_with(b"<!doctype html>")
            && new.windows(16).take(2048).any(|w| w == b"<title>Verprax: ")
        {
            continue;
        }
        let mut kind = classify::classify(&entry.path, test_globs);
        let content = if entry.deleted() { &old } else { &new };
        let script = classify::extension(&entry.path).is_empty()
            && (content.starts_with(b"#!") || entry.new_mode == "100755");
        if (kind == Kind::Config && script)
            || (kind == Kind::Test
                && classify::only_named_like_a_test(&entry.path, content)
                && !test_globs
                    .iter()
                    .any(|g| classify::glob_match(g, &entry.path)))
        {
            kind = Kind::Source;
        }
        let symlink = entry.old_mode == "120000" || entry.new_mode == "120000";
        let mut hunks = if symlink {
            Vec::new()
        } else {
            diff::parse_hunks(&repo.patch(base, head, &entry.path)?).unwrap_or_default()
        };

        let rust_source = kind == Kind::Source && classify::extension(&entry.path) == "rs";
        let regions = |bytes: &[u8]| {
            if rust_source {
                classify::rust_test_regions(bytes)
            } else {
                Vec::new()
            }
        };
        let (region_old, region_new) = (regions(&old), regions(&new));
        // Lines where a test module starts or has just ended.
        let boundaries: Vec<usize> = region_new
            .iter()
            .flat_map(|&(from, to)| [from, to + 1])
            .collect();
        if kind == Kind::Source {
            let (before, after) = (diff::lines(&old), diff::lines(&new));
            let states = line_states(&new, mutate::lang_of(&entry.path));
            hunks = hunks
                .into_iter()
                .flat_map(|h| split_block(h, &before, &after, &boundaries, &states))
                .collect();
        }

        let new_lines = diff::lines(&new);
        let kinds = if hunks.is_empty() {
            vec![kind]
        } else {
            hunks
                .iter()
                .map(|h| {
                    let inside = |regions: &[(usize, usize)], line: usize| {
                        regions
                            .iter()
                            .any(|&(from, to)| (from..=to).contains(&line))
                    };
                    let in_tests = if h.new_len > 0 {
                        let start = h.new_index();
                        let code = (start..start + h.new_len)
                            .find(|&i| new_lines.get(i).is_some_and(|l| indent(l).is_some()));
                        inside(&region_new, code.unwrap_or(start) + 1)
                    } else {
                        inside(&region_old, h.old_start)
                    };
                    if in_tests { Kind::Test } else { kind }
                })
                .collect()
        };
        out.push(Change {
            entry,
            old,
            new,
            hunks,
            kinds,
        });
    }
    let mut notes = Vec::new();
    if !large.is_empty() {
        notes.push(format!("Not probed (over 2 MB): {}", large.join(", ")));
    }
    if !submodules.is_empty() {
        notes.push(format!(
            "Submodule changes are not probed: {}",
            submodules.join(", ")
        ));
    }
    Ok(Loaded {
        changes: out,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_new_functions_apart() {
        let new = b"def a():\n    return 1\n\n\n@dec\ndef b():\n    x = 1\n\n    return x\n";
        let lines = diff::lines(new);
        let whole = Hunk {
            old_start: 0,
            old_len: 0,
            new_start: 1,
            new_len: lines.len(),
        };
        let parts = split_block(whole, &[], &lines, &[], &line_states(new, Lang::Hash));
        assert_eq!(
            parts
                .iter()
                .map(|h| (h.new_start, h.new_len))
                .collect::<Vec<_>>(),
            vec![(1, 4), (5, 5)]
        );
        assert_eq!(diff::splice(b"", new, &parts, |_| true), new);
    }

    #[test]
    fn never_cuts_inside_a_string_or_a_bracket() {
        let new = b"HELP = \"\"\"\none\n\ntwo\n\"\"\"\n\nITEMS = [\n\n1,\n\n2]\n";
        let lines = diff::lines(new);
        let whole = Hunk {
            old_start: 0,
            old_len: 0,
            new_start: 1,
            new_len: lines.len(),
        };
        let parts = split_block(whole, &[], &lines, &[], &line_states(new, Lang::Hash));
        assert_eq!(
            parts.iter().map(|h| h.new_start).collect::<Vec<_>>(),
            vec![1, 7]
        );
    }

    #[test]
    fn keeps_replaced_lines_with_the_part_that_rewrote_them() {
        let old = b"import x\ndef total(items):\n    return sum(items)\n# end\n";
        let new = b"import x\ndef fee(a):\n    return 5\n\ndef total(items):\n    return sum(items) + fee(1)\n\ndef extra():\n    pass\n# end\n";
        let (o, n) = (diff::lines(old), diff::lines(new));
        let hunk = Hunk {
            old_start: 2,
            old_len: 2,
            new_start: 2,
            new_len: 8,
        };
        let parts = split_block(hunk, &o, &n, &[], &line_states(new, Lang::Hash));
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1].old_len, 2);
        assert_eq!(diff::splice(old, new, &parts, |_| true), new);
        assert_eq!(diff::splice(old, new, &parts, |_| false), old);
        assert_eq!(
            diff::splice(old, new, &parts, |i| i != 1),
            b"import x\ndef fee(a):\n    return 5\n\ndef total(items):\n    return sum(items)\ndef extra():\n    pass\n# end\n"
        );
    }
}
