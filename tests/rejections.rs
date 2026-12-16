mod common;

use std::process::Output;

use common::{assert_success, code, run, stderr};

fn run_forward(input: &[u8]) -> Output {
    run(&["-m"], input)
}

fn run_reverse(input: &[u8]) -> Output {
    run(&["-m", "-u"], input)
}

fn assert_data_error_loose(
    output: &Output,
    prefix: &str,
    reason_fragment: &str,
    hint_fragment: &str,
) {
    assert_eq!(code(output), 4, "stderr: {}", stderr(output));
    assert!(output.stdout.is_empty(), "data error wrote stdout");
    let text = stderr(output);
    assert!(text.starts_with(prefix), "stderr = {text:?}");
    assert!(text.ends_with('\n'), "stderr = {text:?}");
    assert!(!text.contains('\x1b'), "stderr contains ESC: {text:?}");
    assert!(!text.contains("panicked"), "stderr = {text:?}");
    let Some((diagnostic, hint_line)) = text.split_once("\nhint: ") else {
        panic!("missing hint line: {text:?}");
    };
    assert!(
        !diagnostic[prefix.len()..].trim().is_empty(),
        "missing reason"
    );
    if !reason_fragment.is_empty() {
        assert!(diagnostic.contains(reason_fragment), "stderr = {text:?}");
    }
    assert!(!hint_line.trim().is_empty(), "missing hint");
    if !hint_fragment.is_empty() {
        assert!(hint_line.contains(hint_fragment), "stderr = {text:?}");
    }
}

fn assert_data_error(
    output: &Output,
    line: u64,
    column: u64,
    reason_fragment: &str,
    hint_fragment: &str,
) {
    let prefix = format!("json-trails: <stdin>:{line}:{column}: ");
    assert_data_error_loose(output, &prefix, reason_fragment, hint_fragment);
}

fn assert_conflict(
    output: &Output,
    line: u64,
    column: u64,
    path: &str,
    old_type: &str,
    new_requirement: &str,
) {
    assert_eq!(code(output), 4, "stderr: {}", stderr(output));
    assert!(output.stdout.is_empty(), "conflict wrote stdout");
    let text = stderr(output);
    let prefix =
        format!("json-trails: <stdin>:{line}:{column}: type conflict at {path}: old type = ");
    assert!(text.starts_with(&prefix), "stderr = {text:?}");
    let rest = &text[prefix.len()..];
    assert!(rest.starts_with(old_type), "old type mismatch: {text:?}");
    let requirement = format!(", new requirement = {new_requirement}");
    assert!(text.contains(&requirement), "stderr = {text:?}");
    let Some((_, hint_line)) = text.split_once("\nhint: ") else {
        panic!("missing conflict hint: {text:?}");
    };
    assert!(!hint_line.trim().is_empty(), "missing conflict hint");
    assert!(text.ends_with('\n'), "stderr = {text:?}");
    assert!(!text.contains('\x1b'), "stderr contains ESC: {text:?}");
    assert!(!text.contains("panicked"), "stderr = {text:?}");
}

fn nested_statement(segments: usize, rhs: &str) -> Vec<u8> {
    let mut statement = String::from("json");
    for _ in 0..segments {
        statement.push_str(".a");
    }
    statement.push_str(" = ");
    statement.push_str(rhs);
    statement.push_str(";\n");
    statement.into_bytes()
}

#[test]
fn rejects_strict_json_violations() {
    let cases: &[(&[u8], u64, &str, &str)] = &[
        (b"", 1, "expected a JSON value", "provide one JSON value"),
        (
            b"null trailing",
            6,
            "trailing content after JSON value",
            "remove extra characters",
        ),
        (
            b"// comment",
            1,
            "expected a JSON value",
            "provide one JSON value",
        ),
        (b"NaN", 1, "expected a JSON value", "provide one JSON value"),
        (
            b"Infinity",
            1,
            "expected a JSON value",
            "provide one JSON value",
        ),
        (
            b"[1,]",
            4,
            "expected a JSON value",
            "provide one JSON value",
        ),
        (
            b"{\"a\":1,}",
            8,
            "expected a double-quoted object key",
            "start every object key",
        ),
        (
            b"truX",
            4,
            "invalid JSON literal",
            "write true, false, or null",
        ),
        (
            b"[+1]",
            2,
            "expected a JSON value",
            "provide one JSON value",
        ),
        (b"\"\\x\"", 3, "invalid escape sequence", "or \\uXXXX"),
        (
            b"\"\\uD800x\"",
            8,
            "high surrogate without a low surrogate",
            "follow each high surrogate",
        ),
        (
            b"\"\x01\"",
            2,
            "unescaped control character",
            "escape control characters",
        ),
        (b"[01]", 3, "leading zero in number", "remove leading zeros"),
        (
            b"[1e+]",
            5,
            "expected digit in exponent",
            "write at least one digit after",
        ),
        (
            b"\"\xFF\"",
            2,
            "invalid UTF-8 sequence",
            "save the input as valid UTF-8",
        ),
        (
            b"\xEF\xBB\xBF{}",
            1,
            "UTF-8 byte order mark is not allowed",
            "without a byte order mark",
        ),
    ];

    for &(input, column, reason, hint) in cases {
        let output = run_forward(input);
        assert_data_error(&output, 1, column, reason, hint);
    }
}

