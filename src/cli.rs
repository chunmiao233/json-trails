use std::env;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use crate::color::ColorChoice;
use crate::error::{Error, UsageError};

pub const VERSION_LINE: &str = "json-trails 0.1.0";
pub const URL_REASON: &str =
    "HTTP(S) URL inputs are not supported; use stdin or a local file";
pub const REVERSE_REASON: &str =
    "reverse mode only accepts -m/--monochrome and --compact";
pub const COLOR_REASON: &str =
    "-m/--monochrome and -c/--colorize are mutually exclusive";
pub const STREAM_REASON: &str =
    "-s/--stream and --stream-array are mutually exclusive";

pub const HELP_TEXT: &str = r#"Usage:
  json-trails [-m | -c] [--no-sort] [-s | --stream-array] [--] [FILE|-]
  json-trails -u [-m] [--compact] [--] [FILE|-]
  json-trails -h | --help | --version

Options:
  -m, --monochrome      Force monochrome output; allowed in both directions.
  -c, --colorize        Force ANSI color for forward output; conflicts with -m.
      --no-sort         Keep input object order instead of sorting keys (forward).
  -s, --stream          Forward mode: one complete JSON value per physical line.
      --stream-array    Forward mode: consume a top-level JSON array element by element.
  -u, --ungron          Reverse mode: combine assignment lines into one JSON value.
      --compact         Reverse mode: emit compact JSON instead of two-space indentation.
  -h, --help            Show this help and exit.
      --version         Show the version and exit.

Input and limits:
  With no FILE, or with -, read standard input. One local FILE is accepted;
  HTTP(S) URLs are rejected. Options must precede FILE, and -- ends option parsing
  (use it before a file name beginning with -). Short options cannot be combined,
  switches cannot be repeated, and switches take no values.

  Input and output are UTF-8 without a BOM and use LF endings. Strict JSON is
  required: no comments, trailing commas, non-finite numbers, or duplicate keys.
  Nesting depth is limited to 128, and array indices range from 0 to 4294967295.
  Each streaming record is limited to 8,388,608 bytes (8 MiB), including its
  surrounding whitespace. Reverse sparse fill is limited to 1,000,000 positions.

Memory and failure behavior:
  Default forward mode reads and validates the whole document before writing.
  Reverse mode builds the complete result tree before writing. Both may use memory
  proportional to that tree. Streaming modes retain only the current record,
  flush each completed item, and can leave a valid prefix written after an error.

Color:
  Forward output is colored automatically only when stdout is a terminal, NO_COLOR
  is unset or empty, and TERM is not dumb. Pipes are uncolored unless -c is given.
  Reverse output, help, diagnostics, and errors are never colored.

Exit status:
  0  success; a closed stdout pipe exits silently with status 0
  2  invalid command-line arguments
  3  file open, read, write, or flush failure
  4  invalid data, depth or resource limit, or merge conflict

Forward examples:
  printf '%s\n' '{"user":{"name":"Ada","id":7}}' | json-trails
  printf '%s\n' '{"a":1}' '{"b":2}' | json-trails --stream
  printf '%s' '[1,{"b":2}]' | json-trails --stream-array

Filtered restore example:
  printf '%s\n' '{"user":{"name":"Ada","id":7}}' | json-trails | grep -F '.name =' | json-trails -u --compact
  # {"user":{"name":"Ada"}}
"#;

pub enum StreamMode {
    Single,
    Lines,
    Array,
}

pub enum Mode {
    Forward(ColorChoice, bool, StreamMode),
    Reverse(bool),
}

pub enum Command {
    Help,
    Version,
    Run(Option<PathBuf>, Mode),
}

enum Opt {
    Mono,
    Color,
    NoSort,
    Stream,
    StreamArray,
    Reverse,
    Compact,
}

#[derive(Default)]
struct Seen([Option<String>; 7]);

impl Seen {
    fn record(&mut self, opt: Opt, token: &str) -> Result<(), UsageError> {
        let slot = &mut self.0[opt as usize];
        if let Some(previous) = slot.as_ref() {
            let arguments = vec![previous.clone(), token.to_owned()];
            return Err(UsageError(arguments, "duplicate option"));
        }
        *slot = Some(token.to_owned());
        Ok(())
    }

    fn get(&self, opt: Opt) -> Option<&str> {
        self.0[opt as usize].as_deref()
    }
}

fn usage(argument: impl Into<String>, reason: &'static str) -> UsageError {
    UsageError(vec![argument.into()], reason)
}

