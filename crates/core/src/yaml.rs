use crate::json::Value;
use std::collections::BTreeMap;
use std::fmt;

const MAX_YAML_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YamlError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for YamlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "YAML error at line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for YamlError {}

/// Safely parses a strict YAML subset into `json::Value`.
/// Designed for Reality Contracts (`verprax.reality.yaml`):
/// - Rejects tabs in indentation, duplicate mapping keys, anchors/aliases (`&`/`*`, prevents YAML bombs),
///   and excessive nesting.
/// - Supports nested mappings, block sequences (`- item`, `- key: val`), inline flow arrays/maps,
///   quoted/unquoted scalars, booleans, numbers, null, comments, and `|`/`>` block scalars.
pub fn parse_yaml(input: &str) -> Result<Value, YamlError> {
    let mut lines: Vec<(usize, usize, &str)> = Vec::new();
    for (idx, raw) in input.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed_end = raw.trim_end_matches('\r');
        // Strip UTF-8 BOM on line 1
        let line = if idx == 0 {
            trimmed_end.strip_prefix('\u{feff}').unwrap_or(trimmed_end)
        } else {
            trimmed_end
        };
        let indent_bytes = line
            .bytes()
            .take_while(|b| *b == b' ' || *b == b'\t')
            .count();
        if line[..indent_bytes].contains('\t') {
            return Err(YamlError {
                line: line_no,
                message: "tabs are not permitted for YAML indentation; use spaces".into(),
            });
        }
        let content = &line[indent_bytes..];
        let stripped = strip_inline_comment(content).trim_end();
        if stripped.is_empty() || stripped == "---" || stripped == "..." {
            continue;
        }
        if stripped.starts_with('&') || stripped.starts_with('*') {
            return Err(YamlError {
                line: line_no,
                message: "YAML anchors and aliases are disabled for safety".into(),
            });
        }
        lines.push((line_no, indent_bytes, stripped));
    }

    if lines.is_empty() {
        return Ok(Value::Null);
    }

    let raw_lines: Vec<&str> = input.lines().collect();
    let mut cursor = 0usize;
    let first_indent = lines[0].1;
    let value = parse_node(&lines, &raw_lines, &mut cursor, first_indent, 0)?;
    if cursor < lines.len() {
        return Err(YamlError {
            line: lines[cursor].0,
            message: format!("unexpected trailing YAML content: '{}'", lines[cursor].2),
        });
    }
    Ok(value)
}

fn parse_node(
    lines: &[(usize, usize, &str)],
    raw_lines: &[&str],
    cursor: &mut usize,
    indent: usize,
    depth: usize,
) -> Result<Value, YamlError> {
    if depth > MAX_YAML_DEPTH {
        return Err(YamlError {
            line: lines.get(*cursor).map(|l| l.0).unwrap_or(0),
            message: format!("exceeded maximum YAML nesting depth ({MAX_YAML_DEPTH})"),
        });
    }
    let Some(&(line_no, cur_indent, text)) = lines.get(*cursor) else {
        return Ok(Value::Null);
    };
    if cur_indent < indent {
        return Ok(Value::Null);
    }
    if text == "-" || text.starts_with("- ") {
        parse_sequence(lines, raw_lines, cursor, cur_indent, depth)
    } else if find_mapping_colon(text).is_some() {
        parse_mapping(lines, raw_lines, cursor, cur_indent, depth)
    } else {
        *cursor += 1;
        parse_scalar(text, line_no)
    }
}

