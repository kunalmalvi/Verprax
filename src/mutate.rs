//! A light lexer (code, string, comment) and small, syntax-preserving mutations.

use crate::classify::extension;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    CLike,
    Rust,
    /// `#` comments: Python, Ruby, shell, Elixir.
    Hash,
    /// `--` comments: SQL, Lua, Haskell.
    Dash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Code,
    Str,
    Comment,
}

pub fn lang_of(path: &str) -> Lang {
    match extension(path).as_str() {
        "rs" => Lang::Rust,
        "py" | "rb" | "sh" | "bash" | "ex" | "exs" | "r" | "jl" | "ps1" => Lang::Hash,
        "sql" | "lua" | "hs" => Lang::Dash,
        _ => Lang::CLike,
    }
}

/// Languages where operator swaps are meaningful.
pub fn can_mutate(path: &str) -> bool {
    [
        "rs", "py", "js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts", "go", "java", "kt",
        "scala", "rb", "php", "c", "h", "cc", "cpp", "hpp", "cxx", "cs", "swift", "ex", "exs",
        "dart",
    ]
    .contains(&extension(path).as_str())
}

/// Classifies every byte of a file.
pub fn tokenize(src: &[u8], lang: Lang) -> Vec<Token> {
    let n = src.len();
    let mut out = vec![Token::Code; n];
    let at = |i: usize, pat: &[u8]| src[i..].starts_with(pat);
    let find =
        |from: usize, pat: &[u8]| (from..n).find(|&j| at(j, pat)).map_or(n, |j| j + pat.len());
    let mut i = 0;
    while i < n {
        let c = src[i];
        let line_comment = match lang {
            Lang::CLike | Lang::Rust => at(i, b"//"),
            Lang::Hash => c == b'#',
            Lang::Dash => at(i, b"--"),
        };
        let (end, kind) = if line_comment {
            (
                (i..n).find(|&j| src[j] == b'\n').unwrap_or(n),
                Token::Comment,
            )
        } else if matches!(lang, Lang::CLike | Lang::Rust) && at(i, b"/*") {
            (find(i + 2, b"*/"), Token::Comment)
        } else if lang == Lang::Hash && (at(i, b"\"\"\"") || at(i, b"'''")) {
            // A triple-quoted string that opens a line is a docstring.
            let opens_line = src[..i]
                .iter()
                .rev()
                .take_while(|&&b| b != b'\n')
                .all(u8::is_ascii_whitespace);
            let kind = if opens_line {
                Token::Comment
            } else {
                Token::Str
            };
            (find(i + 3, &src[i..i + 3]), kind)
        } else if lang == Lang::Rust && c == b'r' && matches!(src.get(i + 1), Some(b'"' | b'#')) {
            let hashes = src[i + 1..].iter().take_while(|&&b| b == b'#').count();
            if src.get(i + 1 + hashes) == Some(&b'"') {
                let mut close = vec![b'"'];
                close.resize(hashes + 1, b'#');
                (find(i + 2 + hashes, &close), Token::Str)
            } else {
                (i + 1, Token::Code)
            }
        } else if lang == Lang::Rust && c == b'\'' {
            // `'a'` is a character; `'a` is a lifetime.
            let escaped = src.get(i + 1) == Some(&b'\\');
            let width = src.get(i + 1).map_or(1, |&b| match b {
                0xF0.. => 4,
                0xE0.. => 3,
                0xC0.. => 2,
                _ => 1,
            });
            if escaped {
                (find(i + 3, b"'"), Token::Str)
            } else if src.get(i + 1 + width) == Some(&b'\'') {
                (i + 2 + width, Token::Str)
            } else {
                (i + 1, Token::Code)
            }
        } else if c == b'"'
            || (c == b'\'' && lang != Lang::Rust)
            || (c == b'`' && lang == Lang::CLike)
        {
            let mut j = i + 1;
            while j < n && src[j] != c && (c == b'`' || src[j] != b'\n') {
                j += if src[j] == b'\\' { 2 } else { 1 };
            }
            ((j + 1).min(n), Token::Str)
        } else {
            (i + 1, Token::Code)
        };
        let end = end.clamp(i + 1, n);
        out[i..end].fill(kind);
        i = end;
    }
    out
}

/// Byte offset of the start of each line, plus the file length.
fn line_offsets(src: &[u8]) -> Vec<usize> {
    let mut out = vec![0];
    out.extend(
        src.iter()
            .enumerate()
            .filter_map(|(i, &b)| (b == b'\n').then_some(i + 1)),
    );
    if out.last() != Some(&src.len()) {
        out.push(src.len());
    }
    out
}

/// True when the zero-based line range holds only comments and blank space.
pub fn only_comments(src: &[u8], tokens: &[Token], first: usize, count: usize) -> bool {
    let offsets = line_offsets(src);
    let start = offsets.get(first).copied().unwrap_or(src.len());
    let end = offsets.get(first + count).copied().unwrap_or(src.len());
    (start..end).all(|i| src[i].is_ascii_whitespace() || tokens[i] == Token::Comment)
}

