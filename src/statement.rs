use std::io::{self, Write};

use crate::color::{self, Style};
use crate::error::{DataError, Source};
use crate::number::NumberToken;
use crate::path::{self, Path, PathSegment};
use crate::text::{self, StringError};

type Parsed<T> = Result<T, ParseError>;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ParseError {
    pub offset: usize,
    pub reason: &'static str,
    pub hint: &'static str,
}
impl ParseError {
    const fn new(offset: usize, reason: &'static str, hint: &'static str) -> Self {
        Self {
            offset,
            reason,
            hint,
        }
    }

    pub fn into_data_error(self, source: impl Into<Source>, line: u64) -> DataError {
        let column = (self.offset as u64).saturating_add(1);
        DataError::new(source, line, column, self.reason, self.hint)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Rhs {
    String(String),
    Number(NumberToken),
    Bool(bool),
    Null,
    EmptyObject,
    EmptyArray,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Statement {
    pub path: Path,
    pub rhs: Rhs,
    root_offset: usize,
    segment_offsets: Vec<usize>,
}
impl Statement {
    pub fn conflict_offset(&self, depth: usize) -> usize {
        if depth == 0 {
            return self.root_offset;
        }
        self.segment_offsets
            .get(depth - 1)
            .copied()
            .unwrap_or(self.root_offset)
    }
}

const ROOT_R: &str = "expected root 'json'";
const ROOT_H: &str = "start each assignment with lowercase json";
const BARE_R: &str = "expected bare object key after '.'";
const BARE_H: &str = "write an identifier after '.' or use [\"key\"]";
const RES_R: &str = "reserved word cannot be used as a bare key";
const RES_H: &str = "write the key in brackets with double quotes, for example [\"class\"]";
const BRACKET_R: &str = "expected quoted key or array index after '['";
const BRACKET_H: &str = "write [\"key\"] or [0]";
const KEY_CLOSE_R: &str = "expected ']' after quoted object key";
const KEY_CLOSE_H: &str = "close the bracketed key with ']'";
const INDEX_CLOSE_R: &str = "expected ']' after array index";
const INDEX_CLOSE_H: &str = "close the array index with ']'";
const EQ_R: &str = "expected '=' after path";
const EQ_H: &str = "write ' = ' between the path and value";
const VALUE_R: &str = "expected a JSON value";
const VALUE_H: &str = "write a double-quoted string, a number, true, false, null, {}, or []";
const OBJ_R: &str = "expected '}' to close empty object";
const OBJ_H: &str = "only {} is allowed on the right-hand side";
const ARR_R: &str = "expected ']' to close empty array";
const ARR_H: &str = "only [] is allowed on the right-hand side";
const TRUE_R: &str = "expected 'true'";
const TRUE_H: &str = "write true in lowercase without quotes";
const FALSE_R: &str = "expected 'false'";
const FALSE_H: &str = "write false in lowercase without quotes";
const NULL_R: &str = "expected 'null'";
const NULL_H: &str = "write null in lowercase without quotes";
const SEMI_R: &str = "expected ';' after value";
const SEMI_H: &str = "end each assignment with a semicolon";
const AFTER_R: &str = "unexpected content after ';'";
const AFTER_H: &str = "put each assignment on a single line";

fn skip_h(input: &[u8], mut index: usize) -> usize {
    while matches!(input.get(index).copied(), Some(b' ' | b'\t')) {
        index += 1;
    }
    index
}

fn from_string_error(error: StringError) -> ParseError {
    ParseError::new(error.offset, error.reason(), error.hint())
}

fn syntax_error(
    input: &[u8],
    offset: usize,
    reason: &'static str,
    hint: &'static str,
) -> ParseError {
    let offset = offset.min(input.len());
    if matches!(input.get(offset), Some(byte) if *byte >= 0x80)
        && let Err(error) = text::decode_utf8_scalar(input, offset)
    {
        return from_string_error(error);
    }
    ParseError::new(offset, reason, hint)
}

fn fail<T>(input: &[u8], offset: usize, reason: &'static str, hint: &'static str) -> Parsed<T> {
    Err(syntax_error(input, offset, reason, hint))
}

fn expect_ascii(input: &[u8], start: usize, expected: &[u8], error: ParseError) -> Parsed<usize> {
    for (delta, &wanted) in expected.iter().enumerate() {
        let index = start.saturating_add(delta);
        if input.get(index).copied() != Some(wanted) {
            return Err(syntax_error(input, index, error.reason, error.hint));
        }
    }
    Ok(start.saturating_add(expected.len()))
}

fn parse_bare_key(input: &[u8], start: usize) -> Parsed<(String, usize)> {
    if start >= input.len() {
        return Err(ParseError::new(input.len(), BARE_R, BARE_H));
    }
    let (first, width) = text::decode_utf8_scalar(input, start).map_err(from_string_error)?;
    if !path::is_bare_start(first) {
        return fail(input, start, BARE_R, BARE_H);
    }
    let mut word = String::new();
    word.push(first);
    let mut end = start + width;
    while end < input.len() {
        let (ch, step) = text::decode_utf8_scalar(input, end).map_err(from_string_error)?;
        if !path::is_bare_continue(ch) {
            break;
        }
        word.push(ch);
        end += step;
    }
    if path::is_reserved_word(&word) {
        return fail(input, start, RES_R, RES_H);
    }
    Ok((word, end))
}

fn index_error(input: &[u8], base: usize, error: path::IndexError) -> ParseError {
    let offset = base.saturating_add(error.offset);
    syntax_error(input, offset, error.kind.reason(), error.kind.hint())
}

fn parse_bracket_segment(input: &[u8], start: usize) -> Parsed<(PathSegment, usize)> {
    let content = start + 1;
    if content >= input.len() {
        return fail(input, input.len(), BRACKET_R, BRACKET_H);
    }
    if input[content] == b'"' {
        let (key, after) = text::decode_json_string(input, content).map_err(from_string_error)?;
        if input.get(after).copied() == Some(b']') {
            return Ok((PathSegment::Key(key), after + 1));
        }
        return fail(input, after, KEY_CLOSE_R, KEY_CLOSE_H);
    }
    let mut close = content;
    while close < input.len() && input[close] != b']' {
        close += 1;
    }
    let index = match path::parse_array_index(&input[content..close]) {
        Ok(index) => index,
        Err(error) => return Err(index_error(input, content, error)),
    };
    if input.get(close).copied() != Some(b']') {
        return fail(input, close, INDEX_CLOSE_R, INDEX_CLOSE_H);
    }
    Ok((PathSegment::Index(index), close + 1))
}

fn number_rhs(input: &[u8], start: usize) -> Parsed<(NumberToken, usize)> {
    let mut end = start;
    while let Some(&byte) = input.get(end) {
        if matches!(byte, b' ' | b'\t' | b';') {
            break;
        }
        end += 1;
    }
    NumberToken::parse(&input[start..end])
        .map(|number| (number, end))
        .map_err(|error| syntax_error(input, start + error.offset, error.reason(), error.hint()))
}

fn parse_rhs(input: &[u8], start: usize) -> Parsed<(Rhs, usize)> {
    let Some(first) = input.get(start).copied() else {
        return fail(input, input.len(), VALUE_R, VALUE_H);
    };
    match first {
        b'"' => {
            let (value, end) = text::decode_json_string(input, start).map_err(from_string_error)?;
            Ok((Rhs::String(value), end))
        }
        b'{' => {
            let open = start + 1;
            if input.get(open).copied() == Some(b'}') {
                Ok((Rhs::EmptyObject, open + 1))
            } else {
                fail(input, open, OBJ_R, OBJ_H)
            }
        }
        b'[' => {
            let open = start + 1;
            if input.get(open).copied() == Some(b']') {
                Ok((Rhs::EmptyArray, open + 1))
            } else {
                fail(input, open, ARR_R, ARR_H)
            }
        }
        b't' => {
            let end = expect_ascii(input, start, b"true", ParseError::new(0, TRUE_R, TRUE_H))?;
            Ok((Rhs::Bool(true), end))
        }
        b'f' => {
            let end = expect_ascii(input, start, b"false", ParseError::new(0, FALSE_R, FALSE_H))?;
            Ok((Rhs::Bool(false), end))
        }
        b'n' => {
            let end = expect_ascii(input, start, b"null", ParseError::new(0, NULL_R, NULL_H))?;
            Ok((Rhs::Null, end))
        }
        b'+' | b'-' | b'.' | b'0'..=b'9' => {
            let (number, end) = number_rhs(input, start)?;
            Ok((Rhs::Number(number), end))
        }
        _ => fail(input, start, VALUE_R, VALUE_H),
    }
}

pub fn parse_statement(input: &[u8]) -> Parsed<Statement> {
    let mut index = skip_h(input, 0);
    let root_offset = index;
    index = expect_ascii(input, index, b"json", ParseError::new(0, ROOT_R, ROOT_H))?;
    let mut parsed_path = Path::new();
    let mut segment_offsets = Vec::new();
    loop {
        match input.get(index).copied() {
            Some(b'.') => {
                let segment_start = index;
                index += 1;
                let (key, next) = parse_bare_key(input, index)?;
                parsed_path.push(PathSegment::Key(key));
                segment_offsets.push(segment_start);
                index = next;
            }
            Some(b'[') => {
                let segment_start = index;
                let (segment, next) = parse_bracket_segment(input, index)?;
                parsed_path.push(segment);
                segment_offsets.push(segment_start);
                index = next;
            }
            _ => break,
        }
    }
    index = skip_h(input, index);
    if input.get(index).copied() != Some(b'=') {
        return fail(input, index, EQ_R, EQ_H);
    }
    index += 1;
    index = skip_h(input, index);
    let (rhs, next) = parse_rhs(input, index)?;
    index = next;
    index = skip_h(input, index);
    if input.get(index).copied() != Some(b';') {
        return fail(input, index, SEMI_R, SEMI_H);
    }
    index += 1;
    index = skip_h(input, index);
    if index != input.len() {
        return fail(input, index, AFTER_R, AFTER_H);
    }
    Ok(Statement {
        path: parsed_path,
        rhs,
        root_offset,
        segment_offsets,
    })
}

fn write_quoted<W: Write + ?Sized>(out: &mut W, c: bool, value: &str) -> io::Result<()> {
    let encoded = text::encode_json_string(value);
    color::write_token(out, c, Style::Quoted, &encoded)
}

pub fn write_assignment<W: Write + ?Sized>(
    out: &mut W,
    path: &Path,
    rhs: &Rhs,
    c: bool,
) -> io::Result<()> {
    color::write_token(out, c, Style::Key, path::ROOT_NAME)?;
    for segment in path.segments() {
        match segment {
            PathSegment::Key(key) if path::is_bare_key(key) => {
                out.write_all(b".")?;
                color::write_token(out, c, Style::Key, key)?;
            }
            PathSegment::Key(key) => {
                out.write_all(b"[")?;
                write_quoted(out, c, key)?;
                out.write_all(b"]")?;
            }
            PathSegment::Index(index) => {
                out.write_all(b"[")?;
                color::write_token(out, c, Style::Number, &index.to_string())?;
                out.write_all(b"]")?;
            }
        }
    }
    out.write_all(b" = ")?;
    match rhs {
        Rhs::String(value) => write_quoted(out, c, value)?,
        Rhs::Number(number) => color::write_token(out, c, Style::Number, number.as_str())?,
        Rhs::Bool(value) => {
            let word = if *value { "true" } else { "false" };
            color::write_token(out, c, Style::Literal, word)?;
        }
        Rhs::Null => color::write_token(out, c, Style::Literal, "null")?,
        Rhs::EmptyObject => color::write_token(out, c, Style::Empty, "{}")?,
        Rhs::EmptyArray => color::write_token(out, c, Style::Empty, "[]")?,
    }
    out.write_all(b";\n")
}
