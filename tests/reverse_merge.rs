mod common;

use std::process::Output;

use common::{assert_success, code, run, stderr};

fn reverse(input: &[u8], compact: bool) -> Output {
    let args: &[&str] = if compact {
        &["-u", "--compact"]
    } else {
        &["-u"]
    };
    run(args, input)
}

fn assert_ok(output: &Output, expected: &[u8]) {
    assert_success(output);
    assert_eq!(output.stdout.as_slice(), expected);
}

fn assert_data_error_at(output: &Output, line: u32, column: u32, needles: &[&str]) {
    assert_eq!(code(output), 4, "stderr: {}", stderr(output));
    assert!(
        output.stdout.is_empty(),
        "stdout bytes: {}",
        output.stdout.len()
    );
    let text = stderr(output);
    let prefix = format!("json-trails: <stdin>:{line}:{column}:");
    assert!(
        text.starts_with(&prefix),
        "expected prefix {prefix:?}, got {text:?}"
    );
    for needle in needles {
        assert!(text.contains(*needle), "missing {needle:?} in {text:?}");
    }
    assert!(text.contains("hint:"), "missing hint in {text:?}");
    assert!(!output.stderr.contains(&0x1b));
}

fn assert_limit_error(output: &Output, line: u32, column: u32) {
    assert_data_error_at(output, line, column, &["implicit null"]);
    let text = stderr(output);
    let has_limit = text.contains("1000000") || text.contains("1,000,000");
    assert!(has_limit, "missing threshold in {text:?}");
}

fn nested_assignment(depth: usize) -> String {
    let mut input = String::from("json");
    for _ in 0..depth {
        input.push_str(".a");
    }
    input.push_str(" = 1;\n");
    input
}

#[test]
fn section_one_roundtrip_and_filtered_restore() {
    let full = concat!(
        "json = {};\n",
        "json.a = [];\n",
        "json.a[0] = {};\n",
        "json.a[0][\"x.y\"] = \"A\\nB\";\n",
        "json.a[1] = [];\n",
        "json.z = null;\n",
        "json[\"0\"] = false;\n",
    );
    let expected = b"{\"0\":false,\"a\":[{\"x.y\":\"A\\nB\"},[]],\"z\":null}\n";
    assert_ok(&reverse(full.as_bytes(), true), expected);

    let filtered = b"json.a[0][\"x.y\"] = \"A\\nB\";\n";
    let expected = b"{\"a\":[{\"x.y\":\"A\\nB\"}]}\n";
    assert_ok(&reverse(filtered, true), expected);
}

#[test]
fn section_five_success_rows() {
    let inputs = [
        "json.b[2].x = 1;\njson.b[0] = 7;\njson.b = [];\njson = {};\n",
        "json.a = 1;\njson[\"a\"] = false;\n",
        "json[1] = 5;\njson[1] = null;\n",
        "json = 3;\njson.a = null;\njson.a.x = \"t\";\n",
    ];
    let expected = [
        "{\"b\":[7,null,{\"x\":1}]}\n",
        "{\"a\":false}\n",
        "[null,null]\n",
        "{\"a\":{\"x\":\"t\"}}\n",
    ];
    for (input, want) in inputs.into_iter().zip(expected) {
        assert_ok(&reverse(input.as_bytes(), true), want.as_bytes());
    }
}

#[test]
fn section_five_and_container_conflicts() {
    let cases = [
        (
            "json.a.x = 1;\njson.a = 0;\n",
            2,
            5,
            "json.a",
            "object",
            "number",
        ),
        (
            "json.a = [];\njson.a.x = 1;\n",
            2,
            5,
            "json.a",
            "array",
            "object",
        ),
        (
            "json[0] = {};\njson[0] = [];\n",
            2,
            5,
            "json[0]",
            "object",
            "array",
        ),
        (
            "json[0] = [];\njson[0] = {};\n",
            2,
            5,
            "json[0]",
            "array",
            "object",
        ),
        (
            "json.a = {};\njson.a[0] = 1;\n",
            2,
            5,
            "json.a",
            "object",
            "array",
        ),
        ("json = {};\njson = 1;\n", 2, 1, "json", "object", "number"),
        (
            "json.a.b = {};\njson.a.b = 1;\n",
            2,
            7,
            "json.a.b",
            "object",
            "number",
        ),
    ];
    for (input, line, column, path, old, new) in cases {
        let output = reverse(input.as_bytes(), true);
        assert_data_error_at(&output, line, column, &[path, old, new]);
    }
}

#[test]
fn scalar_replacement_and_container_merging() {
    let input = "json.x = 5;\njson.x = [];\njson.x[0] = 1;\njson.x = [];\njson.x[1] = 2;\njson.y = null;\njson.y = {};\njson.y.z = \"ok\";\n";
    let expected = b"{\"x\":[1,2],\"y\":{\"z\":\"ok\"}}\n";
    assert_ok(&reverse(input.as_bytes(), true), expected);
}

