use std::collections::HashSet;

use crate::number::NumberToken;
use crate::text::{BytePosition, StringError, decode_json_string, decode_utf8_scalar};
use crate::value::{Object, Value};

pub const MAX_CONTAINER_DEPTH: u32 = 128;
const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

const VAL_R: &str = "expected a JSON value";
const VAL_H: &str = "provide one JSON value: object, array, string, number, true, false, or null";
const TRAIL_R: &str = "trailing content after JSON value";
const TRAIL_H: &str = "remove extra characters so the input contains exactly one JSON value";
const BOM_R: &str = "UTF-8 byte order mark is not allowed";
const BOM_H: &str = "save the input as UTF-8 without a byte order mark";
const KEY_R: &str = "expected a double-quoted object key";
const KEY_H: &str = "start every object key with '\"'";
const DUP_R: &str = "duplicate object key";
const DUP_H: &str = "remove or rename the duplicate key; keys are compared after escape decoding";
const COLON_R: &str = "expected ':' after object key";
const COLON_H: &str = "separate each object key and value with ':'";
const OBJSEP_R: &str = "expected ',' or '}' after object member";
const OBJSEP_H: &str = "separate object members with ',' and close the object with '}'";
const ARRSEP_R: &str = "expected ',' or ']' after array element";
const ARRSEP_H: &str = "separate array elements with ',' and close the array with ']'";
const LIT_R: &str = "invalid JSON literal";
const LIT_H: &str = "write true, false, or null exactly in lowercase";
const LITEOF_R: &str = "incomplete JSON literal";

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct JsonError {
    pub offset: usize,
    pub reason: &'static str,
    pub hint: &'static str,
    pub limit_threshold: Option<u64>,
}
impl JsonError {
    const fn new(offset: usize, reason: &'static str, hint: &'static str) -> Self {
        Self { offset, reason, hint, limit_threshold: None }
    }

    const fn depth(offset: usize) -> Self {
        Self {
            offset,
            reason: "maximum container nesting depth exceeded",
            hint: "reduce nesting so containers are at most 128 levels deep",
            limit_threshold: Some(MAX_CONTAINER_DEPTH as u64),
        }
    }

    pub fn position(&self, input: &[u8]) -> BytePosition {
        BytePosition::start().at_offset(input, self.offset)
    }
}
impl From<StringError> for JsonError {
    fn from(error: StringError) -> Self {
        Self::new(error.offset, error.reason(), error.hint())
    }
}

fn at_error(input: &[u8], offset: usize, reason: &'static str, hint: &'static str) -> JsonError {
    if let Some(&byte) = input.get(offset)
        && !byte.is_ascii()
        && let Err(error) = decode_utf8_scalar(input, offset)
    {
        return error.into();
    }
    JsonError::new(offset, reason, hint)
}

pub fn parse_document(input: &[u8]) -> Result<Value, JsonError> {
    parse_document_with_depth(input, 0)
}

pub fn parse_document_with_depth(
    input: &[u8],
    enclosing_depth: u32,
) -> Result<Value, JsonError> {
    if enclosing_depth > MAX_CONTAINER_DEPTH {
        return Err(JsonError::depth(0));
    }
    let mut parser = Parser::new(input);
    let value = parser.parse_value(enclosing_depth)?;
    parser.skip_whitespace();
    if parser.pos != input.len() {
        return Err(parser.unexpected(parser.pos, TRAIL_R, TRAIL_H));
    }
    Ok(value)
}

