mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::{assert_success, code, run, stderr};

const RECORD_LIMIT: usize = 8_388_608;

fn assert_stdout(output: &Output, expected: &[u8]) {
    assert_eq!(output.stdout.as_slice(), expected);
}

fn assert_data_error(output: &Output, location: &str, reason: &str) {
    assert_eq!(code(output), 4, "{}", stderr(output));
    let text = stderr(output);
    assert!(text.contains("json-trails"), "missing program name: {text}");
    assert!(text.contains("<stdin>"), "missing source: {text}");
    assert!(
        text.contains(location),
        "expected location {location} in: {text}"
    );
    assert!(text.contains(reason), "expected reason {reason} in: {text}");
    assert!(!text.contains('\u{1b}'), "diagnostic contains ESC: {text}");
}

fn assert_limit_error(output: &Output) {
    assert_eq!(code(output), 4, "{}", stderr(output));
    let text = stderr(output);
    assert!(text.contains("json-trails"), "missing program name: {text}");
    assert!(text.contains("<stdin>"), "missing source: {text}");
    assert!(
        text.contains("streaming record exceeds maximum size"),
        "missing limit reason: {text}"
    );
    assert!(!text.contains('\u{1b}'), "diagnostic contains ESC: {text}");
}

fn padded_record(length: usize) -> Vec<u8> {
    let leading = (length - 3) / 2;
    let mut record = vec![b' '; leading];
    record.extend_from_slice(b"\"x\"");
    record.resize(length, b' ');
    record
}

#[test]
fn empty_and_empty_array_streams() {
    let output = run(&["-s", "-m"], b"");
    assert_success(&output);
    assert_stdout(&output, b"json = [];\n");

    let output = run(&["-s", "-m"], b"[]\n");
    assert_success(&output);
    assert_stdout(&output, b"json = [];\njson[0] = [];\n");

    let output = run(&["-s", "-m"], b"\n");
    assert_stdout(&output, b"json = [];\n");
    assert_data_error(&output, "<stdin>:1:1", "expected a JSON value");

    let output = run(&["--stream-array", "-m"], b"");
    assert_stdout(&output, b"");
    assert_data_error(
        &output,
        "<stdin>:1:1",
        "expected '[' to start a top-level JSON array",
    );

    let output = run(&["--stream-array", "-m"], b" \r\n\t[ \r\n ] \r\n");
    assert_success(&output);
    assert_stdout(&output, b"json = [];\n");
}

#[test]
fn record_limit_is_inclusive_and_enforced_in_both_modes() {
    let exact = padded_record(RECORD_LIMIT);
    let mut line_input = Vec::with_capacity(RECORD_LIMIT + 1);
    line_input.extend_from_slice(&exact);
    line_input.push(b'\n');
    let line_output = run(&["-s", "-m"], &line_input);
    assert_success(&line_output);
    assert_stdout(&line_output, b"json = [];\njson[0] = \"x\";\n");

    let mut array_input = Vec::with_capacity(RECORD_LIMIT + 2);
    array_input.push(b'[');
    array_input.extend_from_slice(&exact);
    array_input.push(b']');
    let array_output = run(&["--stream-array", "-m"], &array_input);
    assert_success(&array_output);
    assert_stdout(&array_output, b"json = [];\njson[0] = \"x\";\n");

    let over = padded_record(RECORD_LIMIT + 1);
    let mut line_input = Vec::with_capacity(RECORD_LIMIT + 2);
    line_input.extend_from_slice(&over);
    line_input.push(b'\n');
    let line_output = run(&["-s", "-m"], &line_input);
    assert_stdout(&line_output, b"json = [];\n");
    assert_limit_error(&line_output);

    let mut array_input = Vec::with_capacity(RECORD_LIMIT + 3);
    array_input.push(b'[');
    array_input.extend_from_slice(&over);
    array_input.push(b']');
    let array_output = run(&["--stream-array", "-m"], &array_input);
    assert_stdout(&array_output, b"json = [];\n");
    assert_limit_error(&array_output);
}

