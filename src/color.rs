use std::env;
use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Style {
    Key,
    Quoted,
    Number,
    Literal,
    Empty,
}

const RESET: &str = "\x1b[0m";

pub fn should_colorize(choice: ColorChoice) -> bool {
    match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => auto_color_enabled(),
    }
}

fn auto_color_enabled() -> bool {
    let no_color = env::var_os("NO_COLOR");
    let term = env::var_os("TERM");
    let blocked = matches!(no_color.as_deref(), Some(value) if !value.is_empty());
    let dumb = term.as_deref() == Some(OsStr::new("dumb"));
    io::stdout().is_terminal() && !blocked && !dumb
}

pub fn write_token<W: Write + ?Sized>(
    out: &mut W,
    colored: bool,
    style: Style,
    token: &str,
) -> io::Result<()> {
    if colored {
        let sgr = match style {
            Style::Key => "\x1b[1;34m",
            Style::Quoted => "\x1b[33m",
            Style::Number => "\x1b[31m",
            Style::Literal => "\x1b[36m",
            Style::Empty => "\x1b[35m",
        };
        write!(out, "{sgr}{token}{RESET}")?;
    } else {
        out.write_all(token.as_bytes())?;
    }
    Ok(())
}