fn parse_sequence(
    lines: &[(usize, usize, &str)],
    raw_lines: &[&str],
    cursor: &mut usize,
    indent: usize,
    depth: usize,
) -> Result<Value, YamlError> {
    let mut items = Vec::new();
    while let Some(&(line_no, cur_indent, text)) = lines.get(*cursor) {
        if cur_indent < indent {
            break;
        }
        if cur_indent > indent {
            return Err(YamlError {
                line: line_no,
                message: "unexpected indentation inside sequence".into(),
            });
        }
        let after_dash = if text == "-" {
            ""
        } else if let Some(rest) = text.strip_prefix("- ") {
            rest.trim_start()
        } else {
            break;
        };

        if after_dash.is_empty() {
            *cursor += 1;
            if let Some(&(_, next_indent, _)) = lines.get(*cursor)
                && next_indent > indent
            {
                items.push(parse_node(
                    lines,
                    raw_lines,
                    cursor,
                    next_indent,
                    depth + 1,
                )?);
            } else {
                items.push(Value::Null);
            }
            continue;
        }

        if let Some(colon_pos) = find_mapping_colon(after_dash) {
            // Inline mapping item starting on the `- ` line (e.g., `- id: "req-1"`).
            let key = unquote_key(after_dash[..colon_pos].trim(), line_no)?;
            let rest = after_dash[colon_pos + 1..].trim();
            let item_indent = indent + (text.len() - after_dash.len());
            *cursor += 1;

            let mut map = BTreeMap::new();
            let first_val = if rest.is_empty() {
                if let Some(&(_, next_indent, _)) = lines.get(*cursor)
                    && next_indent > item_indent
                {
                    parse_node(lines, raw_lines, cursor, next_indent, depth + 1)?
                } else {
                    Value::Null
                }
            } else if rest == "|" || rest == ">" || rest == "|-" || rest == ">-" {
                read_block_scalar(raw_lines, lines, cursor, item_indent, rest.starts_with('>'))
            } else {
                parse_scalar(rest, line_no)?
            };
            map.insert(key, first_val);

            // Parse sibling keys belonging to this sequence-item mapping
            while let Some(&(k_line, k_indent, k_text)) = lines.get(*cursor) {
                if k_indent < item_indent {
                    break;
                }
                if k_indent > item_indent {
                    return Err(YamlError {
                        line: k_line,
                        message: "unexpected indentation inside sequence mapping item".into(),
                    });
                }
                if k_text == "-" || k_text.starts_with("- ") {
                    break;
                }
                let Some(c_pos) = find_mapping_colon(k_text) else {
                    return Err(YamlError {
                        line: k_line,
                        message: format!("expected mapping key: value, got '{k_text}'"),
                    });
                };
                let sib_key = unquote_key(k_text[..c_pos].trim(), k_line)?;
                if map.contains_key(&sib_key) {
                    return Err(YamlError {
                        line: k_line,
                        message: format!("duplicate YAML key '{sib_key}'"),
                    });
                }
                let sib_rest = k_text[c_pos + 1..].trim();
                *cursor += 1;
                let sib_val = if sib_rest.is_empty() {
                    if let Some(&(_, next_indent, _)) = lines.get(*cursor)
                        && next_indent > item_indent
                    {
                        parse_node(lines, raw_lines, cursor, next_indent, depth + 1)?
                    } else if let Some(&(_, next_indent, next_text)) = lines.get(*cursor)
                        && next_indent == item_indent
                        && (next_text == "-" || next_text.starts_with("- "))
                    {
                        // YAML allows sequence items aligned directly with parent mapping key
                        parse_sequence(lines, raw_lines, cursor, next_indent, depth + 1)?
                    } else {
                        Value::Null
                    }
                } else if sib_rest == "|" || sib_rest == ">" || sib_rest == "|-" || sib_rest == ">-"
                {
                    read_block_scalar(
                        raw_lines,
                        lines,
                        cursor,
                        item_indent,
                        sib_rest.starts_with('>'),
                    )
                } else {
                    parse_scalar(sib_rest, k_line)?
                };
                map.insert(sib_key, sib_val);
            }

            items.push(Value::Object(map));
        } else {
            *cursor += 1;
            items.push(parse_scalar(after_dash, line_no)?);
        }
    }
    Ok(Value::Array(items))
}

