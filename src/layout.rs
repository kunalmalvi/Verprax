//! Tells a change of layout from a change of behaviour. Formatters and comment
//! edits touch many lines that no test could ever be written for.

use crate::classify::extension;
use crate::mutate::{self, Token};

/// One version of a file, analysed once.
pub struct Side<'a> {
    src: &'a [u8],
    path: &'a str,
    tokens: Vec<Token>,
    /// Each line, and whether a Python statement starts on it.
    lines: Vec<(usize, usize, bool)>,
}

impl<'a> Side<'a> {
    pub fn new(path: &'a str, src: &'a [u8]) -> Self {
        let tokens = mutate::tokenize(src, mutate::lang_of(path));
        let mut lines = Vec::new();
        let (mut at, mut depth, mut continued) = (0, 0i32, false);
        for line in src.split_inclusive(|&b| b == b'\n') {
            let code = |i: usize| tokens[at + i] != Token::Comment;
            // Indentation is meaning in Python, except inside brackets.
            let starts = depth == 0
                && !continued
                && tokens[at] != Token::Str
                && line
                    .iter()
                    .enumerate()
                    .any(|(i, b)| !b.is_ascii_whitespace() && code(i));
            lines.push((at, at + line.len(), starts));
            for (i, &byte) in line.iter().enumerate() {
                if tokens[at + i] == Token::Code {
                    depth += i32::from(matches!(byte, b'(' | b'[' | b'{'))
                        - i32::from(matches!(byte, b')' | b']' | b'}'));
                }
            }
            continued = line.trim_ascii().ends_with(b"\\");
            at += line.len();
        }
        Self {
            src,
            path,
            tokens,
            lines,
        }
    }

    /// The code on `count` lines from `first` (from zero) in one canonical
    /// layout, or `None` for a language whose layout is not understood.
    fn plain(&self, (first, count): (usize, usize)) -> Option<String> {
        let ext = extension(self.path);
        let ext = ext.as_str();
        let script = ["js", "mjs", "cjs", "ts", "mts", "cts"].contains(&ext);
        let python = ext == "py";
        let c_like = ["c", "h", "cc", "cpp", "hpp", "cxx"].contains(&ext);
        if !(script || python || c_like || ["go", "rs", "java", "cs"].contains(&ext)) {
            return None;
        }
        let mut out: Vec<u8> = Vec::new();
        // Whether each byte of `out` is code, as opposed to part of a string.
        let mut code: Vec<bool> = Vec::new();
        for &(start, end, starts) in self.lines.iter().skip(first).take(count) {
            let line = &self.src[start..end];
            // A directive ends where its line ends.
            if c_like && line.trim_ascii().starts_with(b"#") {
                return None;
            }
            if python && starts {
                // As written: a tab is not one space.
                let indent: String = line
                    .iter()
                    .take_while(|b| matches!(b, b' ' | b'\t'))
                    .map(|&b| if b == b'\t' { 't' } else { 's' })
                    .collect();
                for byte in format!("\n{indent}:").bytes() {
                    out.push(byte);
                    code.push(true);
                }
            }
            for (i, &byte) in line.iter().enumerate() {
                let token = self.tokens[start + i];
                if token == Token::Comment {
                    continue;
                }
                if token == Token::Code && byte.is_ascii_whitespace() {
                    // One space stands for any run of them, and for line breaks.
                    if code.last() == Some(&true) && !matches!(out.last(), Some(b' ')) {
                        // `return` on its own line returns nothing in a script.
                        let ends = [
                            b"return".as_slice(),
                            b"break",
                            b"continue",
                            b"throw",
                            b"yield",
                        ];
                        let restricted =
                            script && byte == b'\n' && ends.iter().any(|w| out.ends_with(w));
                        out.push(if restricted { b'\n' } else { b' ' });
                        code.push(true);
                    }
                    continue;
                }
                out.push(byte);
                code.push(token == Token::Code);
            }
        }
        Some(tidy(&out, &code, script, python))
    }
}

