use std::fs;
use std::path::Path;
use verprax_core::crypto::sha256_hex;
use verprax_core::json::Value;
use verprax_domain::DomainError;
use verprax_security::{confine_path, is_secret_file_path};

/// Independently parsed and SHA-256-verified test artifact summary.
#[derive(Debug, Clone)]
pub struct ParsedArtifactSummary {
    pub path: String,
    pub sha256: String,
    pub bytes: usize,
    pub format: String, // junit_xml | cargo_json | tap | json_report | raw_opaque
    pub tests_total: Option<usize>,
    pub tests_failed: Option<usize>,
    pub failing_test_names: Vec<String>,
}

/// Safely reads, hashes (SHA-256), and parses a workspace-confined non-secret verification artifact.
/// Supports JUnit XML (`<testsuite>` / `<testcase>` / `<failure>`), TAP, Cargo/JSON test summaries, and opaque files.
pub fn verify_and_parse_artifact(
    workspace_root: &Path,
    relative: &Path,
) -> Result<ParsedArtifactSummary, DomainError> {
    if is_secret_file_path(relative) {
        return Err(DomainError::Unauthorized(
            "refusing to read or hash secret/credential artifact".into(),
        ));
    }
    let confined = confine_path(workspace_root, relative)?;
    if is_secret_file_path(&confined) {
        return Err(DomainError::Unauthorized(
            "refusing to read or hash secret/credential artifact".into(),
        ));
    }
    let meta = fs::metadata(&confined)
        .map_err(|e| DomainError::NotFound(format!("artifact not found or unreadable: {e}")))?;
    if meta.len() > 16 * 1024 * 1024 {
        return Err(DomainError::Validation(
            "artifact exceeds 16 MiB verification cap".into(),
        ));
    }
    let bytes = fs::read(&confined)
        .map_err(|e| DomainError::NotFound(format!("artifact not found or unreadable: {e}")))?;
    let sha256 = sha256_hex(&bytes);
    let path_str = relative.to_string_lossy().replace('\\', "/");

    let text = String::from_utf8_lossy(&bytes);
    let lower_path = path_str.to_ascii_lowercase();

    let (format, tests_total, tests_failed, failing_test_names) = if lower_path.ends_with(".xml")
        || text.contains("<testsuite")
        || text.contains("<testsuites")
    {
        let (t, f, names) = parse_junit_xml(&text);
        ("junit_xml".to_string(), Some(t), Some(f), names)
    } else if lower_path.ends_with(".tap") || text.lines().any(|l| l.starts_with("TAP version")) {
        let (t, f, names) = parse_tap(&text);
        ("tap".to_string(), Some(t), Some(f), names)
    } else if lower_path.ends_with(".json") || text.trim_start().starts_with('{') {
        if let Some((t, f, names)) = parse_json_test_report(&text) {
            ("json_report".to_string(), Some(t), Some(f), names)
        } else {
            ("raw_opaque".to_string(), None, None, vec![])
        }
    } else if text.contains("test result:")
        && (text.contains("passed;") || text.contains("failed;"))
    {
        let (t, f, names) = parse_cargo_text_output(&text);
        ("cargo_test_output".to_string(), Some(t), Some(f), names)
    } else {
        ("raw_opaque".to_string(), None, None, vec![])
    };

    Ok(ParsedArtifactSummary {
        path: path_str,
        sha256,
        bytes: bytes.len(),
        format,
        tests_total,
        tests_failed,
        failing_test_names,
    })
}

/// Parses JUnit XML counts and failing `<testcase>` names without external XML dependencies.
pub fn parse_junit_xml(xml: &str) -> (usize, usize, Vec<String>) {
    let mut suite_tests = 0usize;
    let mut suite_failures = 0usize;
    let mut case_count = 0usize;
    let mut failing_names = Vec::new();

    // Parse <testsuite ... tests="N" failures="M" errors="E">
    let mut rest = xml;
    while let Some(pos) = rest.find("<testsuite") {
        let after = &rest[pos..];
        // Skip <testsuites> wrapper tag when reading individual <testsuite> tags
        if let Some(stripped) = after.strip_prefix("<testsuites") {
            rest = stripped;
            continue;
        }
        let end = after.find('>').unwrap_or(after.len());
        let tag = &after[..end];
        if let Some(n) = extract_xml_attr(tag, "tests").and_then(|s| s.parse::<usize>().ok()) {
            suite_tests += n;
        }
        if let Some(n) = extract_xml_attr(tag, "failures").and_then(|s| s.parse::<usize>().ok()) {
            suite_failures += n;
        }
        if let Some(n) = extract_xml_attr(tag, "errors").and_then(|s| s.parse::<usize>().ok()) {
            suite_failures += n;
        }
        rest = &after[end..];
    }

    // Parse <testcase ...> blocks for exact failing test names
    let mut tc_rest = xml;
    while let Some(pos) = tc_rest.find("<testcase") {
        let after = &tc_rest[pos..];
        let tag_end = after.find('>').unwrap_or(after.len());
        let open_tag = &after[..tag_end];
        let name = extract_xml_attr(open_tag, "name").unwrap_or("unnamed_test");
        let classname = extract_xml_attr(open_tag, "classname");
        case_count += 1;

        if open_tag.ends_with('/') {
            tc_rest = &after[tag_end + 1..];
            continue;
        }
        let body_start = tag_end + 1;
        let close_pos = after[body_start..]
            .find("</testcase>")
            .map(|p| body_start + p)
            .unwrap_or(after.len());
        let body = &after[body_start..close_pos];
        if body.contains("<failure") || body.contains("<error") {
            let full = match classname {
                Some(cn) if !cn.is_empty() => format!("{cn}::{name}"),
                _ => name.to_string(),
            };
            if failing_names.len() < 25 && !failing_names.contains(&full) {
                failing_names.push(full);
            }
        }
        tc_rest = &after[close_pos.min(after.len())..];
    }

    let total = suite_tests.max(case_count);
    let failed = suite_failures.max(failing_names.len());
    (total, failed, failing_names)
}