fn parse_mapping(
    lines: &[(usize, usize, &str)],
    raw_lines: &[&str],
    cursor: &mut usize,
    indent: usize,
    depth: usize,
) -> Result<Value, YamlError> {
    let mut map = BTreeMap::new();
    while let Some(&(line_no, cur_indent, text)) = lines.get(*cursor) {
        if cur_indent < indent {
            break;
        }
        if cur_indent > indent {
            return Err(YamlError {
                line: line_no,
                message: "unexpected indentation inside mapping".into(),
            });
        }
        if text == "-" || text.starts_with("- ") {
            break;
        }
        let Some(colon_pos) = find_mapping_colon(text) else {
            return Err(YamlError {
                line: line_no,
                message: format!("expected mapping entry 'key: value', got '{text}'"),
            });
        };
        let key = unquote_key(text[..colon_pos].trim(), line_no)?;
        if map.contains_key(&key) {
            return Err(YamlError {
                line: line_no,
                message: format!("duplicate YAML key '{key}'"),
            });
        }
        let rest = text[colon_pos + 1..].trim();
        *cursor += 1;

        let val = if rest.is_empty() {
            if let Some(&(_, next_indent, _)) = lines.get(*cursor)
                && next_indent > indent
            {
                parse_node(lines, raw_lines, cursor, next_indent, depth + 1)?
            } else if let Some(&(_, next_indent, next_text)) = lines.get(*cursor)
                && next_indent == indent
                && (next_text == "-" || next_text.starts_with("- "))
            {
                parse_sequence(lines, raw_lines, cursor, next_indent, depth + 1)?
            } else {
                Value::Null
            }
        } else if rest == "|" || rest == ">" || rest == "|-" || rest == ">-" {
            read_block_scalar(raw_lines, lines, cursor, indent, rest.starts_with('>'))
        } else {
            parse_scalar(rest, line_no)?
        };
        map.insert(key, val);
    }
    Ok(Value::Object(map))
}

fn read_block_scalar(
    raw_lines: &[&str],
    lines: &[(usize, usize, &str)],
    cursor: &mut usize,
    parent_indent: usize,
    folded: bool,
) -> Value {
    let start_line = if *cursor > 0 { lines[*cursor - 1].0 } else { 0 };
    let next_nonempty = lines.get(*cursor).map(|l| (l.0, l.1));
    let Some((_, block_indent)) = next_nonempty.filter(|(_, ind)| *ind > parent_indent) else {
        return Value::String(String::new());
    };
    let mut parts = Vec::new();
    let mut last_line_consumed = start_line;
    for (idx, raw) in raw_lines.iter().enumerate().skip(start_line) {
        let line_no = idx + 1;
        let trimmed_end = raw.trim_end_matches('\r');
        if trimmed_end.trim().is_empty() {
            parts.push(String::new());
            last_line_consumed = line_no;
            continue;
        }
        let spaces = trimmed_end.bytes().take_while(|b| *b == b' ').count();
        if spaces < block_indent {
            break;
        }
        parts.push(trimmed_end[block_indent..].to_string());
        last_line_consumed = line_no;
    }
    while let Some(&(ln, _, _)) = lines.get(*cursor) {
        if ln <= last_line_consumed {
            *cursor += 1;
        } else {
            break;
        }
    }
    while parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    let sep = if folded { " " } else { "\n" };
    Value::String(parts.join(sep))
}

fn parse_scalar(raw: &str, line_no: usize) -> Result<Value, YamlError> {
    let s = raw.trim();
    if s.is_empty() || s == "null" || s == "~" {
        return Ok(Value::Null);
    }
    if s.starts_with('&') || s.starts_with('*') {
        return Err(YamlError {
            line: line_no,
            message: "YAML anchors and aliases are disabled for safety".into(),
        });
    }
    if s == "true" || s == "True" || s == "TRUE" {
        return Ok(Value::Bool(true));
    }
    if s == "false" || s == "False" || s == "FALSE" {
        return Ok(Value::Bool(false));
    }
    if s.starts_with('"') {
        return parse_double_quoted(s, line_no).map(Value::String);
    }
    if s.starts_with('\'') {
        return parse_single_quoted(s, line_no).map(Value::String);
    }
    if s.starts_with('[') && s.ends_with(']') {
        return parse_flow_array(&s[1..s.len() - 1], line_no);
    }
    if s.starts_with('{') && s.ends_with('}') {
        return parse_flow_map(&s[1..s.len() - 1], line_no);
    }
    if let Ok(i) = s.parse::<i64>() {
        return Ok(Value::Number(i as f64));
    }
    if let Ok(f) = s.parse::<f64>()
        && f.is_finite()
        && !s.eq_ignore_ascii_case("nan")
        && !s.eq_ignore_ascii_case("inf")
    {
        return Ok(Value::Number(f));
    }
    Ok(Value::String(s.to_string()))
}

