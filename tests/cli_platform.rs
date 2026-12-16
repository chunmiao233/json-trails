mod common;

use std::env;
use std::ffi::OsString;
use std::fs;
#[cfg(target_os = "linux")]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Output;
#[cfg(target_os = "linux")]
use std::process::Stdio;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "linux")]
use std::ffi::{c_char, c_void};
#[cfg(target_os = "linux")]
use std::fs::File;
#[cfg(target_os = "linux")]
use std::io::Read;
#[cfg(target_os = "linux")]
use std::os::fd::FromRawFd;
#[cfg(target_os = "linux")]
use std::ptr::{null, null_mut};

#[cfg(target_os = "linux")]
use common::{apply_env, base};
use common::{assert_success, code, run, run_with, stderr};

const SAMPLE: &[u8] = br#"{"z":null,"a":[{"x.y":"A\nB"},[]],"0":false}"#;
const SIMPLE_FORWARD: &str = "json = {};\njson.a = 1;\n";
const SAMPLE_FORWARD: &str = "json = {};\njson.a = [];\njson.a[0] = {};\njson.a[0][\"x.y\"] = \"A\\nB\";\njson.a[1] = [];\njson.z = null;\njson[\"0\"] = false;\n";
const COLOR_INPUT: &[u8] = br#"{"a":[1,true],"z":null,"x.y":"v","o":{},"e":[]}"#;
const COLOR_PLAIN: &str = "json = {};\njson.a = [];\njson.a[0] = 1;\njson.a[1] = true;\njson.e = [];\njson.o = {};\njson.z = null;\njson[\"x.y\"] = \"v\";\n";

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let name = format!("json-trails-{label}-{}-{nanos}", std::process::id());
        let path = env::temp_dir().join(name);
        fs::create_dir(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_env(args: &[&str], input: &[u8], envs: &[(&str, Option<&str>)]) -> Output {
    run_with(args.iter().copied(), input, None, envs)
}

fn assert_usage_error(args: &[&str], needles: &[&str]) {
    let output = run(args, b"");
    let text = stderr(&output);
    assert_eq!(code(&output), 2, "args={args:?}, stderr={text}");
    assert!(output.stdout.is_empty(), "args={args:?}");
    assert!(text.contains("--help"), "args={args:?}, stderr={text}");
    assert!(!output.stderr.contains(&0x1b), "args={args:?}");
    for needle in needles {
        assert!(text.contains(needle), "missing {needle:?} in {text}");
    }
}

fn strip_sgr(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    let mut index = 0;
    while index < input.len() {
        if input[index] == 0x1b {
            index += 2;
            while input[index] != b'm' {
                index += 1;
            }
            index += 1;
        } else {
            output.push(input[index]);
            index += 1;
        }
    }
    output
}

#[test]
fn help_and_version_are_exact_and_uncolored() {
    let short_help = run(&["-h"], b"");
    assert_success(&short_help);
    let long_help = run(&["--help"], b"");
    assert_success(&long_help);
    assert_eq!(short_help.stdout, long_help.stdout);
    assert!(short_help.stdout.ends_with(b"\n"));
    assert!(!short_help.stdout.contains(&b'\r'));
    assert!(!short_help.stdout.contains(&0x1b));

    let help = String::from_utf8(short_help.stdout).expect("help must be UTF-8");
    let needles = "Usage:\njson-trails [-m | -c]\njson-trails -u [-m] [--compact]\nHTTP(S) URLs are rejected\nShort options cannot be combined\nNesting depth is limited to 128\n4294967295\n8,388,608\n1,000,000\nExit status:\n0  success\n2  invalid command-line arguments\n3  file open\n4  invalid data\nForward examples:\njson-trails --stream\njson-trails --stream-array\nFiltered restore example:\njson-trails -u --compact";
    for needle in needles.lines() {
        assert!(help.contains(needle), "help missing {needle:?}");
    }

    let version = run(&["--version"], b"");
    assert_success(&version);
    let version_text = String::from_utf8(version.stdout).expect("version must be UTF-8");
    assert_eq!(version_text, "json-trails 0.1.0\n");
}

#[test]
fn argument_errors_exit_2_with_problem_and_help_hint() {
    let singles = "--bogus --- -x -j -v --json --values -mc -us -sc -m=1 --compact=true --stream=1 --ungron=1 --compact http://example.com/data.json HTTPS://EXAMPLE.COM/data HtTpS://example.com/x";
    for arg in singles.split_whitespace() {
        assert_usage_error(&[arg], &[arg]);
    }

    let all = "-m -c\n-c -m\n-s --stream-array\n-u -c\n-u --no-sort\n-u -s\n-u --stream-array\n-m --monochrome\n-c --colorize\n-s --stream\n-u --ungron\n--no-sort --no-sort\n--stream-array --stream-array\n--compact --compact";
    for line in all.lines() {
        let args: Vec<_> = line.split_whitespace().collect();
        assert_usage_error(&args, &args);
    }

    let specific = "-h --version|-h\n--help -m|--help\n--version x|--version\n-m -h|-h\na b|b\ninput.json -m|-m\n- -|\n-- a b|b\n--output x|--output";
    for line in specific.lines() {
        let (args_part, needles_part) = line.split_once('|').expect("separator");
        let args: Vec<_> = args_part.split_whitespace().collect();
        let needles: Vec<_> = needles_part.split_whitespace().collect();
        assert_usage_error(&args, &needles);
    }
}

#[test]
fn file_stdin_and_dash_are_equivalent() {
    let temp = TempDir::new("io");
    let file = temp.path().join("input sample.json");
    fs::write(&file, SAMPLE).expect("write sample file");

    let from_stdin = run(&["-m"], SAMPLE);
    let from_dash = run(&["-m", "-"], SAMPLE);
    let from_terminator = run(&["-m", "--", "-"], SAMPLE);
    let file_args = vec![OsString::from("-m"), file.into_os_string()];
    let from_file = run_with(file_args, b"", None, &[]);
    for output in [&from_stdin, &from_dash, &from_terminator, &from_file] {
        assert_success(output);
        assert_eq!(output.stdout.as_slice(), SAMPLE_FORWARD.as_bytes());
    }

    let restore_file = temp.path().join("restore assignments.txt");
    let assignments: &[u8] = b"json.a = 1;\n";
    let expected: &[u8] = b"{\"a\":1}\n";
    fs::write(&restore_file, assignments).expect("write reverse sample file");
    let reverse_stdin = run(&["--compact", "-u", "-m"], assignments);
    let restore_args = vec![
        OsString::from("-u"),
        OsString::from("--compact"),
        restore_file.into_os_string(),
    ];
    let reverse_file = run_with(restore_args, b"", None, &[]);
    for output in [&reverse_stdin, &reverse_file] {
        assert_success(output);
        assert_eq!(output.stdout.as_slice(), expected);
    }
}

#[test]
fn leading_dash_file_and_missing_file_errors() {
    let temp = TempDir::new("paths");
    let dash_file = "-input file.json";
    fs::write(temp.path().join(dash_file), br#"{"a":1}"#).expect("write dash file");
    let output = run_with(["-m", "--", dash_file], b"", Some(temp.path()), &[]);
    assert_success(&output);
    assert_eq!(output.stdout.as_slice(), SIMPLE_FORWARD.as_bytes());

    assert_usage_error(&["-m", dash_file], &[dash_file]);

    let missing = "missing file.json";
    let output = run_with(["-m", missing], b"", Some(temp.path()), &[]);
    assert_eq!(code(&output), 3);
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.contains(&0x1b));
    let text = stderr(&output);
    assert!(text.contains(missing), "stderr={text}");
    assert!(text.to_ascii_lowercase().contains("open"), "stderr={text}");
}

#[test]
fn pipe_color_defaults_and_forced_modes() {
    let plain = run(&["-m"], COLOR_INPUT);
    assert_success(&plain);
    assert_eq!(plain.stdout.as_slice(), COLOR_PLAIN.as_bytes());
    assert!(!plain.stdout.contains(&0x1b));

    let allowed = [("TERM", Some("xterm-256color")), ("NO_COLOR", None)];
    let default_pipe = run_env(&[], COLOR_INPUT, &allowed);
    assert_success(&default_pipe);
    assert_eq!(default_pipe.stdout.as_slice(), COLOR_PLAIN.as_bytes());

    let blocked = [("NO_COLOR", Some("1")), ("TERM", Some("dumb"))];
    let forced = run_env(&["-c"], COLOR_INPUT, &blocked);
    assert_success(&forced);
    assert!(forced.stdout.contains(&0x1b));
    assert_eq!(strip_sgr(&forced.stdout).as_slice(), COLOR_PLAIN.as_bytes());

    let fragments = b"\x1b[1;34mjson\x1b[0m|\x1b[1;34ma\x1b[0m|\x1b[31m0\x1b[0m|\x1b[31m1\x1b[0m|\x1b[36mtrue\x1b[0m|\x1b[36mnull\x1b[0m|\x1b[35m{}\x1b[0m|\x1b[35m[]\x1b[0m|\x1b[33m\"x.y\"\x1b[0m|\x1b[33m\"v\"\x1b[0m";
    for fragment in fragments.split(|&byte| byte == b'|') {
        assert!(
            forced
                .stdout
                .windows(fragment.len())
                .any(|window| window == fragment),
            "missing SGR fragment {fragment:?}"
        );
    }
}

#[cfg(target_os = "linux")]
#[link(name = "util")]
unsafe extern "C" {
    fn openpty(
        amaster: *mut i32,
        aslave: *mut i32,
        name: *mut c_char,
        termp: *const c_void,
        winp: *const c_void,
    ) -> i32;
}

#[cfg(target_os = "linux")]
fn run_pty(args: &[&str], input: &[u8], envs: &[(&str, Option<&str>)]) -> Output {
    let mut master_fd = -1;
    let mut slave_fd = -1;
    let result = unsafe { openpty(&mut master_fd, &mut slave_fd, null_mut(), null(), null()) };
    assert_eq!(result, 0, "openpty: {}", std::io::Error::last_os_error());
    let mut master = unsafe { File::from_raw_fd(master_fd) };
    let slave = unsafe { File::from_raw_fd(slave_fd) };

    let mut command = base();
    command.args(args.iter().copied());
    apply_env(&mut command, envs);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::from(slave))
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn pty");
    drop(command);

    let mut stdin = child.stdin.take().expect("stdin");
    stdin.write_all(input).expect("write pty input");
    drop(stdin);
    let mut stdout = Vec::new();
    let _ = master.read_to_end(&mut stdout);
    let mut stderr_bytes = Vec::new();
    child
        .stderr
        .take()
        .expect("stderr")
        .read_to_end(&mut stderr_bytes)
        .expect("read stderr");
    let status = child.wait().expect("wait pty");
    Output {
        status,
        stdout,
        stderr: stderr_bytes,
    }
}

