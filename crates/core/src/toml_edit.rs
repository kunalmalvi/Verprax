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
/// - Valid `key = value` assignments (basic/literal strings, numbers, bools, arrays)
/// - Rejects duplicate section headers or malformed quotes.
pub fn validate_toml(input: &str) -> Result<(), String> {
    let mut sections: BTreeSet<String> = BTreeSet::new();
    let mut current_section = String::new();
    let mut keys_in_section: BTreeSet<String> = BTreeSet::new();

    for (idx, raw) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_toml_comment(raw).trim();
        if line.is_empty() {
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
        validate_toml_value(val, line_no)?;
    }

    Ok(())
}

fn validate_toml_value(val: &str, line_no: usize) -> Result<(), String> {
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
    if val.starts_with('[') {
        if !val.ends_with(']') {
            return Err(format!("TOML error at line {line_no}: unclosed array"));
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
    let cleaned = val.replace('_', "");
    if cleaned.parse::<i64>().is_ok() || cleaned.parse::<f64>().is_ok() {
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
    fn validates_and_escapes_windows_paths_in_toml() {
        let escaped = escape_toml_string(r"C:\Users\dev\verprax.exe");
        let doc = format!(
            "# comment\n[mcp_servers.verprax]\ncommand = {escaped}\nargs = [\"serve\", \"--transport\", \"stdio\"]\n"
        );
        assert!(validate_toml(&doc).is_ok());
        assert!(validate_toml("[a]\nx = 1\n[a]\ny = 2\n").is_err());
    }
}
