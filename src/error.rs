use std::fmt;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::PathBuf;

const PROGRAM_NAME: &str = "json-trails";
const HELP_HINT: &str = "run 'json-trails --help' for usage";

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum ExitCode {
    Success = 0,
    Usage = 2,
    Io = 3,
    Data = 4,
}

fn escape_controls(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            '\u{0008}' => escaped.push_str("\\b"),
            '\u{000C}' => escaped.push_str("\\f"),
            ch if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') => {
                let _ = write!(escaped, "\\u{:04X}", ch as u32);
            }
            ch => escaped.push(ch),
        }
    }
    escaped
}

#[derive(Clone, Debug)]
pub enum Source {
    Stdin,
    Stdout,
    File(PathBuf),
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stdin => f.write_str("<stdin>"),
            Self::Stdout => f.write_str("<stdout>"),
            Self::File(path) => {
                f.write_str(&escape_controls(&path.to_string_lossy()))
            }
        }
    }
}

#[derive(Debug)]
pub struct UsageError(pub Vec<String>, pub &'static str);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(PROGRAM_NAME)?;
        f.write_str(": ")?;
        if self.0.is_empty() {
            f.write_str("invalid command line")?;
        } else {
            let label = if self.0.len() == 1 {
                "invalid argument"
            } else {
                "invalid arguments"
            };
            let rendered = self
                .0
                .iter()
                .map(|argument| format!("'{}'", escape_controls(argument)))
                .collect::<Vec<_>>()
                .join(", ");
            write!(f, "{label} {rendered}")?;
        }
        if !self.1.is_empty() {
            write!(f, ": {}", escape_controls(self.1))?;
        }
        write!(f, "\nhint: {HELP_HINT}")
    }
}

#[derive(Debug)]
pub enum IoOperation {
    Open,
    Read,
    Write,
}

#[derive(Debug)]
pub struct DataError(pub Source, pub u64, pub u64, pub String, pub String);

impl DataError {
    pub fn new(
        source: impl Into<Source>,
        line: u64,
        column: u64,
        reason: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self(
            source.into(),
            line,
            column,
            reason.into(),
            hint.into(),
        )
    }

    pub fn conflict(
        source: impl Into<Source>,
        line: u64,
        column: u64,
        path: impl Into<String>,
        old_type: impl Into<String>,
        new_requirement: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        let path = path.into();
        let old_type = old_type.into();
        let new_requirement = new_requirement.into();
        let reason = format!(
            "type conflict at {path}: old type = {old_type}, new requirement = {new_requirement}"
        );
        Self::new(source, line, column, reason, hint)
    }

    pub fn limit(
        source: impl Into<Source>,
        line: u64,
        column: u64,
        reason: impl Into<String>,
        threshold: u64,
        unit: &str,
        hint: impl Into<String>,
    ) -> Self {
        let mut reason = reason.into();
        if !reason.is_empty() {
            reason.push_str("; ");
        }
        let _ = write!(reason, "limit = {threshold}");
        if !unit.is_empty() {
            reason.push(' ');
            reason.push_str(unit);
        }
        Self::new(source, line, column, reason, hint)
    }

    pub fn with_record(mut self, record: u64) -> Self {
        self.3 = format!("record {record}: {}", self.3);
        self
    }
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = escape_controls(&self.3);
        let hint = escape_controls(&self.4);
        write!(
            f,
            "{PROGRAM_NAME}: {}:{}:{}: {reason}\nhint: {hint}",
            self.0, self.1, self.2
        )
    }
}

#[derive(Debug)]
pub enum Error {
    Usage(UsageError),
    Io(Source, IoOperation, io::Error),
    Data(Box<DataError>),
    BrokenPipe,
}

impl Error {
    pub fn from_io(
        source: impl Into<Source>,
        operation: IoOperation,
        cause: io::Error,
    ) -> Self {
        let source = source.into();
        if matches!(&source, Source::Stdout)
            && cause.kind() == io::ErrorKind::BrokenPipe
        {
            Self::BrokenPipe
        } else {
            Self::Io(source, operation, cause)
        }
    }

    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::Usage(_) => ExitCode::Usage,
            Self::Io(..) => ExitCode::Io,
            Self::Data(_) => ExitCode::Data,
            Self::BrokenPipe => ExitCode::Success,
        }
    }
    pub fn report(&self) {
        if matches!(self, Self::BrokenPipe) {
            return;
        }
        let handle = io::stderr();
        let mut stderr = handle.lock();
        let _ = writeln!(stderr, "{self}");
        let _ = stderr.flush();
    }
}

impl From<DataError> for Error {
    fn from(error: DataError) -> Self {
        Self::Data(Box::new(error))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(error) => fmt::Display::fmt(error, f),
            Self::Io(source, operation, cause) => {
                let verb = match operation {
                    IoOperation::Open => "open",
                    IoOperation::Read => "read",
                    IoOperation::Write => "write",
                };
                let cause = escape_controls(&cause.to_string());
                write!(f, "{PROGRAM_NAME}: failed to {verb} {source}: {cause}")
            }
            Self::Data(error) => fmt::Display::fmt(&**error, f),
            Self::BrokenPipe => Ok(()),
        }
    }
}