#[test]
fn string_delimiters_and_buffer_boundaries_are_preserved() {
    let record = br#""a,b];\"x\\y""#;
    let mut line_input = record.to_vec();
    line_input.push(b'\n');
    let line_output = run(&["-s", "-m"], &line_input);
    assert_success(&line_output);
    let mut line_expected = b"json = [];\njson[0] = ".to_vec();
    line_expected.extend_from_slice(record);
    line_expected.extend_from_slice(b";\n");
    assert_stdout(&line_output, &line_expected);

    let mut token = Vec::with_capacity(71_000);
    token.push(b'"');
    token.resize(1 + 65_533, b'a');
    token.extend_from_slice(b"\\\\\\\"[],");
    token.resize(token.len() + 5_000, b'b');
    token.push(b'"');
    let mut array_input = Vec::with_capacity(token.len() + 2);
    array_input.push(b'[');
    array_input.extend_from_slice(&token);
    array_input.push(b']');
    let array_output = run(&["--stream-array", "-m"], &array_input);
    assert_success(&array_output);
    let mut array_expected = b"json = [];\njson[0] = ".to_vec();
    array_expected.extend_from_slice(&token);
    array_expected.extend_from_slice(b";\n");
    assert_stdout(&array_output, &array_expected);
}

#[test]
fn bad_records_keep_only_the_completed_prefix() {
    let line_output = run(&["-s", "-m"], b"1\n?\n3\n");
    assert_stdout(&line_output, b"json = [];\njson[0] = 1;\n");
    assert_data_error(&line_output, "<stdin>:2:1", "expected a JSON value");

    let array_output = run(&["--stream-array", "-m"], b"[1,?,3]");
    assert_stdout(&array_output, b"json = [];\njson[0] = 1;\n");
    assert_data_error(&array_output, "<stdin>:1:4", "expected a JSON value");
}

#[test]
fn array_stream_rejects_trailing_content_after_partial_output() {
    let output = run(&["--stream-array", "-m"], b"[1] x");
    assert_stdout(&output, b"json = [];\njson[0] = 1;\n");
    assert_data_error(
        &output,
        "<stdin>:1:5",
        "trailing content after top-level JSON array",
    );
}

fn assert_first_item_visible(
    flag: &str,
    first: &[u8],
    rest: &[u8],
    first_line: &[u8],
    second_line: &[u8],
) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_json-trails"));
    command.args([flag, "-m"]);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn json-trails");
    let mut stdin = child.stdin.take().expect("stdin pipe");
    let stdout = child.stdout.take().expect("stdout pipe");
    let mut stderr_pipe = child.stderr.take().expect("stderr pipe");

    let (sender, receiver) = mpsc::channel::<Vec<u8>>();
    let reader = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(_) => {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    stdin.write_all(first).expect("write first input");
    stdin.flush().expect("flush first input");
    let start = Instant::now();
    let deadline = start + Duration::from_secs(3);

    let remaining = deadline
        .checked_duration_since(Instant::now())
        .unwrap_or(Duration::ZERO);
    let header = receiver
        .recv_timeout(remaining)
        .unwrap_or_else(|error| panic!("{flag}: header not visible before EOF: {error}"));
    assert_eq!(header.as_slice(), b"json = [];\n");

    let remaining = deadline
        .checked_duration_since(Instant::now())
        .unwrap_or(Duration::ZERO);
    let item = receiver
        .recv_timeout(remaining)
        .unwrap_or_else(|error| panic!("{flag}: first item not visible before EOF: {error}"));
    assert_eq!(item.as_slice(), first_line);
    assert!(
        start.elapsed() <= Duration::from_secs(3),
        "{flag}: first item too late"
    );

    stdin.write_all(rest).expect("write remaining input");
    stdin.flush().expect("flush remaining input");
    drop(stdin);

    let second = receiver
        .recv_timeout(Duration::from_secs(3))
        .unwrap_or_else(|error| panic!("{flag}: missing final item: {error}"));
    assert_eq!(second.as_slice(), second_line);
    let status = child.wait().expect("wait for json-trails");
    reader.join().expect("stdout reader thread");

    let mut error_bytes = Vec::new();
    stderr_pipe
        .read_to_end(&mut error_bytes)
        .expect("read child stderr");
    assert!(
        receiver.try_recv().is_err(),
        "{flag}: unexpected extra stdout line"
    );
    assert!(status.success(), "{flag}: exit status {status}");
    assert!(error_bytes.is_empty(), "{flag}: unexpected stderr");
}

#[test]
fn first_item_is_visible_before_eof_in_both_streaming_modes() {
    assert_first_item_visible("-s", b"1\n", b"2\n", b"json[0] = 1;\n", b"json[1] = 2;\n");
    assert_first_item_visible(
        "--stream-array",
        b"[1,",
        b"2]",
        b"json[0] = 1;\n",
        b"json[1] = 2;\n",
    );
}
