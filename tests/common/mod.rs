#![allow(dead_code)]

use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

pub fn base() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_json-trails"));
    command.env_remove("NO_COLOR").env_remove("TERM");
    command
}

pub fn apply_env(command: &mut Command, envs: &[(&str, Option<&str>)]) {
    for &(key, value) in envs {
        if let Some(value) = value {
            command.env(key, value);
        } else {
            command.env_remove(key);
        }
    }
}

pub fn run_with<I, S>(
    args: I,
    input: &[u8],
    cwd: Option<&Path>,
    envs: &[(&str, Option<&str>)],
) -> Output
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut command = base();
    command.args(args.into_iter().map(Into::<OsString>::into));
    if let Some(directory) = cwd {
        command.current_dir(directory);
    }
    apply_env(&mut command, envs);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn json-trails");
    let mut stdin = child.stdin.take().expect("child stdin");
    let data = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&data));
    let output = child.wait_with_output().expect("wait for json-trails");
    let result = writer.join().expect("stdin writer");
    if let Err(error) = result {
        assert_eq!(
            error.kind(),
            ErrorKind::BrokenPipe,
            "write child stdin: {error}"
        );
    }
    output
}

pub fn run(args: &[&str], input: &[u8]) -> Output {
    run_with(args.iter().copied(), input, None, &[])
}

pub fn code(output: &Output) -> i32 {
    output.status.code().expect("exit code")
}

pub fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).expect("stderr is UTF-8")
}

pub fn assert_success(output: &Output) {
    let text = stderr(output);
    assert_eq!(code(output), 0, "stderr: {text}");
    assert!(output.stderr.is_empty(), "unexpected stderr: {text}");
}