#[cfg(target_os = "linux")]
fn assert_pty(args: &[&str], envs: &[(&str, Option<&str>)], input: &[u8], colored: bool) {
    let output = run_pty(args, input, envs);
    assert_success(&output);
    assert_eq!(output.stdout.contains(&0x1b), colored, "args={args:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn linux_pty_color_policy_and_overrides() {
    let input = br#"{"a":1}"#;
    let xterm = [("TERM", Some("xterm-256color"))];
    let no_color = [("NO_COLOR", Some("1")), ("TERM", Some("xterm-256color"))];
    let empty_no_color = [("NO_COLOR", Some("")), ("TERM", Some("xterm-256color"))];
    let dumb = [("TERM", Some("dumb"))];
    let blocked = [("NO_COLOR", Some("1")), ("TERM", Some("dumb"))];

    assert_pty(&[], &[], input, true);
    assert_pty(&[], &xterm, input, true);
    assert_pty(&[], &no_color, input, false);
    assert_pty(&[], &empty_no_color, input, true);
    assert_pty(&[], &dumb, input, false);
    assert_pty(&["-m"], &xterm, input, false);
    assert_pty(&["-c"], &blocked, input, true);
    assert_pty(&["-u", "--compact"], &xterm, b"json.a = 1;\n", false);
    assert_pty(&["--help"], &xterm, b"", false);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_closed_stdout_pipe_is_silent_success() {
    let mut command = base();
    command.args(["-m"]);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn json-trails");
    drop(child.stdout.take());
    let mut stdin = child.stdin.take().expect("stdin");
    stdin.write_all(SAMPLE).expect("write stdin");
    drop(stdin);
    let output = child.wait_with_output().expect("wait for json-trails");
    assert_success(&output);
    assert!(output.stdout.is_empty());
}