fn extract_xml_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    for quote in ['"', '\''] {
        let needle = format!("{attr}={quote}");
        let mut offset = 0usize;
        while let Some(rel) = tag[offset..].find(&needle) {
            let pos = offset + rel;
            let boundary_ok = pos == 0 || bytes[pos - 1].is_ascii_whitespace();
            if boundary_ok {
                let start = pos + needle.len();
                if let Some(end) = tag[start..].find(quote) {
                    return Some(&tag[start..start + end]);
                }
            }
            offset = pos + 1;
        }
    }
    None
}

/// Parses TAP (Test Anything Protocol) `ok` / `not ok` lines.
pub fn parse_tap(text: &str) -> (usize, usize, Vec<String>) {
    let mut total = 0usize;
    let mut failed = 0usize;
    let mut names = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("ok ") {
            let _ = rest;
            total += 1;
        } else if let Some(rest) = t.strip_prefix("not ok ") {
            total += 1;
            failed += 1;
            if names.len() < 25 {
                names.push(rest.trim().to_string());
            }
        }
    }
    (total, failed, names)
}

/// Parses Cargo `test` stdout text lines (`test foo::bar ... FAILED` & `test result: ...`).
pub fn parse_cargo_text_output(text: &str) -> (usize, usize, Vec<String>) {
    let mut total = 0usize;
    let mut failed = 0usize;
    let mut names = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("test ") {
            if let Some(name) = rest.strip_suffix(" ... ok") {
                let _ = name;
                total += 1;
            } else if let Some(name) = rest.strip_suffix(" ... FAILED") {
                total += 1;
                failed += 1;
                if names.len() < 25 {
                    names.push(name.trim().to_string());
                }
            }
        }
    }
    (total, failed.max(names.len()), names)
}

/// Parses JSON test summary reports (generic `{passed, failed, total, failures}` or Cargo JSON event lines).
pub fn parse_json_test_report(text: &str) -> Option<(usize, usize, Vec<String>)> {
    if let Ok(val) = Value::parse(text)
        && val.is_object()
    {
        let passed = val
            .get_u64("passed")
            .or_else(|| val.get_u64("numPassedTests"))
            .unwrap_or(0) as usize;
        let failed = val
            .get_u64("failed")
            .or_else(|| val.get_u64("numFailedTests"))
            .unwrap_or(0) as usize;
        let total = val
            .get_u64("total")
            .or_else(|| val.get_u64("numTotalTests"))
            .map(|n| n as usize)
            .unwrap_or(passed + failed);
        if total > 0 || val.get("passed").is_some() || val.get("failed").is_some() {
            let names = val
                .get_array("failures")
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().or_else(|| v.get_str("name")))
                        .take(25)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            return Some((total, failed, names));
        }
    }

    // Try NDJSON (e.g., `cargo test --format json -Z unstable-options` or Vitest/Go test -json)
    let mut total = 0usize;
    let mut failed = 0usize;
    let mut names = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(v) = Value::parse(trimmed) else {
            continue;
        };
        if v.get_str("type") == Some("test") {
            match v.get_str("event") {
                Some("ok") => total += 1,
                Some("failed") => {
                    total += 1;
                    failed += 1;
                    if let Some(n) = v.get_str("name")
                        && names.len() < 25
                    {
                        names.push(n.to_string());
                    }
                }
                _ => {}
            }
        } else if let Some(action) = v.get_str("Action")
            && v.get_str("Test").is_some()
        {
            match action {
                "pass" => total += 1,
                "fail" => {
                    total += 1;
                    failed += 1;
                    if let Some(n) = v.get_str("Test")
                        && names.len() < 25
                    {
                        names.push(n.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    if total > 0 {
        Some((total, failed, names))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_junit_xml_and_detects_failures() {
        let xml = r#"
<testsuites>
  <testsuite name="orders" tests="3" failures="1" errors="0">
    <testcase classname="orders::api" name="creates_order" />
    <testcase classname="orders::api" name="rejects_duplicate">
      <failure message="expected 1 row got 2"/>
    </testcase>
    <testcase classname="orders::api" name="validates_amount" />
  </testsuite>
</testsuites>"#;
        let (total, failed, names) = parse_junit_xml(xml);
        assert_eq!(total, 3);
        assert_eq!(failed, 1);
        assert_eq!(names, vec!["orders::api::rejects_duplicate"]);
    }

    #[test]
    fn parses_tap_cargo_and_ndjson_reports() {
        let (t, f, n) = parse_tap("TAP version 13\nok 1 - alpha\nnot ok 2 - beta\n");
        assert_eq!((t, f, n), (2, 1, vec!["2 - beta".to_string()]));

        let (ct, cf, cn) = parse_cargo_text_output(
            "test a::ok_one ... ok\ntest a::bad_one ... FAILED\ntest result: FAILED. 1 passed; 1 failed;\n",
        );
        assert_eq!((ct, cf, cn), (2, 1, vec!["a::bad_one".to_string()]));

        let (gt, gf, gn) = parse_json_test_report(
            "{\"Action\":\"pass\",\"Test\":\"TestA\"}\n{\"Action\":\"fail\",\"Test\":\"TestB\"}\n",
        )
        .unwrap();
        assert_eq!((gt, gf, gn), (2, 1, vec!["TestB".to_string()]));
    }
}
