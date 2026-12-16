#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BytePosition {
    pub line: u64,
    pub column: u64,
}

impl BytePosition {
    pub const fn start() -> Self {
        Self { line: 1, column: 1 }
    }

    pub fn advance_byte(&mut self, byte: u8) {
        if byte == b'\n' {
            self.line = self.line.saturating_add(1);
            self.column = 1;
        } else {
            self.column = self.column.saturating_add(1);
        }
    }

    pub fn advance(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.advance_byte(byte);
        }
    }

    pub fn after(mut self, bytes: &[u8]) -> Self {
        self.advance(bytes);
        self
    }
    pub fn at_offset(&self, input: &[u8], offset: usize) -> Self {
        let end = offset.min(input.len());
        self.after(&input[..end])
    }
}

impl Default for BytePosition {
    fn default() -> Self {
        Self::start()
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum StringErrorKind {
    ExpectedOpeningQuote,
    UnterminatedString,
    IncompleteEscape,
    InvalidEscape,
    InvalidUnicodeEscape,
    UnpairedHighSurrogate,
    UnpairedLowSurrogate,
    RawControlCharacter,
    InvalidUtf8,
}

impl StringErrorKind {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::ExpectedOpeningQuote => "expected '\"' to start JSON string",
            Self::UnterminatedString => "unterminated JSON string",
            Self::IncompleteEscape => "incomplete escape sequence",
            Self::InvalidEscape => "invalid escape sequence",
            Self::InvalidUnicodeEscape => "invalid Unicode escape",
            Self::UnpairedHighSurrogate => "high surrogate without a low surrogate",
            Self::UnpairedLowSurrogate => "unpaired low surrogate",
            Self::RawControlCharacter => "unescaped control character in JSON string",
            Self::InvalidUtf8 => "invalid UTF-8 sequence",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::ExpectedOpeningQuote => "start the string with a double quote",
            Self::UnterminatedString => "add the closing double quote before end of input",
            Self::IncompleteEscape => "put an escape character after '\\'",
            Self::InvalidEscape => {
                "use \\\" \\\\ \\/ \\b \\f \\n \\r \\t or \\uXXXX"
            }
            Self::InvalidUnicodeEscape => "write \\u followed by four hexadecimal digits",
            Self::UnpairedHighSurrogate => {
                "follow each high surrogate with a \\uDC00-\\uDFFF escape"
            }
            Self::UnpairedLowSurrogate => {
                "remove the low surrogate or precede it with a high surrogate"
            }
            Self::RawControlCharacter => {
                "escape control characters with \\n, \\r, \\t, or \\uXXXX"
            }
            Self::InvalidUtf8 => "save the input as valid UTF-8",
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct StringError {
    pub offset: usize,
    pub kind: StringErrorKind,
}

impl StringError {
    pub const fn new(offset: usize, kind: StringErrorKind) -> Self {
        Self { offset, kind }
    }

    pub const fn reason(&self) -> &'static str {
        self.kind.reason()
    }

    pub const fn hint(&self) -> &'static str {
        self.kind.hint()
    }
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn parse_hex4(input: &[u8], start: usize) -> Result<(u16, usize), StringError> {
    let mut value = 0_u16;
    for offset in 0_usize..4_usize {
        let index = start.saturating_add(offset);
        let Some(&byte) = input.get(index) else {
            return Err(StringError::new(
                input.len(),
                StringErrorKind::InvalidUnicodeEscape,
            ));
        };
        let Some(digit) = hex_nibble(byte) else {
            return Err(StringError::new(
                index,
                StringErrorKind::InvalidUnicodeEscape,
            ));
        };
        value = (value << 4) | u16::from(digit);
    }
    Ok((value, start + 4))
}

pub fn decode_utf8_scalar(
    input: &[u8],
    start: usize,
) -> Result<(char, usize), StringError> {
    let Some(&first) = input.get(start) else {
        return Err(StringError::new(
            input.len(),
            StringErrorKind::InvalidUtf8,
        ));
    };
    if first.is_ascii() {
        return Ok((first as char, 1));
    }

    let (width, second_min, second_max) = match first {
        0xC2..=0xDF => (2, 0x80, 0xBF),
        0xE0 => (3, 0xA0, 0xBF),
        0xE1..=0xEC | 0xEE..=0xEF => (3, 0x80, 0xBF),
        0xED => (3, 0x80, 0x9F),
        0xF0 => (4, 0x90, 0xBF),
        0xF1..=0xF3 => (4, 0x80, 0xBF),
        0xF4 => (4, 0x80, 0x8F),
        _ => {
            return Err(StringError::new(start, StringErrorKind::InvalidUtf8));
        }
    };

    let second_index = start.saturating_add(1);
    let Some(&second) = input.get(second_index) else {
        return Err(StringError::new(
            input.len(),
            StringErrorKind::InvalidUtf8,
        ));
    };
    if !(second_min..=second_max).contains(&second) {
        return Err(StringError::new(
            second_index,
            StringErrorKind::InvalidUtf8,
        ));
    }

    let mask = match width {
        2 => 0x1F,
        3 => 0x0F,
        _ => 0x07,
    };
    let mut scalar = u32::from(first & mask);
    scalar = (scalar << 6) | u32::from(second & 0x3F);

    for offset in 2_usize..width {
        let index = start.saturating_add(offset);
        let Some(&byte) = input.get(index) else {
            return Err(StringError::new(
                input.len(),
                StringErrorKind::InvalidUtf8,
            ));
        };
        if !(0x80..=0xBF).contains(&byte) {
            return Err(StringError::new(index, StringErrorKind::InvalidUtf8));
        }
        scalar = (scalar << 6) | u32::from(byte & 0x3F);
    }

    match char::from_u32(scalar) {
        Some(ch) => Ok((ch, width)),
        None => Err(StringError::new(start, StringErrorKind::InvalidUtf8)),
    }
}

fn scan_json_string(input: &[u8], start: usize) -> Result<usize, StringError> {
    if input.get(start) != Some(&b'"') {
        let offset = start.min(input.len());
        return Err(StringError::new(
            offset,
            StringErrorKind::ExpectedOpeningQuote,
        ));
    }

    let mut index = start + 1;
    loop {
        let Some(&byte) = input.get(index) else {
            return Err(StringError::new(
                input.len(),
                StringErrorKind::UnterminatedString,
            ));
        };

        match byte {
            b'"' => return Ok(index + 1),
            b'\\' => {
                let escape_start = index;
                let escaped_index = index + 1;
                let Some(&escaped) = input.get(escaped_index) else {
                    return Err(StringError::new(
                        input.len(),
                        StringErrorKind::IncompleteEscape,
                    ));
                };

                match escaped {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                        index = escaped_index + 1;
                    }
                    b'u' => {
                        let (unit, after_escape) =
                            parse_hex4(input, escaped_index + 1)?;
                        if (0xD800..=0xDBFF).contains(&unit) {
                            let low_start = after_escape;
                            if input.get(low_start) != Some(&b'\\') {
                                return Err(StringError::new(
                                    low_start,
                                    StringErrorKind::UnpairedHighSurrogate,
                                ));
                            }
                            let u_index = low_start + 1;
                            if input.get(u_index) != Some(&b'u') {
                                return Err(StringError::new(
                                    u_index.min(input.len()),
                                    StringErrorKind::UnpairedHighSurrogate,
                                ));
                            }
                            let (low, pair_end) = parse_hex4(input, u_index + 1)?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err(StringError::new(
                                    low_start,
                                    StringErrorKind::UnpairedHighSurrogate,
                                ));
                            }
                            index = pair_end;
                        } else if (0xDC00..=0xDFFF).contains(&unit) {
                            return Err(StringError::new(
                                escape_start,
                                StringErrorKind::UnpairedLowSurrogate,
                            ));
                        } else {
                            index = after_escape;
                        }
                    }
                    _ => {
                        return Err(StringError::new(
                            escaped_index,
                            StringErrorKind::InvalidEscape,
                        ));
                    }
                }
            }
            0x00..=0x1F => {
                return Err(StringError::new(
                    index,
                    StringErrorKind::RawControlCharacter,
                ));
            }
            _ if byte.is_ascii() => index += 1,
            _ => {
                let (_, width) = decode_utf8_scalar(input, index)?;
                index += width;
            }
        }
    }
}

pub fn decode_json_string(
    input: &[u8],
    start: usize,
) -> Result<(String, usize), StringError> {
    let end = scan_json_string(input, start)?;
    let token = &input[start..end];

    match serde_json::from_slice::<String>(token) {
        Ok(value) => Ok((value, end)),
        Err(error) => {
            let relative = error.column().saturating_sub(1);
            let offset = start.saturating_add(relative).min(end);
            Err(StringError::new(
                offset,
                StringErrorKind::InvalidEscape,
            ))
        }
    }
}

fn push_hex4(out: &mut String, code: u32) {
    out.push_str(&format!("\\u{code:04X}"));
}

fn needs_unicode_escape(ch: char) -> bool {
    let code = ch as u32;
    code <= 0x1F
        || (0x7F..=0x9F).contains(&code)
        || matches!(code, 0x2028 | 0x2029)
}

pub fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ if needs_unicode_escape(ch) => push_hex4(out, ch as u32),
            _ => out.push(ch),
        }
    }
    out.push('"');
}

pub fn encode_json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len().saturating_add(2));
    push_json_string(&mut out, value);
    out
}
