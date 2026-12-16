mod common;

use std::collections::HashSet;
use std::fmt::Write as _;

use common::{code, stderr};

const SEED: u64 = 10;
const GENERATED_CASES: usize = 1_000;

const SPEC_CASES: &[&str] = &[
    r#"{"z":null,"a":[{"x.y":"A\nB"},[]],"0":false}"#,
    r#"{"":{},"class":[],"中文":"\uD83D\uDE00","a=b;[]":"\u0000\u2028\t"}"#,
    r#"[-0,1.2300E+02,9007199254740993,18446744073709551616,1e400,1e-999]"#,
    r#"{"a\"b":"\\","$x":true,"0":"0","e\u0301":1,"é":2}"#,
    "true",
    "false",
    "null",
    "-0.0",
    "\"text\"",
    "[]",
    "{}",
];

fn run(input: &[u8], args: &[&str], context: &str) -> Vec<u8> {
    let mut all = vec!["-m"];
    all.extend_from_slice(args);
    let output = common::run(&all, input);
    let error = stderr(&output);
    assert_eq!(code(&output), 0, "{context}: {args:?} failed: {error}");
    assert!(
        output.stderr.is_empty(),
        "{context}: unexpected stderr: {error}"
    );
    assert_eq!(
        output.stdout.last().copied(),
        Some(b'\n'),
        "{context}: no final LF"
    );
    assert!(
        !output.stdout.contains(&0x1b),
        "{context}: output contains ESC"
    );
    output.stdout
}

fn assert_bytes_eq(actual: &[u8], expected: &[u8], context: &str, what: &str) {
    assert_eq!(actual, expected, "{context}: {what}");
}

#[test]
fn spec_roundtrip_matrix_matches_reference() {
    let forward: [&[&str]; 2] = [&[], &["--no-sort"]];
    let reverse: [&[&str]; 2] = [&["-u"], &["-u", "--compact"]];
    for (index, case) in SPEC_CASES.iter().enumerate() {
        let bytes = case.as_bytes();
        let context = format!("spec case {index} input={case}");
        let canonical = run(bytes, &[], &context);
        for &flags in &forward {
            let lines = run(bytes, flags, &context);
            if flags.is_empty() {
                assert_bytes_eq(&lines, &canonical, &context, "repeated forward");
            }
            for &reverse_flags in &reverse {
                let restored = run(&lines, reverse_flags, &context);
                let expanded = run(&restored, &[], &context);
                assert_bytes_eq(&expanded, &canonical, &context, "roundtrip re-expansion");
            }
        }
    }
}

#[test]
fn spec_stream_matrix_matches_whole_document() {
    let mut array = String::from("[");
    for (index, case) in SPEC_CASES.iter().enumerate() {
        if index > 0 {
            array.push_str(",\n");
        }
        array.push_str(case);
    }
    array.push(']');
    let lines = SPEC_CASES.join("\r\n");
    let context = format!("spec stream matrix lines={lines:?} array={array:?}");
    let canonical = run(array.as_bytes(), &[], &context);

    for no_sort in [false, true] {
        let mut args = Vec::new();
        if no_sort {
            args.push("--no-sort");
        }
        args.push("-s");
        let from_lines = run(lines.as_bytes(), &args, &context);
        args.pop();
        args.push("--stream-array");
        let from_array = run(array.as_bytes(), &args, &context);
        args.pop();
        let whole = run(array.as_bytes(), &args, &context);
        assert_bytes_eq(&from_lines, &from_array, &context, "line vs array stream");
        assert_bytes_eq(&from_array, &whole, &context, "array stream vs whole");
        if !no_sort {
            assert_bytes_eq(&whole, &canonical, &context, "default forward repeat");
        }
        let restored = run(&from_lines, &["-u"], &context);
        let expanded = run(&restored, &[], &context);
        assert_bytes_eq(
            &expanded,
            &canonical,
            &context,
            "stream roundtrip re-expansion",
        );
    }
}

struct Rng {
    state: u64,
}

impl Rng {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn below(&mut self, upper: usize) -> usize {
        (self.next() % (upper as u64)) as usize
    }
}