/// Whether two stretches of code differ only in comments, spacing, line wrapping
/// and the other things a formatter changes. `false` when unsure.
pub fn same_code(
    old: &Side,
    old_lines: (usize, usize),
    new: &Side,
    new_lines: (usize, usize),
) -> bool {
    match (old.plain(old_lines), new.plain(new_lines)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Whether the `;` that follows `before` does more than end a line: after
/// `return`, or as the empty body of `if (x);`.
fn means_something(before: &[u8], code: &[bool]) -> bool {
    let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    let ends_with_word = |text: &[u8], words: &[&str]| {
        let start = text.iter().rposition(|b| !word(b)).map_or(0, |i| i + 1);
        words.iter().any(|w| w.as_bytes() == &text[start..])
    };
    let before = before.trim_ascii_end();
    let words = [
        "return", "break", "continue", "throw", "yield", "else", "do",
    ];
    if ends_with_word(before, &words) {
        return true;
    }
    if !before.ends_with(b")") {
        return false;
    }
    let mut depth = 0;
    let open = (0..before.len()).rev().find(|&i| {
        if code[i] {
            depth += i32::from(before[i] == b')') - i32::from(before[i] == b'(');
        }
        depth == 0
    });
    // A condition that starts before these lines cannot be ruled out.
    open.is_none_or(|i| ends_with_word(before[..i].trim_ascii_end(), &["if", "while", "for"]))
}

/// Removes what only formatters care about from the canonical bytes.
fn tidy(out: &[u8], code: &[bool], script: bool, python: bool) -> String {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80;
    let mut keep = vec![true; out.len()];
    let mut bytes = out.to_vec();
    let next_code = |from: usize| (from..out.len()).find(|&j| !code[j] || out[j] != b' ');
    // Spaces that separate nothing.
    for i in 0..out.len() {
        if code[i] && out[i] == b' ' {
            let before = i.checked_sub(1).map(|j| out[j]);
            let after = out.get(i + 1).copied();
            let needed = matches!((before, after), (Some(a), Some(b))
                if word(a) && word(b) || a == b && matches!(a, b'+' | b'-'));
            keep[i] = needed;
        }
    }
    for i in 0..out.len() {
        if !code[i] {
            continue;
        }
        match out[i] {
            // A comma before a closing bracket, where others already separate
            // the items: `(x,)` is not `(x)`.
            b',' => {
                let closes = next_code(i + 1)
                    .is_some_and(|j| code[j] && matches!(out[j], b')' | b']' | b'}'))
                    // `[a,,]` has a hole in it.
                    && !out[..i].trim_ascii_end().ends_with(b",");
                if closes {
                    let mut depth = 0;
                    let another = (0..i).rev().take_while(|&j| {
                        if code[j] {
                            depth += i32::from(matches!(out[j], b')' | b']' | b'}'))
                                - i32::from(matches!(out[j], b'(' | b'[' | b'{'));
                        }
                        depth >= 0
                    });
                    let mut inner = 0;
                    let mut commas = 0;
                    for j in another {
                        if code[j] {
                            inner += i32::from(matches!(out[j], b')' | b']' | b'}'))
                                - i32::from(matches!(out[j], b'(' | b'[' | b'{'));
                            commas += i32::from(out[j] == b',' && inner == 0);
                        }
                    }
                    if commas > 0 {
                        keep[i] = false;
                    }
                }
            }
            // A semicolon a script would have supplied anyway.
            b';' if script => {
                let next = next_code(i + 1).map(|j| out[j]);
                let hazard = matches!(next, Some(b'(' | b'[' | b'`' | b'+' | b'-' | b'/'));
                let ends_line = out.get(i + 1).is_none_or(|b| matches!(b, b' ' | b'}'));
                if ends_line && !hazard && !means_something(&out[..i], &code[..i]) {
                    keep[i] = false;
                }
            }
            _ => {}
        }
    }
    // `'a'` and `"a"` are the same string in Python and scripts.
    if script || python {
        let mut i = 0;
        while i < out.len() {
            if !code[i]
                && out[i] == b'\''
                && let Some(end) = (i + 1..out.len()).find(|&j| out[j] == b'\'' && !code[j])
                && !out[i + 1..end].iter().any(|b| matches!(b, b'"' | b'\\'))
            {
                bytes[i] = b'"';
                bytes[end] = b'"';
                i = end + 1;
                continue;
            }
            i += 1;
        }
    }
    // A removed semicolon or comma can leave a space with nothing to separate.
    let kept: Vec<u8> = bytes
        .iter()
        .zip(&keep)
        .filter_map(|(&b, &k)| k.then_some(b))
        .collect();
    String::from_utf8_lossy(&kept).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(path: &str, old: &str, new: &str) -> bool {
        let all = |s: &str| (0, s.lines().count());
        let (a, b) = (
            Side::new(path, old.as_bytes()),
            Side::new(path, new.as_bytes()),
        );
        same_code(&a, all(old), &b, all(new))
    }

    #[test]
    fn formatting_and_comments_are_not_behaviour() {
        for (path, old, new) in [
            ("a.py", "x = 1  # noqa\n", "x = 1\n"),
            (
                "a.py",
                "def f(a, b):\n    return g(a, {'k': b})\n",
                "def f(\n    a,\n    b,\n):\n    # why\n    return g(a, {\"k\": b})\n",
            ),
            (
                "a.ts",
                "const f = (a) => {\n  return a + 'x'\n}\n",
                "const f = (a) => {\n  return a + \"x\";\n};\n",
            ),
            ("a.js", "call(a,b)\n", "call(\n  a,\n  b,\n);\n"),
            ("a.go", "x:=[]int{1,2}\n", "x := []int{\n\t1,\n\t2,\n}\n"),
            ("a.js", "go()\nif (a) stop()\n", "go();\nif (a) stop();\n"),
        ] {
            assert!(same(path, old, new), "{path}: {old:?} {new:?}");
        }
    }

    #[test]
    fn anything_that_could_change_behaviour_is() {
        for (path, old, new) in [
            ("a.py", "if a:\n    b()\n    c()\n", "if a:\n    b()\nc()\n"),
            ("a.py", "x = (a,)\n", "x = (a)\n"),
            ("a.py", "s = 'a b'\n", "s = 'ab'\n"),
            ("a.py", "return_x = 1\n", "return x = 1\n"),
            ("a.js", "return x\n", "return\nx\n"),
            ("a.js", "a = b;\n(c)()\n", "a = b\n(c)()\n"),
            ("a.js", "x = a + +b\n", "x = a++b\n"),
            ("a.js", "s = 'say \"hi\"'\n", "s = \"say \\\"hi\\\"\"\n"),
            (
                "a.c",
                "#define A 1\nint x = A;\n",
                "#define A 1 int x = A;\n",
            ),
            ("a.rb", "puts -a\n", "puts - a\n"),
            ("a.py", "x = 1\n", "x = 2  # noqa\n"),
            ("a.py", "if a:\n\t\tb()\n", "if a:\n  b()\n"),
            ("a.js", "if (x) go()\n", "if (x); go()\n"),
            ("a.js", "while (next()) use()\n", "while (next());\nuse()\n"),
            ("a.js", "return;\ngo()\n", "return go()\n"),
            ("a.js", "x = [1,,]\n", "x = [1,]\n"),
        ] {
            assert!(!same(path, old, new), "{path}: {old:?} {new:?}");
        }
    }
}