fn parse_flow_array(inner: &str, line_no: usize) -> Result<Value, YamlError> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return Ok(Value::Array(vec![]));
    }
    let parts = split_flow_items(trimmed)?;
    let mut items = Vec::with_capacity(parts.len());
    for part in parts {
        items.push(parse_scalar(part, line_no)?);
    }
    Ok(Value::Array(items))
}

fn parse_flow_map(inner: &str, line_no: usize) -> Result<Value, YamlError> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return Ok(Value::Object(BTreeMap::new()));
    }
    let parts = split_flow_items(trimmed)?;
    let mut map = BTreeMap::new();
    for part in parts {
        let Some(pos) = find_mapping_colon(part) else {
            return Err(YamlError {
                line: line_no,
                message: format!("invalid flow map entry '{part}'"),
            });
        };
        let key = unquote_key(part[..pos].trim(), line_no)?;
        if map.contains_key(&key) {
            return Err(YamlError {
                line: line_no,
                message: format!("duplicate YAML key '{key}'"),
            });
        }
        let val = parse_scalar(part[pos + 1..].trim(), line_no)?;
        map.insert(key, val);
    }
    Ok(Value::Object(map))
}

fn split_flow_items(s: &str) -> Result<Vec<&str>, YamlError> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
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
            '[' | '{' => depth += 1,
            ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(s[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    if in_single || in_double {
        return Err(YamlError {
            line: 0,
            message: "unterminated quote in YAML flow collection".into(),
        });
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    Ok(out)
}

fn parse_double_quoted(s: &str, line_no: usize) -> Result<String, YamlError> {
    if s.len() < 2 || !s.ends_with('"') {
        return Err(YamlError {
            line: line_no,
            message: "unterminated double-quoted string".into(),
        });
    }
    let inner = &s[1..s.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {
                    return Err(YamlError {
                        line: line_no,
                        message: "dangling escape in double-quoted string".into(),
                    });
                }
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn parse_single_quoted(s: &str, line_no: usize) -> Result<String, YamlError> {
    if s.len() < 2 || !s.ends_with('\'') {
        return Err(YamlError {
            line: line_no,
            message: "unterminated single-quoted string".into(),
        });
    }
    Ok(s[1..s.len() - 1].replace("''", "'"))
}

fn unquote_key(raw: &str, line_no: usize) -> Result<String, YamlError> {
    if raw.starts_with('"') {
        parse_double_quoted(raw, line_no)
    } else if raw.starts_with('\'') {
        parse_single_quoted(raw, line_no)
    } else {
        Ok(raw.to_string())
    }
}

fn find_mapping_colon(s: &str) -> Option<usize> {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let bytes = s.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'\'' => in_single = true,
            b'[' | b'{' => return None,
            b':' => {
                let next = bytes.get(idx + 1).copied();
                if next.is_none() || next == Some(b' ') || next == Some(b'\t') {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn strip_inline_comment(s: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let bytes = s.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'\'' => in_single = true,
            b'#' if idx == 0 || bytes[idx - 1] == b' ' || bytes[idx - 1] == b'\t' => {
                return &s[..idx];
            }
            _ => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_reality_contract_yaml() {
        let yaml = r#"
schema_version: "1.0"
contract:
  id: "order-idempotency"
  name: "Order Creation Idempotency"
  version: 1
scope:
  services: ["order-service", "order-db"]
  environments:
    - "local"
    - "testing"
requirements:
  - id: "req-1"
    actions:
      - operation: "POST /orders"
    expected:
      - "Only one order created"
    severity: "critical"
verification:
  methods:
    - "api"
"#;
        let val = parse_yaml(yaml).unwrap();
        assert_eq!(val.get_str("schema_version"), Some("1.0"));
        assert_eq!(val.get("contract").unwrap().get_i64("version"), Some(1));
        assert_eq!(
            val.get("scope")
                .unwrap()
                .get_array("services")
                .unwrap()
                .len(),
            2
        );
        let reqs = val.get_array("requirements").unwrap();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].get_str("id"), Some("req-1"));
        assert_eq!(reqs[0].get_str("severity"), Some("critical"));
    }

    #[test]
    fn rejects_tabs_duplicates_and_anchors() {
        assert!(parse_yaml("a:\n\tb: 1\n").is_err());
        assert!(parse_yaml("a: 1\na: 2\n").is_err());
        assert!(parse_yaml("a: &anchor 1\nb: *anchor\n").is_err());
    }
}
