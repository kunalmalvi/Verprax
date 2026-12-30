use std::collections::BTreeSet;

/// Escapes a string as a valid TOML basic string literal (handles Windows backslashes and quotes).
pub fn escape_toml_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Validates a TOML document's structural syntax for Codex `config.toml` safety:
/// - Balanced table headers `[section]` / `[[array_table]]`
/// - Valid `key = value` assignments including **multiline arrays** and **multiline triple-quoted strings**
/// - Rejects duplicate section headers, duplicate keys in a section, or unclosed quotes/brackets.
pub fn validate_toml(input: &str) -> Result<(), String> {
    let mut sections: BTreeSet<String> = BTreeSet::new();
    let mut current_section = String::new();
    let mut keys_in_section: BTreeSet<String> = BTreeSet::new();

    let mut array_depth: usize = 0;
    let mut in_multiline_basic = false;
    let mut in_multiline_literal = false;
    let mut multiline_start_line = 0usize;

    for (idx, raw) in input.lines().enumerate() {
        let line_no = idx + 1;

        if in_multiline_basic {
            if let Some(end_pos) = find_unescaped_triple(raw, "\"\"\"") {
                in_multiline_basic = false;
                let rest = strip_toml_comment(&raw[end_pos + 3..]).trim();
                update_array_depth(rest, &mut array_depth)?;
            }
            continue;
        }
        if in_multiline_literal {
            if let Some(end_pos) = raw.find("'''") {
                in_multiline_literal = false;
                let rest = strip_toml_comment(&raw[end_pos + 3..]).trim();
                update_array_depth(rest, &mut array_depth)?;
            }
            continue;
        }

        let line = strip_toml_comment(raw).trim();
        if line.is_empty() {
            continue;
        }

        if array_depth > 0 {
            scan_value_delims(
                line,
                line_no,
                &mut array_depth,
                &mut in_multiline_basic,
                &mut in_multiline_literal,
                &mut multiline_start_line,
            )?;
            continue;
        }

        if let Some(rest) = line.strip_prefix("[[") {
            let Some(name) = rest.strip_suffix("]]") else {
                return Err(format!(
                    "TOML error at line {line_no}: unclosed array table header"
                ));
            };
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(format!(
                    "TOML error at line {line_no}: empty array table name"
                ));
            }
            current_section = format!("[[{trimmed}]]");
            keys_in_section.clear();
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let Some(name) = rest.strip_suffix(']') else {
                return Err(format!(
                    "TOML error at line {line_no}: unclosed table header"
                ));
            };
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(format!("TOML error at line {line_no}: empty table name"));
            }
            if !sections.insert(trimmed.to_string()) {
                return Err(format!(
                    "TOML error at line {line_no}: duplicate table header '[{trimmed}]'"
                ));
            }
            current_section = trimmed.to_string();
            keys_in_section.clear();
            continue;
        }

        let Some(eq_pos) = find_equals(line) else {
            return Err(format!(
                "TOML error at line {line_no}: expected 'key = value', got '{line}'"
            ));
        };
        let key = line[..eq_pos].trim();
        let val = line[eq_pos + 1..].trim();
        if key.is_empty() || val.is_empty() {
            return Err(format!(
                "TOML error at line {line_no}: empty key or value in assignment"
            ));
        }
        let scoped = format!("{current_section}::{key}");
        if !keys_in_section.insert(scoped) {
            return Err(format!(
                "TOML error at line {line_no}: duplicate key '{key}'"
            ));
        }

        if let Some(after) = val.strip_prefix("\"\"\"") {
            if let Some(end_pos) = find_unescaped_triple(after, "\"\"\"") {
                if !strip_toml_comment(&after[end_pos + 3..]).trim().is_empty() {
                    return Err(format!(
                        "TOML error at line {line_no}: unexpected trailing content after multiline string"
                    ));
                }
            } else {
                in_multiline_basic = true;
                multiline_start_line = line_no;
            }
            continue;
        }
        if let Some(after) = val.strip_prefix("'''") {
            if let Some(end_pos) = after.find("'''") {
                if !strip_toml_comment(&after[end_pos + 3..]).trim().is_empty() {
                    return Err(format!(
                        "TOML error at line {line_no}: unexpected trailing content after multiline literal string"
                    ));
                }
            } else {
                in_multiline_literal = true;
                multiline_start_line = line_no;
            }
            continue;
        }
        if val.starts_with('[') {
            scan_value_delims(
                val,
                line_no,
                &mut array_depth,
                &mut in_multiline_basic,
                &mut in_multiline_literal,
                &mut multiline_start_line,
            )?;
            continue;
        }

        validate_toml_scalar(val, line_no)?;
    }

    if in_multiline_basic || in_multiline_literal {
        return Err(format!(
            "TOML error at line {multiline_start_line}: unclosed multiline string"
        ));
    }
    if array_depth > 0 {
        return Err("TOML error: unclosed multiline array".into());
    }

    Ok(())
}