#[test]
fn rejects_duplicate_keys_after_escape_decoding() {
    let cases: &[(&[u8], u64)] = &[
        (br#"{"a":1,"\u0061":2}"#, 8),
        (r#"{"😀":1,"\uD83D\uDE00":2}"#.as_bytes(), 11),
    ];
    for &(input, column) in cases {
        let output = run_forward(input);
        assert_data_error(
            &output,
            1,
            column,
            "duplicate object key",
            "remove or rename the duplicate key",
        );
    }
}

#[test]
fn reports_physical_lines_and_byte_columns() {
    let cases: &[(&[u8], u64, u64)] = &[(r#"["中",?]"#.as_bytes(), 1, 8), (b"[1,\n ?]", 2, 2)];
    for &(input, line, column) in cases {
        let output = run_forward(input);
        assert_data_error(
            &output,
            line,
            column,
            "expected a JSON value",
            "provide one JSON value",
        );
    }
    let output = run_reverse("json.中 = ?;".as_bytes());
    assert_data_error(
        &output,
        1,
        12,
        "expected a JSON value",
        "write a double-quoted string",
    );
}

#[test]
fn enforces_json_container_depth_boundary() {
    let valid = format!("{}0{}", "[".repeat(128), "]".repeat(128));
    let output = run_forward(valid.as_bytes());
    assert_success(&output);
    assert_eq!(output.stdout.iter().filter(|&&b| b == b'\n').count(), 129);
    assert!(!output.stdout.contains(&b'\x1b'));

    let invalid = format!("{}0{}", "[".repeat(129), "]".repeat(129));
    let output = run_forward(invalid.as_bytes());
    assert_data_error(
        &output,
        1,
        129,
        "maximum container nesting depth exceeded",
        "reduce nesting",
    );
    assert!(stderr(&output).contains("limit = 128"));
}

#[test]
fn stream_array_counts_outer_array_toward_depth_limit() {
    let valid = format!("[{}0{}]", "[".repeat(127), "]".repeat(127));
    let output = run(&["-m", "--stream-array"], valid.as_bytes());
    assert_success(&output);
    assert!(output.stdout.starts_with(b"json = [];\njson[0] = [];\n"));
    assert_eq!(output.stdout.iter().filter(|&&b| b == b'\n').count(), 129);

    let invalid = format!("[{}0{}]", "[".repeat(128), "]".repeat(128));
    let output = run(&["-m", "--stream-array"], invalid.as_bytes());
    assert_eq!(code(&output), 4);
    assert_eq!(output.stdout.as_slice(), b"json = [];\n");
    let text = stderr(&output);
    assert!(text.starts_with("json-trails: <stdin>:"), "{text:?}");
    assert!(text.contains("record 1"), "{text:?}");
    assert!(text.contains("limit = 128"), "{text:?}");
    assert!(text.contains("\nhint: "), "{text:?}");
    assert!(!text.contains('\x1b'));
    assert!(!text.contains("panicked"));
}

#[test]
fn reverse_enforces_path_and_rhs_depth_boundary() {
    let output = run(&["-m", "-u", "--compact"], &nested_statement(128, "1"));
    assert_success(&output);
    assert_eq!(output.stdout.iter().filter(|&&b| b == b'{').count(), 128);
    assert!(output.stdout.ends_with(b"}\n"));

    let output = run(&["-m", "-u", "--compact"], &nested_statement(129, "1"));
    assert_data_error_loose(&output, "json-trails: <stdin>:", "", "");
    assert!(stderr(&output).contains("limit = 128"));

    let output = run(&["-m", "-u", "--compact"], &nested_statement(127, "{}"));
    assert_success(&output);
    assert_eq!(output.stdout.iter().filter(|&&b| b == b'{').count(), 128);

    let output = run(&["-m", "-u", "--compact"], &nested_statement(128, "{}"));
    assert_data_error_loose(&output, "json-trails: <stdin>:", "", "");
    assert!(stderr(&output).contains("limit = 128"));
}

#[test]
fn rejects_malformed_reverse_statements() {
    let cases: &[(&[u8], u64, &str, &str)] = &[
        (
            b"foo = 1;",
            1,
            "expected root 'json'",
            "start each assignment with lowercase json",
        ),
        (
            b"json.class = 1;",
            6,
            "reserved word cannot be used as a bare key",
            "write the key in brackets",
        ),
        (
            b"json[01] = 1;",
            7,
            "array index has a leading zero",
            "write 0 or a number",
        ),
        (
            b"json[-1] = 1;",
            6,
            "invalid character in array index",
            "use only ASCII digits",
        ),
        (
            b"json[+1] = 1;",
            6,
            "invalid character in array index",
            "use only ASCII digits",
        ),
        (
            b"json[1.0] = 1;",
            7,
            "invalid character in array index",
            "use only ASCII digits",
        ),
        (
            b"json[] = 1;",
            6,
            "expected an array index",
            "write an index",
        ),
        (
            b"json = +1;",
            8,
            "expected a decimal digit",
            "write a decimal digit",
        ),
        (
            b"json = 1e+;",
            11,
            "expected digit in exponent",
            "write at least one digit after",
        ),
        (
            b"json = 'x';",
            8,
            "expected a JSON value",
            "write a double-quoted string",
        ),
        (
            b"json = \"\\x\";",
            10,
            "invalid escape sequence",
            "or \\uXXXX",
        ),
        (
            b"json = {\"a\":1};",
            9,
            "expected '}' to close empty object",
            "only {}",
        ),
        (
            b"json = [1];",
            9,
            "expected ']' to close empty array",
            "only []",
        ),
        (
            b"json = 1; json.a = 2;",
            11,
            "unexpected content after ';'",
            "put each assignment on a single line",
        ),
        (
            b"\x1b[1;34mjson = 1;",
            1,
            "expected root 'json'",
            "start each assignment",
        ),
    ];
    for &(input, column, reason, hint) in cases {
        let output = run_reverse(input);
        assert_data_error(&output, 1, column, reason, hint);
    }
}

#[test]
fn missing_semicolon_on_second_line_matches_contract() {
    let output = run_reverse(b"json = {};\njson.a = 2");
    assert_eq!(code(&output), 4);
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        "json-trails: <stdin>:2:11: expected ';' after value\n\
hint: end each assignment with a semicolon\n"
    );
}

#[test]
fn scalar_is_replaced_by_container_when_descending() {
    let output = run(&["-m", "-u", "--compact"], b"json.a = 1;\njson.a.x = 2;");
    assert_success(&output);
    assert_eq!(output.stdout.as_slice(), b"{\"a\":{\"x\":2}}\n");
}

#[test]
fn reports_conflicts_with_path_types_and_segment_location() {
    let cases = [
        (
            b"json = {};\njson = [];".as_slice(),
            2,
            1,
            "json",
            "object",
            "array",
        ),
        (
            b"json[0] = {};\njson[0] = [];".as_slice(),
            2,
            5,
            "json[0]",
            "object",
            "array",
        ),
        (
            b"json.a = [];\njson.a.x = 1;".as_slice(),
            2,
            5,
            "json.a",
            "array",
            "object",
        ),
        (
            b"json.a.x = 1;\njson.a = 0;".as_slice(),
            2,
            5,
            "json.a",
            "object",
            "number",
        ),
        (
            b"json = {};\n  json = [];".as_slice(),
            2,
            3,
            "json",
            "object",
            "array",
        ),
        (
            b"json.a.x = 1;\n  json.a = 0;".as_slice(),
            2,
            7,
            "json.a",
            "object",
            "number",
        ),
        (
            "json.中.a = [];\njson.中.a.x = 1;".as_bytes(),
            2,
            9,
            "json.中.a",
            "array",
            "object",
        ),
        (
            b"json[\"x.y\"] = [];\njson[\"x.y\"].z = 1;".as_slice(),
            2,
            5,
            "json[\"x.y\"]",
            "array",
            "object",
        ),
        (
            b"json[\"x.y\"].a = [];\njson[\"x.y\"].a.z = 1;".as_slice(),
            2,
            12,
            "json[\"x.y\"].a",
            "array",
            "object",
        ),
    ];
    for (input, line, column, path, old_type, new_requirement) in cases {
        let output = run_reverse(input);
        assert_conflict(&output, line, column, path, old_type, new_requirement);
    }
}

#[test]
fn enforces_reverse_index_bounds_and_sparse_limit() {
    let output = run_reverse(b"json[4294967295] = {};\njson[4294967295] = [];");
    assert_conflict(&output, 2, 5, "json[4294967295]", "object", "array");
    assert!(!stderr(&output).contains("out of range"));

    let output = run_reverse(b"json[4294967296] = 1;");
    assert_data_error(&output, 1, 15, "array index is out of range", "4294967295");

    let output = run_reverse(b"json[4294967295] = 1;");
    assert_data_error_loose(&output, "json-trails: <stdin>:", "", "");
    let text = stderr(&output);
    assert!(text.contains("limit = 1000000"), "{text:?}");
    assert!(!text.contains("out of range"), "{text:?}");
}
