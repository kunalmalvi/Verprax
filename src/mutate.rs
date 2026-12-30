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

/// What a planted bug changes, which decides the advice when it goes unnoticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Boundary,
    Logic,
    Condition,
    Return,
    Constant,
    Arithmetic,
    Call,
}

impl Fault {
    /// Lower goes first when a line offers more than two.
    fn priority(self) -> u8 {
        match self {
            Self::Boundary => 0,
            Self::Condition | Self::Logic => 1,
            Self::Return | Self::Constant => 2,
            Self::Arithmetic | Self::Call => 3,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Mutant {
    /// One-based line number in the new file.
    pub line: usize,
    pub fault: Fault,
    pub from: String,
    pub to: String,
    offset: usize,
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
const OPERATORS: &[(&str, &str, Fault)] = &[
    ("===", "!==", Fault::Boundary),
    ("!==", "===", Fault::Boundary),
    ("==", "!=", Fault::Boundary),
    ("!=", "==", Fault::Boundary),
    ("<=", "<", Fault::Boundary),
    (">=", ">", Fault::Boundary),
    ("<", "<=", Fault::Boundary),
    (">", ">=", Fault::Boundary),
    ("&&", "||", Fault::Logic),
    ("||", "&&", Fault::Logic),
    ("and", "or", Fault::Logic),
    ("or", "and", Fault::Logic),
    ("+=", "-=", Fault::Arithmetic),
    ("-=", "+=", Fault::Arithmetic),
    ("+", "-", Fault::Arithmetic),
    ("-", "+", Fault::Arithmetic),
    ("*", "/", Fault::Arithmetic),
];

const WORDS: &[(&str, &str)] = &[
    ("true", "false"),
    ("false", "true"),
    ("True", "False"),
    ("False", "True"),
];

/// Nobody is expected to test the wording of a log line, so none is mutated.
const UNCHECKED_BY_DESIGN: &[&str] = &[
    "DeprecationWarning",
    "warnings.warn(",
    "warn(",
    "logger.",
    "logging.",
    "log.",
    "print(",
    "println!",
    "eprintln!",
    "console.",
    "fmt.Print",
    "stacklevel",
];

/// Edits that replace a whole condition, result or statement.
/// `code` is the line with comments removed and string contents blanked.
fn line_edits(code: &str, lang: Lang, ext: &str) -> Vec<(usize, usize, String, Fault)> {
    let mut out = Vec::new();
    let trimmed = code.trim();
    let start = code.len() - code.trim_start().len();
    let balanced = |s: &str| {
        let count = |open: char, close: char| {
            s.matches(open).count() as isize - s.matches(close).count() as isize
        };
        count('(', ')') == 0 && count('[', ']') == 0
    };
    let python = ext == "py";
    let ruby = matches!(ext, "rb" | "ex" | "exs");

    // Negate a condition.
    if python {
        for keyword in ["if ", "elif ", "while "] {
            if let Some(rest) = trimmed.strip_prefix(keyword)
                && let Some(condition) = rest.strip_suffix(':')
                && balanced(condition)
            {
                let at = start + keyword.len();
                out.push((
                    at,
                    condition.len(),
                    "not ({})".to_string(),
                    Fault::Condition,
                ));
            }
        }
    } else if !ruby {
        if let Some(found) = code.find("if (") {
            let open = found + 3;
            let mut depth = 0;
            for (i, c) in code[open..].char_indices() {
                depth += i32::from(c == '(') - i32::from(c == ')');
                if depth == 0 {
                    out.push((open + 1, i - 1, "!({})".to_string(), Fault::Condition));
                    break;
                }
            }
        } else if matches!(ext, "rs" | "go" | "swift")
            && let Some(rest) = trimmed.strip_prefix("if ")
            && let Some(condition) = rest.strip_suffix(" {")
            && !condition.starts_with("let ")
            && !condition.contains(":=")
            && balanced(condition)
        {
            out.push((
                start + 3,
                condition.len(),
                "!({})".to_string(),
                Fault::Condition,
            ));
        }
    }

    // Lose a result. Typed languages would only fail to compile.
    if !matches!(lang, Lang::Rust | Lang::Dash)
        && !matches!(ext, "go" | "swift")
        && let Some(rest) = trimmed.strip_prefix("return ")
    {
        let value = rest.trim_end_matches(';').trim_end();
        let empty = if python {
            "None"
        } else if ruby {
            "nil"
        } else {
            "null"
        };
        if !value.is_empty()
            && !["None", "nil", "null", "true", "false", "True", "False"].contains(&value)
            && !value.ends_with(['{', '(', '[', ',', '\\'])
            && balanced(value)
        {
            out.push((start + 7, value.len(), empty.to_string(), Fault::Return));
        }
    }

    // Drop a call whose result nobody takes.
    let statement = trimmed.trim_end_matches(';');
    let keyword = [
        "return", "if", "for", "while", "def", "fn", "func", "class", "import", "from", "raise",
        "throw", "assert", "with", "match", "switch", "else", "elif", "new", "super", "panic",
        "defer", "go ", "yield",
    ]
    .iter()
    .any(|k| {
        statement
            .strip_prefix(k)
            .is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.'))
    });
    let head = statement.split('(').next().unwrap_or("");
    if statement.ends_with(')')
        && !keyword
        && !head.is_empty()
        && head
            .chars()
            .all(|c| c.is_alphanumeric() || "_.:!?".contains(c))
        && balanced(statement)
    {
        let nothing = if python {
            "pass"
        } else if ruby {
            "nil"
        } else {
            ""
        };
        out.push((start, statement.len(), nothing.to_string(), Fault::Call));
    }
    out
}

fn ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Up to two mutants per line for the zero-based line range.
pub fn mutants(
    path: &str,
    src: &[u8],
    tokens: &[Token],
    first: usize,
    count: usize,
) -> Vec<Mutant> {
    let offsets = line_offsets(src);
    let ext = extension(path);
    let lang = lang_of(path);
    // Code only: comments become spaces and string contents underscores.
    let masked: Vec<u8> = src
        .iter()
        .zip(tokens)
        .map(|(&b, &t)| match t {
            _ if b == b'\n' => b,
            Token::Comment => b' ',
            Token::Str if !matches!(b, b'"' | b'\'' | b'`') => b'_',
            _ if b >= 0x80 => b'_',
            _ => b,
        })
        .collect();
    // Open parentheses and brackets at the start of each line.
    let mut depths = Vec::with_capacity(offsets.len());
    let mut depth = 0i32;
    for pair in offsets.windows(2) {
        depths.push(depth);
        for &b in &masked[pair[0]..pair[1]] {
            depth += i32::from(b == b'(' || b == b'[') - i32::from(b == b')' || b == b']');
        }
    }
    let mut out = Vec::new();
    for line in first..first + count {
        let (Some(&start), Some(&end)) = (offsets.get(line), offsets.get(line + 1)) else {
            break;
        };
        let code = std::str::from_utf8(&masked[start..end])
            .unwrap_or("")
            .trim_end_matches(['\n', '\r']);
        if UNCHECKED_BY_DESIGN.iter().any(|p| code.contains(p)) {
            continue;
        }
        let mut found: Vec<Mutant> = Vec::new();
        let mut push = |offset: usize, from: &str, to: String, fault: Fault| {
            found.push(Mutant {
                line: line + 1,
                fault,
                from: from.to_string(),
                to,
                offset,
            });
        };
        if depths.get(line) == Some(&0) {
            for (at, len, template, fault) in line_edits(code, lang, &ext) {
                let Ok(original) = std::str::from_utf8(&src[start + at..start + at + len]) else {
                    continue;
                };
                push(
                    start + at,
                    original,
                    template.replace("{}", original),
                    fault,
                );
            }
        }
        let mut i = start;
        while i < end {
            if tokens[i] != Token::Code {
                i += 1;
                continue;
            }
            let rest = &src[i..end];
            let spaced = i > 0 && src[i - 1] == b' ';
            if let Some((from, to, fault)) = OPERATORS.iter().find(|(from, _, _)| {
                spaced && rest.starts_with(from.as_bytes()) && rest.get(from.len()) == Some(&b' ')
            }) {
                push(i, from, (*to).to_string(), *fault);
                i += from.len();
                continue;
            }
            let word_start = i == 0 || (!ident(src[i - 1]) && src[i - 1] != b'.');
            if word_start {
                if let Some((from, to)) = WORDS.iter().find(|(from, _)| {
                    rest.starts_with(from.as_bytes())
                        && !rest.get(from.len()).copied().is_some_and(ident)
                }) {
                    push(i, from, (*to).to_string(), Fault::Constant);
                    i += from.len();
                    continue;
                }
                let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                if digits > 0 {
                    let decimals = if rest.get(digits) == Some(&b'.') {
                        let n = rest[digits + 1..]
                            .iter()
                            .take_while(|b| b.is_ascii_digit())
                            .count();
                        if n > 0 { n + 1 } else { 0 }
                    } else {
                        0
                    };
                    let len = digits + decimals;
                    let after = rest.get(len).copied();
                    let whole = std::str::from_utf8(&rest[..digits]).unwrap_or("");
                    let text = std::str::from_utf8(&rest[..len]).unwrap_or("");
                    if !after.is_some_and(|b| ident(b) || b == b'.')
                        && let Some(next) = whole.parse::<u64>().ok().and_then(|v| v.checked_add(1))
                    {
                        let to = format!("{next}{}", &text[digits..]);
                        push(i, text, to, Fault::Constant);
                    }
                    i += len;
                    continue;
                }
            }
            i += 1;
        }
        found.sort_by_key(|m| m.fault.priority());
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
        mutants(path, src.as_bytes(), &tokens, 0, src.lines().count())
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
            vec![pair(">", ">="), pair("total > 100", "not (total > 100)")]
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
    fn plants_bugs_in_results_conditions_and_calls() {
        assert_eq!(
            all("a.py", "return amount * rate\n"),
            vec![pair("amount * rate", "None"), pair("*", "/")]
        );
        assert_eq!(
            all("a.ts", "if (ready) {\n"),
            vec![pair("ready", "!(ready)")]
        );
        assert_eq!(
            all("a.py", "    audit.record(user)\n"),
            vec![pair("audit.record(user)", "pass")]
        );
        assert_eq!(all("a.py", "x = f(\n    g(1)\n)\n"), vec![pair("1", "2")]);
        assert_eq!(all("a.py", "rate = 0.9\n"), vec![pair("0.9", "1.9")]);
        assert_eq!(all("a.py", "log.info(\"%s\", 1 + 2)\n"), vec![]);
        assert_eq!(all("a.rs", "return value;\n"), vec![]);
    }

    #[test]
    fn applies_a_mutant_at_the_right_byte() {
        let src = b"a = 1\nb = x >= 2\n";
        let tokens = tokenize(src, Lang::Hash);
        let m = mutants("a.py", src, &tokens, 1, 1);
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