#[test]
fn missing_root_reordered_parents_and_decoded_duplicates() {
    let input = "json.a.b = 1;\njson.a.c = 2;\njson.a = {};\njson = {};\njson[\"a\"][\"b\"] = 3;\njson.a.c = false;\n";
    let expected = b"{\"a\":{\"b\":3,\"c\":false}}\n";
    assert_ok(&reverse(input.as_bytes(), true), expected);
}

#[test]
fn blank_lines_separators_crlf_and_no_final_lf() {
    let input = b" \t\r\n\t--\t\r\njson.a = 1;\r\n   \n--\t\njson.b[1] = 2;";
    let expected = b"{\"a\":1,\"b\":[null,2]}\n";
    assert_ok(&reverse(input, true), expected);
}

#[test]
fn no_assignments_is_rejected_without_output() {
    let empty = reverse(b"", true);
    assert_data_error_at(&empty, 1, 1, &["no assignments found"]);

    let separators = reverse(b" \t\n--\n\t--\t\n", true);
    assert_data_error_at(&separators, 4, 1, &["no assignments found"]);
}

#[test]
fn sparse_boundaries_and_temporary_gaps() {
    let filled = b"json[2] = 2;\njson[1] = 1;\njson[0] = 0;\n";
    assert_ok(&reverse(filled, true), b"[0,1,2]\n");

    let output = reverse(b"json[1000000] = null;\n", true);
    let mut expected = Vec::with_capacity(5_000_007);
    expected.push(b'[');
    expected.extend_from_slice(b"null");
    for _ in 0..1_000_000 {
        expected.extend_from_slice(b",null");
    }
    expected.extend_from_slice(b"]\n");
    assert_eq!(expected.len(), 5_000_007);
    assert_ok(&output, &expected);

    let over = reverse(b"json[1000001] = 1;\n", true);
    assert_limit_error(&over, 2, 1);

    let max_index = reverse(b"json[4294967295] = 1;\n", true);
    assert_limit_error(&max_index, 2, 1);

    let out_of_range = reverse(b"json[4294967296] = 1;\n", true);
    assert_eq!(code(&out_of_range), 4);
    assert!(out_of_range.stdout.is_empty());
    let text = stderr(&out_of_range);
    assert!(text.starts_with("json-trails: <stdin>:1:"));
    assert!(text.contains("hint:"));
    assert!(!text.contains("implicit null"));
    assert!(!out_of_range.stderr.contains(&0x1b));
}

#[test]
fn pretty_and_compact_formatting() {
    let row = "json.b[2].x = 1;\njson.b[0] = 7;\njson.b = [];\njson = {};\n";
    let pretty = "{\n  \"b\": [\n    7,\n    null,\n    {\n      \"x\": 1\n    }\n  ]\n}\n";
    assert_ok(&reverse(row.as_bytes(), false), pretty.as_bytes());
    assert_ok(
        &reverse(row.as_bytes(), true),
        b"{\"b\":[7,null,{\"x\":1}]}\n",
    );

    let empties = "json.a = {};\njson.b = [];\n";
    let pretty_empty = "{\n  \"a\": {},\n  \"b\": []\n}\n";
    assert_ok(&reverse(empties.as_bytes(), false), pretty_empty.as_bytes());
    assert_ok(&reverse(empties.as_bytes(), true), b"{\"a\":{},\"b\":[]}\n");
}

#[test]
fn reverse_key_order_and_canonical_escaping() {
    let input = "json[\"z\"] = 1;\njson[\"a\"] = 2;\njson[\"a.b\"] = 3;\njson[\"\\u0061\"] = 4;\njson[\"\"] = 5;\njson[\"0\"] = 6;\njson[\"quote\\\"slash\\\\\"] = 7;\n";
    let expected = "{\"\":5,\"0\":6,\"a\":4,\"a.b\":3,\"quote\\\"slash\\\\\":7,\"z\":1}\n";
    assert_ok(&reverse(input.as_bytes(), true), expected.as_bytes());
}

#[test]
fn reverse_depth_limit() {
    let accepted = reverse(nested_assignment(128).as_bytes(), true);
    assert_eq!(code(&accepted), 0);
    assert!(accepted.stderr.is_empty());
    assert_eq!(accepted.stdout.iter().filter(|&&b| b == b'{').count(), 128);
    assert_eq!(accepted.stdout.iter().filter(|&&b| b == b'}').count(), 128);

    let rejected = reverse(nested_assignment(129).as_bytes(), true);
    assert_eq!(code(&rejected), 4);
    assert!(rejected.stdout.is_empty());
    let text = stderr(&rejected);
    assert!(text.starts_with("json-trails: <stdin>:1:"));
    assert!(text.contains("128"));
    assert!(text.contains("depth"));
    assert!(text.contains("hint:"));
}
