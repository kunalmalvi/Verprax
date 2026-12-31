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
    /// JavaScript and TypeScript, which also have regular expression literals.
    Script,
    /// Go, whose backtick strings have no escapes.
    Go,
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
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" => Lang::Script,
        "go" => Lang::Go,
        // Scripts without an extension almost always use `#` comments.
        "" => Lang::Hash,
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

/// True when a `/` at `at` can start a regular expression: nothing before it
/// could be divided.
fn regex_may_start(src: &[u8], tokens: &[Token], at: usize) -> bool {
    let mut i = at;
    while i > 0 {
        i -= 1;
        if tokens[i] == Token::Comment || src[i].is_ascii_whitespace() {
            continue;
        }
        if tokens[i] == Token::Str {
            return false;
        }
        if b"(,=:[!&|?{};+-*%<>~^".contains(&src[i]) {
            return true;
        }
        let start = src[..=i]
            .iter()
            .rposition(|&b| !ident(b))
            .map_or(0, |p| p + 1);
        return [
            &b"return"[..],
            b"typeof",
            b"case",
            b"of",
            b"in",
            b"delete",
            b"throw",
            b"yield",
            b"await",
        ]
        .contains(&&src[start..=i]);
    }
    true
}

/// The end of a regular expression literal that starts at `at`, on one line.
fn regex_end(src: &[u8], at: usize) -> Option<usize> {
    let (mut i, mut class) = (at + 1, false);
    while i < src.len() && src[i] != b'\n' {
        match src[i] {
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// A Python string is a docstring when it is the first statement of a module,
/// class or function; anywhere else it is a value the code uses.
fn is_docstring(src: &[u8], tokens: &[Token], at: usize) -> bool {
    let opens_line = src[..at]
        .iter()
        .rev()
        .take_while(|&&b| b != b'\n')
        .all(u8::is_ascii_whitespace);
    if !opens_line {
        return false;
    }
    let mut i = at;
    while i > 0 {
        i -= 1;
        if tokens[i] != Token::Comment && !src[i].is_ascii_whitespace() {
            // `def f():` or `class C:` on the line before.
            return src[i] == b':' && tokens[i] == Token::Code;
        }
    }
    true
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
        let slashes = matches!(lang, Lang::CLike | Lang::Rust | Lang::Script | Lang::Go);
        let line_comment = match lang {
            Lang::Hash => c == b'#',
            Lang::Dash => at(i, b"--"),
            _ => at(i, b"//"),
        };
        let (end, kind) = if line_comment {
            (
                (i..n).find(|&j| src[j] == b'\n').unwrap_or(n),
                Token::Comment,
            )
        } else if slashes && at(i, b"/*") {
            (find(i + 2, b"*/"), Token::Comment)
        } else if lang == Lang::Script
            && c == b'/'
            && regex_may_start(src, &out, i)
            && let Some(end) = regex_end(src, i)
        {
            (end, Token::Str)
        } else if lang == Lang::Hash && (at(i, b"\"\"\"") || at(i, b"'''")) {
            let kind = if is_docstring(src, &out, i) {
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
            || (c == b'`' && matches!(lang, Lang::CLike | Lang::Script | Lang::Go))
        {
            let raw = c == b'`' && lang == Lang::Go;
            let mut j = i + 1;
            while j < n && src[j] != c && (c == b'`' || src[j] != b'\n') {
                j += if src[j] == b'\\' && !raw { 2 } else { 1 };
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

/// For every line: whether it holds only comments and blank space.
pub fn blank_lines(src: &[u8], lang: Lang) -> Vec<bool> {
    let tokens = tokenize(src, lang);
    line_offsets(src)
        .windows(2)
        .map(|line| {
            (line[0]..line[1]).all(|i| src[i].is_ascii_whitespace() || tokens[i] == Token::Comment)
        })
        .collect()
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

/// `src` with harmless comments added: one at the end of the file, and one on a
/// line inside each of the given ranges (one-based, inclusive). The result does
/// what `src` does, and style checkers accept it, so only a test that reads the
/// text of the code can tell the two apart. `None` where that cannot be done.
pub fn commented(path: &str, src: &[u8], ranges: &[(usize, usize)]) -> Option<Vec<u8>> {
    let ext = extension(path);
    // Spacing as the language's formatters want it.
    let (gap, mark) = match ext.as_str() {
        "py" => ("  ", "#"),
        "rb" if !src.windows(2).any(|w| w == b"<<") => (" ", "#"),
        "rs" | "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "go" | "java"
        | "kt" | "kts" | "scala" | "c" | "h" | "cc" | "cpp" | "hpp" | "cxx" | "cs" | "swift"
        | "dart" => (" ", "//"),
        _ => return None,
    };
    if src.is_empty() || src.windows(7).any(|w| w == b"__END__") {
        return None;
    }
    let tokens = tokenize(src, lang_of(path));
    // In JSX a trailing comment would be shown on the page.
    let jsx = ["js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts"].contains(&ext.as_str())
        && (0..src.len().saturating_sub(1))
            .any(|i| tokens[i] == Token::Code && matches!(&src[i..i + 2], b"</" | b"/>"));
    let lines: Vec<(usize, usize, usize)> = line_offsets(src)
        .windows(2)
        .map(|pair| {
            let mut stop = pair[1];
            while stop > pair[0] && matches!(src[stop - 1], b'\n' | b'\r') {
                stop -= 1;
            }
            (pair[0], stop, pair[1])
        })
        .collect();
    let trailing = |i: usize| {
        lines.get(i).is_some_and(|&(start, stop, _)| {
            (start..stop).any(|j| tokens[j] == Token::Comment)
                && (start..stop).any(|j| !src[j].is_ascii_whitespace() && tokens[j] == Token::Code)
        })
    };
    let width = |&(start, stop, _): &(usize, usize, usize)| {
        String::from_utf8_lossy(&src[start..stop]).chars().count()
    };
    // No line gets longer than the file, or the usual limit, already allows.
    let widest = lines.iter().map(width).max().unwrap_or(0).max(79);
    let added = gap.len() + mark.len() + " verprax".len();
    let safe = |i: usize| {
        let (start, stop, end) = lines[i];
        (start..stop).any(|j| !src[j].is_ascii_whitespace() && tokens[j] == Token::Code)
            && (start..stop).all(|j| tokens[j] != Token::Comment)
            && src[stop - 1] != b'\\'
            // A line break inside a string belongs to the string.
            && (stop..end).all(|j| tokens[j] != Token::Str)
            && width(&lines[i]) + added <= widest
            // Formatters line trailing comments up with their neighbours.
            && !trailing(i + 1)
            && !(i > 0 && trailing(i - 1))
    };
    // A line that only closes something is outside what it closes.
    let closes = |i: usize| {
        let line = src[lines[i].0..lines[i].1].trim_ascii();
        matches!(line.first(), Some(b'}' | b')' | b']')) || line == b"end"
    };
    let chosen: Vec<usize> = ranges
        .iter()
        .filter(|_| !jsx)
        .filter_map(|&(a, b)| {
            let mut inside = (a.max(1) - 1..b.min(lines.len())).filter(|&i| safe(i) && !closes(i));
            // Formatters move a comment that follows an opening bracket.
            let complete = |i: &usize| {
                !matches!(
                    src[..lines[*i].1].trim_ascii_end().last(),
                    Some(b'{' | b'(' | b'[' | b',' | b':')
                )
            };
            inside
                .clone()
                .rfind(complete)
                .or_else(|| inside.next_back())
        })
        .collect();
    let mut out = Vec::with_capacity(src.len() + 32);
    for (i, &(start, stop, end)) in lines.iter().enumerate() {
        out.extend_from_slice(&src[start..stop]);
        if chosen.contains(&i) {
            out.extend_from_slice(format!("{gap}{mark} verprax").as_bytes());
        }
        out.extend_from_slice(&src[stop..end]);
    }
    // At the end too, for tests that hash the whole file. Not where the file
    // ends inside a string or a block comment.
    let last = src.len() - 1;
    if tokens[last] == Token::Code || src[last] == b'\n' && tokens[last] != Token::Str {
        if src[last] != b'\n' {
            out.push(b'\n');
        }
        // Python's formatters want two blank lines after a definition.
        let space = if ext == "py" { "\n\n" } else { "\n" };
        out.extend_from_slice(format!("{space}{mark} verprax\n").as_bytes());
    }
    (out != src).then_some(out)
}

/// Where a line holds default values that are thrown away: in
/// `_, n = seen.get(key, (0, 0))` nothing can depend on the first `0`.
fn discarded(line: &[u8]) -> Vec<(usize, usize)> {
    let text = |part: &[u8]| String::from_utf8_lossy(part).trim().to_string();
    let Some(equals) = (1..line.len().saturating_sub(1))
        .find(|&i| line[i] == b'=' && !b"=<>!+-*/".contains(&line[i - 1]) && line[i + 1] != b'=')
    else {
        return Vec::new();
    };
    let targets: Vec<String> = text(&line[..equals])
        .trim_start_matches("const ")
        .trim_start_matches("let ")
        .trim_start_matches("var ")
        .trim_end_matches(':')
        .trim_matches(['(', ')', '[', ']', ' '])
        .split(',')
        .map(|t| t.trim().to_string())
        .collect();
    if targets.len() < 2 || !targets.iter().any(|t| t == "_") {
        return Vec::new();
    }
    // The last tuple written out with one value per target; not a call.
    for open in (equals + 1..line.len()).rev() {
        let before = line[equals..open].iter().rev().find(|b| **b != b' ');
        if line[open] != b'(' || !matches!(before, Some(b'=' | b',' | b'(' | b'[')) {
            continue;
        }
        let (mut depth, mut from, mut parts) = (0, open + 1, Vec::new());
        for (i, b) in line.iter().enumerate().skip(open + 1) {
            match b {
                b'(' | b'[' | b'{' => depth += 1,
                b')' if depth == 0 => {
                    parts.push((from, i));
                    break;
                }
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 => {
                    parts.push((from, i));
                    from = i + 1;
                }
                _ => {}
            }
        }
        if parts.len() == targets.len() {
            return parts
                .into_iter()
                .zip(&targets)
                .filter(|(_, t)| *t == "_")
                .map(|(part, _)| part)
                .collect();
        }
    }
    Vec::new()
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

/// The value of a type that says nothing, for the function declared on `line`.
fn zero_value(line: &str, ext: &str) -> Option<&'static str> {
    let line = line.trim().trim_end_matches('{').trim_end();
    let declared = match ext {
        "go" => {
            let rest = line.strip_prefix("func ")?;
            // Skip a method receiver, then take what follows the parameters.
            let rest = if rest.starts_with('(') {
                rest.split_once(')')?.1
            } else {
                rest
            };
            rest.rsplit_once(')')?.1.trim()
        }
        "rs" => line.split_once("->")?.1.split(" where").next()?.trim(),
        "java" | "cs" | "c" | "cc" | "cpp" | "h" | "hpp" => {
            let head = line.split_once('(')?.0;
            let mut words = head.split_whitespace().rev();
            words.next()?;
            words.next()?
        }
        _ => return None,
    };
    let number = [
        "int", "int32", "int64", "uint", "uint32", "uint64", "float32", "float64", "byte", "rune",
        "long", "short", "double", "float", "size_t", "i8", "i16", "i32", "i64", "isize", "u8",
        "u16", "u32", "u64", "usize", "f32", "f64",
    ];
    if number.contains(&declared) {
        return Some(if matches!(declared, "f32" | "f64") {
            "0.0"
        } else {
            "0"
        });
    }
    Some(match (ext, declared) {
        (_, "bool" | "boolean") => "false",
        ("go", "string") => "\"\"",
        ("go", t) if t.starts_with(['*', '[']) || t == "error" || t.starts_with("map") => "nil",
        ("java", "String") => "\"\"",
        ("cs", "string") => "\"\"",
        ("rs", "String") => "String::new()",
        ("java" | "cs", t) if t.starts_with(char::is_uppercase) => "null",
        _ => return None,
    })
}

/// The edit that replaces a returned expression (at `offset`) with `empty`.
fn lose_result(ext: &str, offset: usize, original: &str, empty: &str) -> (usize, String, String) {
    let literal = original.starts_with(|c: char| c.is_ascii_digit() || c == '"');
    if ext == "go" && !literal {
        // Keep the expression used, or an import or variable becomes an error.
        (
            offset - "return ".len(),
            format!("return {original}"),
            format!("_ = {original}; return {empty}"),
        )
    } else {
        (offset, original.to_string(), empty.to_string())
    }
}

/// `{ return X }` on one line: where X starts and ends, and the header before it.
fn one_line_return(code: &str) -> Option<(usize, usize, &str)> {
    let body = code.trim_end().strip_suffix('}')?.trim_end();
    let body = body.strip_suffix(';').unwrap_or(body).trim_end();
    let at = body.rfind("{ return ")?;
    let start = at + "{ return ".len();
    let value = &body[start..];
    let balanced = value.matches('{').count() == value.matches('}').count()
        && value.matches('(').count() == value.matches(')').count();
    (!value.is_empty() && balanced).then(|| (start, body.len(), &body[..at]))
}

/// A crash planted at the top of each function in a range, for compiled
/// languages. If the tests still pass, none of them ever runs that function.
pub fn tripwires(path: &str, src: &[u8], first: usize, count: usize) -> Vec<Mutant> {
    let ext = extension(path);
    // `if (true)` keeps the code after it reachable to the compiler.
    let crash = match ext.as_str() {
        "go" => " panic(\"verprax\");",
        "rs" => " panic!(\"verprax\");",
        "java" => " if (true) throw new RuntimeException(\"verprax\");",
        "cs" => " if (true) throw new System.Exception(\"verprax\");",
        _ => return Vec::new(),
    };
    let tokens = tokenize(src, lang_of(path));
    let offsets = line_offsets(src);
    let mut out = Vec::new();
    for line in first..first + count {
        let (Some(&start), Some(&end)) = (offsets.get(line), offsets.get(line + 1)) else {
            break;
        };
        let code: String = (start..end)
            .map(|i| match tokens[i] {
                Token::Code if src[i].is_ascii() => src[i] as char,
                _ => ' ',
            })
            .collect();
        let code = code.trim_end();
        let head = code.trim_start();
        let before = head.split('(').next().unwrap_or_default();
        let function = match ext.as_str() {
            "go" => head.starts_with("func "),
            "rs" => before.split_whitespace().any(|w| w == "fn") && !before.contains("const "),
            _ => {
                head.contains('(')
                    && !head.contains(" = ")
                    && !head.contains(" new ")
                    && ![
                        "if", "for", "while", "switch", "catch", "}", "else", "return",
                    ]
                    .iter()
                    .any(|k| head.starts_with(k))
                    && before.split_whitespace().count() > 1
            }
        };
        if !function {
            continue;
        }
        // The brace that opens the body: the last one, or the partner of the
        // closing brace for a one-line function.
        let brace = if code.ends_with('{') {
            Some(code.len() - 1)
        } else if code.ends_with('}') {
            let mut depth = 0;
            code.char_indices().rev().find_map(|(i, c)| {
                depth += i32::from(c == '}') - i32::from(c == '{');
                (depth == 0 && c == '{').then_some(i)
            })
        } else {
            None
        };
        if let Some(brace) = brace {
            out.push(Mutant {
                line: line + 1,
                fault: Fault::Call,
                from: "{".into(),
                to: format!("{{{crash}"),
                offset: start + brace,
            });
        }
    }
    out
}

/// Words that open declarations without behaviour of their own.
fn opens_interface(code: &str) -> bool {
    let code = code.trim_start().trim_start_matches("export ");
    code.starts_with("interface ")
        || (code.starts_with("type ") && code.contains("interface"))
        || code.starts_with("declare ")
        || code.starts_with("protocol ")
}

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
        && !matches!(
            ext,
            "go" | "swift" | "java" | "cs" | "c" | "cc" | "cpp" | "h" | "hpp"
        )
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

/// Up to two mutants per line, for each zero-based line range `(first, count)`.
/// The file is lexed once for all of them.
pub fn mutants(path: &str, src: &[u8], ranges: &[(usize, usize)]) -> Vec<Vec<Mutant>> {
    let offsets = line_offsets(src);
    let ext = extension(path);
    let lang = lang_of(path);
    let tokens = tokenize(src, lang);
    // Code only: comments become spaces and string contents underscores.
    let masked: Vec<u8> = src
        .iter()
        .zip(&tokens)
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
    // Lines inside an interface body declare; they do not do anything.
    let mut interface = vec![false; offsets.len()];
    let (mut braces, mut since) = (0i32, None);
    for (line, pair) in offsets.windows(2).enumerate() {
        let code = String::from_utf8_lossy(&masked[pair[0]..pair[1]]);
        if since.is_none() && opens_interface(&code) {
            since = Some(braces);
        }
        interface[line] = since.is_some();
        braces += code.matches('{').count() as i32 - code.matches('}').count() as i32;
        if since.is_some_and(|depth| braces <= depth && code.contains('}')) {
            since = None;
        }
    }
    // For typed languages: the zero value of the function each line belongs to.
    let mut zero = vec![None; offsets.len()];
    let mut current = None;
    for (line, pair) in offsets.windows(2).enumerate() {
        let code = String::from_utf8_lossy(&masked[pair[0]..pair[1]]);
        let trimmed = code.trim_end();
        if trimmed.ends_with('{') && trimmed.contains('(') && !trimmed.contains(" = ") {
            let head = trimmed.trim_start();
            let control = ["if", "for", "while", "switch", "match", "}", "else"]
                .iter()
                .any(|k| head.starts_with(k));
            if !control {
                current = zero_value(trimmed, &ext);
            }
        }
        zero[line] = current;
    }
    let in_range = |&(first, count): &(usize, usize)| {
        let mut out = Vec::new();
        for line in first..first + count {
            let (Some(&start), Some(&end)) = (offsets.get(line), offsets.get(line + 1)) else {
                break;
            };
            let code = std::str::from_utf8(&masked[start..end])
                .unwrap_or("")
                .trim_end_matches(['\n', '\r']);
            let excluded = UNCHECKED_BY_DESIGN.iter().any(|p| {
                code.match_indices(p)
                    .any(|(at, _)| at == 0 || !ident(code.as_bytes()[at - 1]))
            });
            if excluded || interface[line] {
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
            if depths.get(line) == Some(&0)
                && let Some(empty) = zero[line]
                && let Some(rest) = code.trim().strip_prefix("return ")
            {
                let value = rest.trim_end_matches(';').trim_end();
                let opens = value.ends_with(['{', '(', '[', ',']);
                let at = code.len() - code.trim_start().len() + 7;
                if !opens
                    && value != empty
                    && !["nil", "null", "true", "false"].contains(&value)
                    && let Ok(original) =
                        std::str::from_utf8(&src[start + at..start + at + value.len()])
                {
                    let (offset, from, to) = lose_result(&ext, start + at, original, empty);
                    push(offset, &from, to, Fault::Return);
                }
            }
            if depths.get(line) == Some(&0)
                && let Some((from, to, header)) = one_line_return(code)
                && let Some(empty) = zero_value(header, &ext).or(match ext.as_str() {
                    "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "php" => Some("null"),
                    _ => None,
                })
                && let Ok(original) = std::str::from_utf8(&src[start + from..start + to])
                && original != empty
                && !["nil", "null", "true", "false"].contains(&original)
            {
                let (offset, from, to) = lose_result(&ext, start + from, original, empty);
                push(offset, &from, to, Fault::Return);
            }
            // Returned text is behaviour. Without this, a test that only asks
            // for "something" or "two different things" looks like proof.
            if let Some(rest) = code.trim().strip_prefix("return ") {
                let value = rest.trim_end_matches(';').trim_end();
                let loose = ["py", "rb", "php", "js", "jsx", "ts", "tsx", "mjs", "cjs"]
                    .contains(&ext.as_str());
                // One whole literal; `'x'` is a single character in typed languages.
                if let Some(quote) = value.chars().next()
                    && (quote == '"' || loose && matches!(quote, '\'' | '`'))
                    && value.len() > 2
                    && value.ends_with(quote)
                    && value.matches(quote).count() == 2
                {
                    let at = code.len() - code.trim_start().len() + 7 + value.len() - 1;
                    push(
                        start + at,
                        &quote.to_string(),
                        format!("_{quote}"),
                        Fault::Constant,
                    );
                }
            }
            if depths.get(line) == Some(&0) {
                for (at, len, template, fault) in line_edits(code, lang, &ext) {
                    let Ok(original) = std::str::from_utf8(&src[start + at..start + at + len])
                    else {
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
                    spaced
                        && rest.starts_with(from.as_bytes())
                        && rest.get(from.len()) == Some(&b' ')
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
                            && let Some(next) =
                                whole.parse::<u64>().ok().and_then(|v| v.checked_add(1))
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
            let start = offsets[line];
            let unused = discarded(&masked[start..offsets[line + 1]]);
            found.retain(|m| {
                m.fault != Fault::Constant
                    || !unused
                        .iter()
                        .any(|&(a, b)| (start + a..start + b).contains(&m.offset))
            });
            found.sort_by_key(|m| m.fault.priority());
            found.truncate(2);
            out.extend(found);
        }
        out
    };
    ranges.iter().map(in_range).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn comments_go_only_where_they_change_nothing() {
        let out = |path: &str, src: &str, ranges: &[(usize, usize)]| {
            commented(path, src.as_bytes(), ranges)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
        };
        // One per range, on the last complete line, and one at the end.
        assert_eq!(
            out("a.py", "def f(x):\n    y = x\n    return y\n", &[(1, 3)]),
            Some("def f(x):\n    y = x\n    return y  # verprax\n\n\n# verprax\n".into())
        );
        // Never inside a string, after a continuation or beside another comment.
        assert_eq!(
            out("a.py", "s = \"\"\"a\nb\"\"\"\ny = 1 + \\\n", &[(1, 3)]),
            Some("s = \"\"\"a\nb\"\"\"\ny = 1 + \\\n\n\n# verprax\n".into())
        );
        let long = format!("x = \"{}\"\n", "a".repeat(90));
        assert_eq!(
            out("a.py", &long, &[(1, 1)]),
            Some(format!("{long}\n\n# verprax\n")),
            "no line grows past the widest"
        );
        assert_eq!(
            out("a.js", "const a = <p>hi</p>\n", &[(1, 1)]),
            Some("const a = <p>hi</p>\n\n// verprax\n".into())
        );
        assert_eq!(out("a.sh", "echo 1\n", &[(1, 1)]), None);
        assert_eq!(
            out("a.js", "function f() {\n  return 1\n}\n", &[(1, 3)]),
            Some("function f() {\n  return 1 // verprax\n}\n\n// verprax\n".into()),
            "inside the braces, where the function's own text is"
        );
    }

    #[test]
    fn returned_text_gets_a_planted_bug() {
        let bugs = |path: &str, src: &str| -> Vec<String> {
            mutants(path, src.as_bytes(), &[(1, 9)])
                .into_iter()
                .flatten()
                .map(|m| String::from_utf8_lossy(&m.apply(src.as_bytes())).into_owned())
                .collect()
        };
        let go = "func f() string {\n\treturn \"gold\"\n}\n";
        assert!(bugs("a.go", go).iter().any(|b| b.contains("\"gold_\"")));
        let js = "function f() {\n  return 'it';\n}\n";
        assert!(bugs("a.js", js).iter().any(|b| b.contains("'it_';")));
        let joined = "def f(a):\n    return 'x' + a + 'y'\n";
        assert!(!bugs("a.py", joined).iter().any(|b| b.contains("y_")));
    }

    #[test]
    fn a_thrown_away_default_is_not_a_planted_bug() {
        let part = |line: &str| -> Vec<String> {
            discarded(line.as_bytes())
                .iter()
                .map(|&(a, b)| line[a..b].trim().to_string())
                .collect()
        };
        assert_eq!(part("    _, n = seen.get(key, (0, 7))"), ["0"]);
        assert_eq!(part("n, _ = (1, 2)"), ["2"]);
        assert!(part("_, n = split(3, 4)").is_empty(), "arguments matter");
        assert!(part("a, n = seen.get(key, (0, 0))").is_empty());
        assert!(part("if a == (0, 0):").is_empty());
    }

    use super::*;

    fn all(path: &str, src: &str) -> Vec<(String, String)> {
        mutants(path, src.as_bytes(), &[(0, src.lines().count())])
            .remove(0)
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
        let m = mutants("a.py", src, &[(1, 1)]).remove(0);
        assert_eq!(m[0].line, 2);
        assert_eq!(m[0].apply(src), b"a = 1\nb = x > 2\n");
    }

    #[test]
    fn regular_expressions_are_not_comments_or_strings() {
        for src in [
            "s = s.replace(/\\/*$/, \"\");\nif (a == b) {}\n",
            "s = s.replace(/\"/g, \"q\");\nif (a == b) {}\n",
            "return /[/]\"/.test(x);\nif (a == b) {}\n",
        ] {
            let tokens = tokenize(src.as_bytes(), Lang::Script);
            let at = src.find("==").unwrap();
            assert_eq!(tokens[at], Token::Code, "{src}");
        }
        // Division is still division.
        let src = b"x = a / b; // 1 / 2\ny = \"s\";\n";
        let tokens = tokenize(src, Lang::Script);
        assert_eq!(tokens[6], Token::Code);
        assert_eq!(tokens[13], Token::Comment);
    }

    #[test]
    fn raw_strings_and_docstrings() {
        let go = b"a := `\\`\nif a == b {}\n";
        let at = go.windows(2).position(|w| w == b"==").unwrap();
        assert_eq!(tokenize(go, Lang::Go)[at], Token::Code);
        let py = b"x = f(\n    \"\"\"value\"\"\"\n)\ndef g():\n    \"\"\"doc\"\"\"\n";
        let tokens = tokenize(py, Lang::Hash);
        let value = py.windows(5).position(|w| w == b"value").unwrap();
        let doc = py.windows(3).rposition(|w| w == b"doc").unwrap();
        assert_eq!((tokens[value], tokens[doc]), (Token::Str, Token::Comment));
    }

    #[test]
    fn typed_languages_get_typed_zero_values() {
        assert_eq!(
            all(
                "a.go",
                "func Slug(s string) string {\n    return clean(s)\n}\n"
            ),
            vec![pair("return clean(s)", "_ = clean(s); return \"\"")]
        );
        assert_eq!(
            all(
                "a.java",
                "static int total(int a) {\n    return sum(a);\n}\n"
            ),
            vec![pair("sum(a)", "0")]
        );
        assert_eq!(
            all("a.py", "    return catalog.stock(item)\n"),
            vec![pair("catalog.stock(item)", "None")]
        );
        assert_eq!(all("a.ts", "interface A {\n  flush(): void\n}\n"), vec![]);
    }

    #[test]
    fn one_line_functions_and_tripwires() {
        assert_eq!(
            all("a.go", "func (s *S) Len() int { return len(s.items) }\n"),
            vec![pair("return len(s.items)", "_ = len(s.items); return 0")]
        );
        let src = b"func A() error { return nil }\nfunc B() {\n}\n";
        let wires = tripwires("a.go", src, 0, 3);
        assert_eq!(wires.len(), 2);
        assert_eq!(
            wires[0].apply(src),
            b"func A() error { panic(\"verprax\"); return nil }\nfunc B() {\n}\n"
        );
        assert!(tripwires("a.py", b"def a():\n    pass\n", 0, 2).is_empty());
    }

    #[test]
    fn recognises_comment_only_lines() {
        let src = b"# note\n\"\"\"doc\nmore\n\"\"\"\nx = 1\n";
        assert_eq!(
            blank_lines(src, Lang::Hash),
            vec![true, true, true, true, false]
        );
    }
}