fn update_array_depth(text: &str, depth: &mut usize) -> Result<(), String> {
    for ch in text.chars() {
        match ch {
            '[' => *depth += 1,
            ']' => {
                if *depth == 0 {
                    return Err("TOML error: unexpected closing ']'".into());
                }
                *depth -= 1;
            }
            _ => {}
        }
    }
    Ok(())
}

fn scan_value_delims(
    line: &str,
    line_no: usize,
    array_depth: &mut usize,
    in_ml_basic: &mut bool,
    in_ml_lit: &mut bool,
    ml_start: &mut usize,
) -> Result<(), String> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"\"\"\"") {
            *in_ml_basic = true;
            *ml_start = line_no;
            i += 3;
            if let Some(end) = find_unescaped_triple(&line[i..], "\"\"\"") {
                *in_ml_basic = false;
                i += end + 3;
                continue;
            }
            return Ok(());
        }
        if bytes[i..].starts_with(b"'''") {
            *in_ml_lit = true;
            *ml_start = line_no;
            i += 3;
            if let Some(end) = line[i..].find("'''") {
                *in_ml_lit = false;
                i += end + 3;
                continue;
            }
            return Ok(());
        }
        match b {
            b'"' => in_double = true,
            b'\'' => in_single = true,
            b'[' => *array_depth += 1,
            b']' => {
                if *array_depth == 0 {
                    return Err(format!("TOML error at line {line_no}: unexpected ']'"));
                }
                *array_depth -= 1;
            }
            b'#' => break,
            _ => {}
        }
        i += 1;
    }
    if in_double || in_single {
        return Err(format!(
            "TOML error at line {line_no}: unterminated string inside array"
        ));
    }
    Ok(())
}

fn find_unescaped_triple(s: &str, delim: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let d = delim.as_bytes();
    let mut offset = 0usize;
    while let Some(rel) = s[offset..].find(delim) {
        let pos = offset + rel;
        let mut bs = 0usize;
        for &b in bytes[..pos].iter().rev() {
            if b == b'\\' {
                bs += 1;
            } else {
                break;
            }
        }
        if bs.is_multiple_of(2) {
            return Some(pos);
        }
        offset = pos + d.len();
    }
    None
}

fn validate_toml_scalar(val: &str, line_no: usize) -> Result<(), String> {
    if val == "true" || val == "false" {
        return Ok(());
    }
    if val.starts_with('"') {
        if val.len() < 2 || !val.ends_with('"') || is_escaped_end_quote(val) {
            return Err(format!("TOML error at line {line_no}: unterminated string"));
        }
        return Ok(());
    }
    if val.starts_with('\'') {
        if val.len() < 2 || !val.ends_with('\'') {
            return Err(format!(
                "TOML error at line {line_no}: unterminated literal string"
            ));
        }
        return Ok(());
    }
    if val.starts_with('{') {
        if !val.ends_with('}') {
            return Err(format!(
                "TOML error at line {line_no}: unclosed inline table"
            ));
        }
        return Ok(());
    }
    // ISO-like TOML dates/datetimes (e.g. 2026-12-30)
    if val.len() >= 10
        && val.as_bytes().get(4) == Some(&b'-')
        && val.as_bytes().get(7) == Some(&b'-')
    {
        return Ok(());
    }
    let cleaned = val.replace('_', "");
    if cleaned.parse::<i64>().is_ok()
        || cleaned.parse::<f64>().is_ok()
        || cleaned.starts_with("0x")
        || cleaned.starts_with("0o")
        || cleaned.starts_with("0b")
    {
        return Ok(());
    }
    Err(format!(
        "TOML error at line {line_no}: unrecognized TOML value '{val}'"
    ))
}

fn is_escaped_end_quote(s: &str) -> bool {
    let mut backslashes = 0usize;
    for &b in s.as_bytes()[..s.len() - 1].iter().rev() {
        if b == b'\\' {
            backslashes += 1;
        } else {
            break;
        }
    }
    backslashes % 2 == 1
}

fn find_equals(line: &str) -> Option<usize> {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '=' => return Some(idx),
            _ => {}
        }
    }
    None
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '#' => return &line[..idx],
            _ => {}
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_escapes_windows_paths_and_multiline_toml() {
        let escaped = escape_toml_string(r"C:\Users\dev\verprax.exe");
        let doc = format!(
            "# comment\n[mcp_servers.verprax]\ncommand = {escaped}\nargs = [\n  \"serve\",\n  \"--transport\",\n  \"stdio\",\n]\nnote = \"\"\"\nline one\nline two\n\"\"\"\n"
        );
        assert!(validate_toml(&doc).is_ok());
        assert!(validate_toml("[a]\nx = 1\n[a]\ny = 2\n").is_err());
        assert!(validate_toml("[a]\narr = [\n  \"unclosed\"\n").is_err());
        assert!(validate_toml("[a]\ns = \"\"\"\nunclosed\n").is_err());
    }
}