fn looks_like_option(arg: &OsStr) -> bool {
    arg != OsStr::new("-") && arg.to_string_lossy().starts_with('-')
}

fn is_http_url(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"http://"))
        || bytes
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"https://"))
}

fn parse_input(arg: &OsStr) -> Result<Option<PathBuf>, UsageError> {
    if arg == OsStr::new("-") {
        return Ok(None);
    }
    if arg.to_str().is_some_and(is_http_url) {
        return Err(usage(arg.to_string_lossy(), URL_REASON));
    }
    Ok(Some(PathBuf::from(arg.to_os_string())))
}

pub fn parse_env() -> Result<Command, Error> {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    parse_collected(&args).map_err(Error::Usage)
}

fn parse_collected(args: &[OsString]) -> Result<Command, UsageError> {
    if args.len() == 1 {
        let only = &args[0];
        match only.as_os_str().to_str() {
            Some("-h" | "--help") => return Ok(Command::Help),
            Some("--version") => return Ok(Command::Version),
            _ => {}
        }
    }

    let mut end_options = false;
    let mut has_input = false;
    let mut input = None;
    let mut seen = Seen::default();

    for raw in args {
        let arg = raw.as_os_str();
        if has_input {
            let reason = if !end_options && looks_like_option(arg) {
                "options must precede the input file"
            } else {
                "only one input file may be given"
            };
            return Err(usage(arg.to_string_lossy(), reason));
        }

        if !end_options {
            if arg == OsStr::new("--") {
                end_options = true;
                continue;
            }
            if looks_like_option(arg) {
                let Some(token) = arg.to_str() else {
                    return Err(usage(
                        arg.to_string_lossy(),
                        "unknown option",
                    ));
                };
                let opt = match token {
                    "-m" | "--monochrome" => Opt::Mono,
                    "-c" | "--colorize" => Opt::Color,
                    "--no-sort" => Opt::NoSort,
                    "-s" | "--stream" => Opt::Stream,
                    "--stream-array" => Opt::StreamArray,
                    "-u" | "--ungron" => Opt::Reverse,
                    "--compact" => Opt::Compact,
                    "-h" | "--help" | "--version" => {
                        return Err(usage(token, "must be used alone"));
                    }
                    _ => return Err(usage(token, "unknown option")),
                };
                seen.record(opt, token)?;
                continue;
            }
        }

        input = parse_input(arg)?;
        has_input = true;
    }

    build_command(seen, input)
}

fn build_command(
    seen: Seen,
    input: Option<PathBuf>,
) -> Result<Command, UsageError> {
    if let Some(ungron) = seen.get(Opt::Reverse) {
        let arguments: Vec<String> =
            [Opt::Color, Opt::NoSort, Opt::Stream, Opt::StreamArray]
                .into_iter()
                .filter_map(|opt| seen.get(opt).map(str::to_owned))
                .collect();
        if !arguments.is_empty() {
            let mut arguments = arguments;
            arguments.insert(0, ungron.to_owned());
            return Err(UsageError(arguments, REVERSE_REASON));
        }
        return Ok(Command::Run(
            input,
            Mode::Reverse(seen.get(Opt::Compact).is_some()),
        ));
    }

    if let Some(compact) = seen.get(Opt::Compact) {
        return Err(usage(compact, "--compact is only valid with --ungron"));
    }
    if let (Some(m), Some(c)) = (seen.get(Opt::Mono), seen.get(Opt::Color)) {
        let arguments = vec![m.to_owned(), c.to_owned()];
        return Err(UsageError(arguments, COLOR_REASON));
    }
    if let (Some(lines), Some(array)) = (
        seen.get(Opt::Stream),
        seen.get(Opt::StreamArray),
    ) {
        let arguments = vec![lines.to_owned(), array.to_owned()];
        return Err(UsageError(arguments, STREAM_REASON));
    }

    let color = match (seen.get(Opt::Color), seen.get(Opt::Mono)) {
        (Some(_), _) => ColorChoice::Always,
        (_, Some(_)) => ColorChoice::Never,
        _ => ColorChoice::Auto,
    };
    let stream = match (seen.get(Opt::StreamArray), seen.get(Opt::Stream)) {
        (Some(_), _) => StreamMode::Array,
        (_, Some(_)) => StreamMode::Lines,
        _ => StreamMode::Single,
    };
    let sort = seen.get(Opt::NoSort).is_none();
    Ok(Command::Run(
        input,
        Mode::Forward(color, sort, stream),
    ))
}