enum Node {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

#[test]
fn generated_documents_roundtrip_and_are_stable() {
    let mut rng = Rng::new(SEED);
    for index in 0..GENERATED_CASES {
        let input_text = generate_document(&mut rng, index);
        let input = input_text.as_bytes();
        let context = format!("seed={SEED}, case={index}, input={input_text}");
        let canonical = run(input, &[], &context);
        let repeated = run(input, &[], &context);
        assert_bytes_eq(&repeated, &canonical, &context, "repeated default forward");

        let compact = run(&canonical, &["-u", "--compact"], &context);
        let expanded = run(&compact, &[], &context);
        assert_bytes_eq(&expanded, &canonical, &context, "compact roundtrip");
        if index % 10 == 0 {
            let compact_again = run(&canonical, &["-u", "--compact"], &context);
            assert_bytes_eq(
                &compact_again,
                &compact,
                &context,
                "repeated compact reverse",
            );
            let pretty = run(&canonical, &["-u"], &context);
            let pretty_expanded = run(&pretty, &[], &context);
            assert_bytes_eq(&pretty_expanded, &canonical, &context, "pretty roundtrip");
        }
        if index % 7 == 0 {
            let unsorted = run(input, &["--no-sort"], &context);
            let restored = run(&unsorted, &["-u", "--compact"], &context);
            let restored_expanded = run(&restored, &[], &context);
            assert_bytes_eq(
                &restored_expanded,
                &canonical,
                &context,
                "no-sort roundtrip",
            );
        }
    }
}

fn generate_document(rng: &mut Rng, index: usize) -> String {
    let depth = match index % 10 {
        0 => 0,
        1 | 2 => 1,
        3..=5 => 2 + rng.below(2),
        6 | 7 => 4 + rng.below(3),
        8 => 7 + rng.below(4),
        _ => rng.below(8),
    };
    let mut budget = 50 + rng.below(90);
    let force = depth > 0 && !index.is_multiple_of(3);
    let root = generate_value(rng, depth, &mut budget, force, index.is_multiple_of(17));
    let mut output = String::new();
    serialize(&root, &mut output);
    output
}

fn generate_value(
    rng: &mut Rng,
    depth: usize,
    budget: &mut usize,
    force: bool,
    wide: bool,
) -> Node {
    if depth == 0 || *budget == 0 {
        return generate_scalar(rng);
    }
    *budget -= 1;
    if !force && rng.below(100) >= 55 {
        return generate_scalar(rng);
    }
    let max_len = if wide {
        12
    } else if rng.below(10) == 0 {
        6
    } else {
        3
    };
    let len = if wide {
        1 + rng.below(12)
    } else {
        rng.below(max_len + 1)
    };
    if rng.below(2) == 0 {
        let mut items = Vec::with_capacity(len);
        for _ in 0..len {
            if *budget == 0 {
                break;
            }
            items.push(generate_value(rng, depth - 1, budget, false, false));
        }
        Node::Array(items)
    } else {
        let mut members = Vec::with_capacity(len);
        let mut used = HashSet::new();
        for position in 0..len {
            if *budget == 0 {
                break;
            }
            let key = unique_key(rng, &mut used, position);
            members.push((key, generate_value(rng, depth - 1, budget, false, false)));
        }
        Node::Object(members)
    }
}

fn unique_key(rng: &mut Rng, used: &mut HashSet<String>, position: usize) -> String {
    const KEYS: &[&str] = &[
        "a",
        "b",
        "z",
        "A",
        "0",
        "$id",
        "_x",
        "class",
        "true",
        "a.b",
        "",
        "中文",
        "é",
        "e\u{301}",
        "a=b;[]",
        "a\"b",
        "a\\b",
        "\n",
        "\t",
        "\u{0}",
        "x y",
        "$",
        "\u{7f}",
        "\u{80}",
        "😀",
        "4294967295",
    ];
    let base = KEYS[rng.below(KEYS.len())];
    let mut attempt = 0;
    loop {
        let candidate = if attempt == 0 {
            base.to_owned()
        } else {
            format!("{base}#{position}_{attempt}")
        };
        if used.insert(candidate.clone()) {
            return candidate;
        }
        attempt += 1;
    }
}

fn generate_scalar(rng: &mut Rng) -> Node {
    match rng.below(16) {
        0 => Node::Null,
        1 => Node::Bool(false),
        2 => Node::Bool(true),
        3..=8 => Node::Number(generate_number(rng)),
        _ => Node::String(generate_string(rng)),
    }
}

fn generate_number(rng: &mut Rng) -> String {
    const SPECIAL: &[&str] = &[
        "0",
        "-0",
        "-0.0",
        "0.0",
        "1.2300E+02",
        "9007199254740993",
        "18446744073709551616",
        "1e400",
        "1e-999",
        "123456789012345678901234567890",
        "0e0",
    ];
    if rng.below(4) == 0 {
        return SPECIAL[rng.below(SPECIAL.len())].to_owned();
    }
    let mut number = String::new();
    if rng.below(4) == 0 {
        number.push('-');
    }
    if rng.below(3) == 0 {
        number.push('0');
    } else {
        number.push(char::from(b'1' + (rng.below(9) as u8)));
        for _ in 0..rng.below(4) {
            number.push(char::from(b'0' + (rng.below(10) as u8)));
        }
    }
    if rng.below(2) == 0 {
        number.push('.');
        for _ in 0..1 + rng.below(4) {
            number.push(char::from(b'0' + (rng.below(10) as u8)));
        }
    }
    if rng.below(3) == 0 {
        number.push(if rng.below(2) == 0 { 'e' } else { 'E' });
        if rng.below(2) == 0 {
            number.push(if rng.below(2) == 0 { '+' } else { '-' });
        }
        for _ in 0..1 + rng.below(3) {
            number.push(char::from(b'0' + (rng.below(10) as u8)));
        }
    }
    number
}

fn generate_string(rng: &mut Rng) -> String {
    const CHARS: &str =
        "aZ0 \"\\/;=<>&\n\r\t\u{8}\u{c}\u{0}\u{7f}\u{80}é中😀\u{301}\u{2028}\u{2029}";
    let count = CHARS.chars().count();
    let mut text = String::new();
    for _ in 0..rng.below(13) {
        let index = rng.below(count);
        text.push(CHARS.chars().nth(index).expect("char index"));
    }
    text
}

fn serialize(node: &Node, output: &mut String) {
    match node {
        Node::Null => output.push_str("null"),
        Node::Bool(true) => output.push_str("true"),
        Node::Bool(false) => output.push_str("false"),
        Node::Number(number) => output.push_str(number),
        Node::String(text) => write_json_string(text, output),
        Node::Array(items) => {
            output.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                serialize(item, output);
            }
            output.push(']');
        }
        Node::Object(members) => {
            output.push('{');
            for (index, (key, value)) in members.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_json_string(key, output);
                output.push(':');
                serialize(value, output);
            }
            output.push('}');
        }
    }
}

fn write_json_string(value: &str, output: &mut String) {
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{8}' => output.push_str("\\b"),
            '\u{c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if (character as u32) < 0x20 => {
                write!(output, "\\u{:04X}", character as u32).expect("write string");
            }
            character => output.push(character),
        }
    }
    output.push('"');
}