struct Parser<'a> {
    input: &'a [u8],
    pos: usize,
}
impl<'a> Parser<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self { input, pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn unexpected(&self, offset: usize, reason: &'static str, hint: &'static str) -> JsonError {
        at_error(self.input, offset, reason, hint)
    }

    fn parse_value(&mut self, enclosing_depth: u32) -> Result<Value, JsonError> {
        self.skip_whitespace();
        if self.input[self.pos..].starts_with(&UTF8_BOM) {
            return Err(JsonError::new(self.pos, BOM_R, BOM_H));
        }
        let Some(byte) = self.peek() else {
            return Err(self.unexpected(self.pos, VAL_R, VAL_H));
        };
        match byte {
            b'{' => self.parse_object(enclosing_depth),
            b'[' => self.parse_array(enclosing_depth),
            b'"' => self.parse_string(),
            b't' => self.parse_literal(b"true", Value::Bool(true)),
            b'f' => self.parse_literal(b"false", Value::Bool(false)),
            b'n' => self.parse_literal(b"null", Value::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(self.unexpected(self.pos, VAL_R, VAL_H)),
        }
    }

    fn parse_object(&mut self, enclosing_depth: u32) -> Result<Value, JsonError> {
        let opening = self.pos;
        if enclosing_depth >= MAX_CONTAINER_DEPTH {
            return Err(JsonError::depth(opening));
        }
        let depth = enclosing_depth + 1;
        self.pos += 1;
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(Object::default()));
        }
        let mut members = Vec::new();
        let mut seen = HashSet::new();
        loop {
            self.skip_whitespace();
            let key_start = self.pos;
            if self.peek() != Some(b'"') {
                return Err(self.unexpected(key_start, KEY_R, KEY_H));
            }
            let (key, next) =
                decode_json_string(self.input, self.pos).map_err(JsonError::from)?;
            self.pos = next;
            if !seen.insert(key.clone()) {
                return Err(JsonError::new(key_start, DUP_R, DUP_H));
            }
            self.skip_whitespace();
            if self.peek() != Some(b':') {
                return Err(self.unexpected(self.pos, COLON_R, COLON_H));
            }
            self.pos += 1;
            let value = self.parse_value(depth)?;
            members.push((key, value));
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.unexpected(self.pos, OBJSEP_R, OBJSEP_H)),
            }
        }
        Ok(Value::Object(Object { members }))
    }

    fn parse_array(&mut self, enclosing_depth: u32) -> Result<Value, JsonError> {
        let opening = self.pos;
        if enclosing_depth >= MAX_CONTAINER_DEPTH {
            return Err(JsonError::depth(opening));
        }
        let depth = enclosing_depth + 1;
        self.pos += 1;
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(Vec::new()));
        }
        let mut items = Vec::new();
        loop {
            let value = self.parse_value(depth)?;
            items.push(value);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.unexpected(self.pos, ARRSEP_R, ARRSEP_H)),
            }
        }
        Ok(Value::Array(items))
    }

    fn parse_string(&mut self) -> Result<Value, JsonError> {
        let (text, end) =
            decode_json_string(self.input, self.pos).map_err(JsonError::from)?;
        self.pos = end;
        Ok(Value::String(text))
    }

    fn parse_literal(&mut self, expected: &[u8], value: Value) -> Result<Value, JsonError> {
        let start = self.pos;
        for (offset, &wanted) in expected.iter().enumerate() {
            let position = start + offset;
            match self.input.get(position).copied() {
                Some(byte) if byte == wanted => {}
                Some(_) => return Err(self.unexpected(position, LIT_R, LIT_H)),
                None => return Err(JsonError::new(position, LITEOF_R, LIT_H)),
            }
        }
        self.pos = start + expected.len();
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<Value, JsonError> {
        let start = self.pos;
        let mut end = start;
        while let Some(&byte) = self.input.get(end) {
            if is_number_boundary(byte) {
                break;
            }
            end += 1;
        }
        let token = &self.input[start..end];
        let number = NumberToken::parse(token)
            .map_err(|error| {
                self.unexpected(start + error.offset, error.reason(), error.hint())
            })?;
        self.pos = end;
        Ok(Value::Number(number))
    }
}

fn is_number_boundary(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t'
            | b'\r'
            | b'\n'
            | b','
            | b']'
            | b'}'
            | b'['
            | b'{'
            | b':'
            | b'"'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scalars_and_exact_numbers() {
        assert_eq!(parse_document(b"null").unwrap(), Value::Null);
        let Value::Number(number) = parse_document(b"1.2300E+02").unwrap() else {
            panic!("expected a number");
        };
        assert_eq!(number.as_str(), "1.2300E+02");
    }

    #[test]
    fn detects_duplicate_keys_and_depth() {
        let input = br#"{"a":1,"\u0061":2}"#;
        let error = parse_document(input).unwrap_err();
        assert_eq!(error.reason, "duplicate object key");
        assert_eq!(error.offset, 7);

        let unicode = r#"{"中":1,"中":2}"#.as_bytes();
        let position = parse_document(unicode).unwrap_err().position(unicode);
        assert_eq!((position.line, position.column), (1, 10));

        let valid = format!("{}0{}", "[".repeat(128), "]".repeat(128));
        assert!(parse_document(valid.as_bytes()).is_ok());
        let too_deep = format!("{}0{}", "[".repeat(129), "]".repeat(129));
        let error = parse_document(too_deep.as_bytes()).unwrap_err();
        assert_eq!(error.offset, 128);
        assert_eq!(error.limit_threshold, Some(128));
        assert!(parse_document_with_depth(b"[]", 128).is_err());
    }

    #[test]
    fn rejects_invalid_documents_at_first_error() {
        let cases: &[(&[u8], usize)] = &[
            (b"", 0),
            (b"\xEF\xBB\xBF{}", 0),
            (b"1 2", 2),
            (b"[1,]", 3),
            (br#"{"a":1,}"#, 7),
            (b"[01]", 2),
            (b"\"\\uD800x\"", 7),
            (b"\"\xFF\"", 1),
            (b"\"\x01\"", 1),
        ];
        for &(input, offset) in cases {
            let error = parse_document(input).unwrap_err();
            assert_eq!(error.offset, offset, "{input:?}");
        }
    }
}
