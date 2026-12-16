mod cli;
mod color;
mod error;
mod forward;
mod io;
mod json;
mod merge;
mod number;
mod path;
mod render;
mod reverse;
mod statement;
mod stream;
mod text;
mod value;

use std::path::PathBuf;

use crate::cli::{Command, Mode, StreamMode};
use crate::error::{DataError, Error, ExitCode, Source};
use crate::forward::ObjectOrder;
use crate::io::{Input, Output, OutputAdapter};
use crate::json::{JsonError, parse_document};

fn main() {
    let code = match run() {
        Ok(()) => ExitCode::Success,
        Err(error) => {
            let code = error.exit_code();
            error.report();
            code
        }
    };
    std::process::exit(code as i32);
}

fn run() -> Result<(), Error> {
    match cli::parse_env()? {
        Command::Help => write_stdout(cli::HELP_TEXT, false),
        Command::Version => write_stdout(cli::VERSION_LINE, true),
        Command::Run(input, mode) => run_config(input, mode),
    }
}

fn write_stdout(text: &str, newline: bool) -> Result<(), Error> {
    let mut output = Output::stdout();
    output.write_str(text)?;
    if newline {
        output.write_str("\n")?;
    }
    output.flush()
}

fn run_config(
    input: Option<PathBuf>,
    mode: Mode,
) -> Result<(), Error> {
    let mut input = match input {
        Some(path) => Input::open_file(path)?,
        None => Input::stdin(),
    };
    let mut output = Output::stdout();
    match mode {
        Mode::Forward(color, sort, stream) => {
            let order = if sort {
                ObjectOrder::Sorted
            } else {
                ObjectOrder::Input
            };
            let colored = color::should_colorize(color);
            match stream {
                StreamMode::Single => {
                    run_whole(&mut input, &mut output, order, colored)
                }
                StreamMode::Lines => stream::run_line_stream(
                    &mut input,
                    &mut output,
                    order,
                    colored,
                ),
                StreamMode::Array => stream::run_array_stream(
                    &mut input,
                    &mut output,
                    order,
                    colored,
                ),
            }
        }
        Mode::Reverse(compact) => {
            reverse::run(&mut input, &mut output, compact)
        }
    }
}

fn run_whole(
    input: &mut Input,
    output: &mut Output,
    order: ObjectOrder,
    colored: bool,
) -> Result<(), Error> {
    let source = input.source().clone();
    let bytes = input.read_all()?;
    let value = parse_document(&bytes)
        .map_err(|error| json_error(&source, &bytes, error))?;
    let mut adapter = OutputAdapter::new(output);
    let result =
        forward::write_document(&mut adapter, &value, order, colored);
    adapter.finish(result)
}

fn json_error(source: &Source, input: &[u8], error: JsonError) -> Error {
    let position = error.position(input);
    let line = position.line;
    let column = position.column;
    let reason = error.reason;
    let hint = error.hint;
    if let Some(threshold) = error.limit_threshold {
        DataError::limit(
            source.clone(),
            line,
            column,
            reason,
            threshold,
            "containers",
            hint,
        )
        .into()
    } else {
        DataError::new(source.clone(), line, column, reason, hint).into()
    }
}