#[derive(Debug, Clone)]
pub struct Mutant {
    /// One-based line number in the new file.
    pub line: usize,
    pub from: String,
    pub to: String,
    offset: usize,
    priority: u8,
}

impl Mutant {
    pub fn apply(&self, src: &[u8]) -> Vec<u8> {
        let mut out = src[..self.offset].to_vec();
        out.extend_from_slice(self.to.as_bytes());
        out.extend_from_slice(&src[self.offset + self.from.len()..]);
        out
    }
}

/// Space-delimited operators only, which leaves generics, arrows and unary signs alone.
const OPERATORS: &[(&str, &str, u8)] = &[
    ("===", "!==", 0),
    ("!==", "===", 0),
    ("==", "!=", 0),
    ("!=", "==", 0),
    ("<=", "<", 0),
    (">=", ">", 0),
    ("<", "<=", 0),
    (">", ">=", 0),
    ("&&", "||", 1),
    ("||", "&&", 1),
    ("and", "or", 1),
    ("or", "and", 1),
    ("+", "-", 3),
    ("-", "+", 3),
    ("*", "/", 3),
];

const WORDS: &[(&str, &str)] = &[
    ("true", "false"),
    ("false", "true"),
    ("True", "False"),
    ("False", "True"),
];

fn ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Up to two mutants per line for the zero-based line range.
pub fn mutants(src: &[u8], tokens: &[Token], first: usize, count: usize) -> Vec<Mutant> {
    let offsets = line_offsets(src);
    let mut out = Vec::new();
    for line in first..first + count {
        let (Some(&start), Some(&end)) = (offsets.get(line), offsets.get(line + 1)) else {
            break;
        };
        let mut found: Vec<Mutant> = Vec::new();
        let mut push = |offset: usize, from: &str, to: String, priority: u8| {
            found.push(Mutant {
                line: line + 1,
                from: from.to_string(),
                to,
                offset,
                priority,
            });
        };
        let mut i = start;
        while i < end {
            if tokens[i] != Token::Code {
                i += 1;
                continue;
            }
            let rest = &src[i..end];
            let spaced = i > 0 && src[i - 1] == b' ';
            if let Some((from, to, priority)) = OPERATORS.iter().find(|(from, _, _)| {
                spaced && rest.starts_with(from.as_bytes()) && rest.get(from.len()) == Some(&b' ')
            }) {
                push(i, from, (*to).to_string(), *priority);
                i += from.len();
                continue;
            }
            let word_start = i == 0 || (!ident(src[i - 1]) && src[i - 1] != b'.');
            if word_start {
                if let Some((from, to)) = WORDS.iter().find(|(from, _)| {
                    rest.starts_with(from.as_bytes())
                        && !rest.get(from.len()).copied().is_some_and(ident)
                }) {
                    push(i, from, (*to).to_string(), 2);
                    i += from.len();
                    continue;
                }
                let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                if digits > 0 {
                    let after = rest.get(digits).copied();
                    let text = std::str::from_utf8(&rest[..digits]).unwrap_or("");
                    if !after.is_some_and(|b| ident(b) || b == b'.')
                        && let Some(next) = text.parse::<u64>().ok().and_then(|v| v.checked_add(1))
                    {
                        push(i, text, next.to_string(), 2);
                    }
                    i += digits;
                    continue;
                }
            }
            i += 1;
        }
        found.sort_by_key(|m| m.priority);
        found.truncate(2);
        out.extend(found);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(path: &str, src: &str) -> Vec<(String, String)> {
        let lang = lang_of(path);
        let tokens = tokenize(src.as_bytes(), lang);
        mutants(src.as_bytes(), &tokens, 0, src.lines().count())
            .into_iter()
            .map(|m| (m.from, m.to))
            .collect()
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn mutates_code_but_not_strings_or_comments() {
        assert_eq!(all("a.py", "x = \"a > 1\"  # if y == 2\n"), vec![]);
        assert_eq!(all("a.ts", "// a && b\nconst s = `x < 9`;\n"), vec![]);
        assert_eq!(
            all("a.py", "if total > 100:\n"),
            vec![pair(">", ">="), pair("100", "101")]
        );
    }

    #[test]
    fn leaves_generics_arrows_and_lifetimes_alone() {
        assert_eq!(all("a.rs", "fn f<'a>(v: Vec<u8>) -> &'a str {\n"), vec![]);
        assert_eq!(
            all("a.rs", "let c = '>'; ok(a == b)\n"),
            vec![pair("==", "!=")]
        );
    }

    #[test]
    fn applies_a_mutant_at_the_right_byte() {
        let src = b"a = 1\nb = x >= 2\n";
        let tokens = tokenize(src, Lang::Hash);
        let m = mutants(src, &tokens, 1, 1);
        assert_eq!(m[0].line, 2);
        assert_eq!(m[0].apply(src), b"a = 1\nb = x > 2\n");
    }

    #[test]
    fn recognises_comment_only_ranges() {
        let src = b"# note\n\"\"\"doc\nmore\n\"\"\"\nx = 1\n";
        let t = tokenize(src, Lang::Hash);
        assert!(only_comments(src, &t, 0, 4));
        assert!(!only_comments(src, &t, 4, 1));
    }
}
