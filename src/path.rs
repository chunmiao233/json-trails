use std::fmt;

use unicode_general_category::{GeneralCategory, get_general_category};

use crate::text::push_json_string;

pub const ROOT_NAME: &str = "json";
pub const MAX_ARRAY_INDEX: u32 = u32::MAX;

const RESERVED_WORDS: &str = concat!(
    "break case catch class const continue debugger default delete do ",
    "else export extends false finally for function if import in instanceof new null return ",
    "super switch this throw true try typeof var void while with yield",
);

pub fn is_reserved_word(word: &str) -> bool {
    RESERVED_WORDS
        .split_ascii_whitespace()
        .any(|candidate| candidate == word)
}

pub fn is_bare_start(ch: char) -> bool {
    matches!(ch, '$' | '_')
        || matches!(
            get_general_category(ch),
            GeneralCategory::UppercaseLetter
                | GeneralCategory::LowercaseLetter
                | GeneralCategory::ModifierLetter
                | GeneralCategory::OtherLetter
                | GeneralCategory::LetterNumber
        )
}

pub fn is_bare_continue(ch: char) -> bool {
    is_bare_start(ch)
        || matches!(
            get_general_category(ch),
            GeneralCategory::NonspacingMark
                | GeneralCategory::SpacingMark
                | GeneralCategory::DecimalNumber
                | GeneralCategory::ConnectorPunctuation
        )
}

pub fn is_bare_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    is_bare_start(first) && chars.all(is_bare_continue) && !is_reserved_word(key)
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum IndexErrorKind {
    Empty,
    LeadingZero,
    InvalidDigit,
    OutOfRange,
}

impl IndexErrorKind {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Empty => "expected an array index",
            Self::LeadingZero => "array index has a leading zero",
            Self::InvalidDigit => "invalid character in array index",
            Self::OutOfRange => "array index is out of range",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::Empty => "write an index such as [0]",
            Self::LeadingZero => "write 0 or a number from 1 to 9 followed by digits",
            Self::InvalidDigit => "use only ASCII digits 0-9 with no sign",
            Self::OutOfRange => "use an index between 0 and 4294967295",
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct IndexError {
    pub offset: usize,
    pub kind: IndexErrorKind,
}

impl IndexError {
    const fn new(offset: usize, kind: IndexErrorKind) -> Self {
        Self { offset, kind }
    }
}

pub fn parse_array_index(bytes: &[u8]) -> Result<u32, IndexError> {
    let Some(&first) = bytes.first() else {
        return Err(IndexError::new(0, IndexErrorKind::Empty));
    };
    if first == b'0' {
        if bytes.len() == 1 {
            return Ok(0);
        }
        let kind = if bytes[1].is_ascii_digit() {
            IndexErrorKind::LeadingZero
        } else {
            IndexErrorKind::InvalidDigit
        };
        return Err(IndexError::new(1, kind));
    }
    if !(b'1'..=b'9').contains(&first) {
        return Err(IndexError::new(0, IndexErrorKind::InvalidDigit));
    }

    let limit = u64::from(MAX_ARRAY_INDEX);
    let mut value = 0_u64;
    for (offset, &byte) in bytes.iter().enumerate() {
        if !byte.is_ascii_digit() {
            return Err(IndexError::new(offset, IndexErrorKind::InvalidDigit));
        }
        value = value * 10 + u64::from(byte - b'0');
        if value > limit {
            return Err(IndexError::new(offset, IndexErrorKind::OutOfRange));
        }
    }
    Ok(value as u32)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PathSegment {
    Key(String),
    Index(u32),
}

impl PathSegment {
    fn write_to(&self, out: &mut String) {
        match self {
            Self::Key(key) if is_bare_key(key) => {
                out.push('.');
                out.push_str(key);
            }
            Self::Key(key) => {
                out.push('[');
                push_json_string(out, key);
                out.push(']');
            }
            Self::Index(index) => {
                out.push('[');
                out.push_str(&index.to_string());
                out.push(']');
            }
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Path {
    segments: Vec<PathSegment>,
}

impl Path {
    pub const fn new() -> Self {
        Self {
            segments: Vec::new(),
        }
    }

    pub fn push(&mut self, segment: PathSegment) {
        self.segments.push(segment);
    }

    pub fn push_key(&mut self, key: impl Into<String>) {
        self.push(PathSegment::Key(key.into()));
    }

    pub fn push_index(&mut self, index: u32) {
        self.push(PathSegment::Index(index));
    }

    pub fn pop(&mut self) -> Option<PathSegment> {
        self.segments.pop()
    }

    pub fn segments(&self) -> &[PathSegment] {
        &self.segments
    }

    pub fn write_to(&self, out: &mut String) {
        out.push_str(ROOT_NAME);
        for segment in &self.segments {
            segment.write_to(out);
        }
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rendered = String::new();
        self.write_to(&mut rendered);
        f.write_str(&rendered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_bare_keys_and_indices() {
        assert!(is_bare_key("$x"));
        assert!(is_bare_key("_0"));
        assert!(is_bare_key("中文"));
        assert!(is_bare_key("e\u{0301}"));
        assert!(is_bare_key("Class"));
        assert!(!is_bare_key(""));
        assert!(!is_bare_key("0a"));
        assert!(!is_bare_key("\u{0301}e"));
        assert!(!is_bare_key("class"));
        assert!(!is_bare_key("a-b"));
        assert!(is_reserved_word("yield"));
        assert!(!is_reserved_word("await"));

        assert_eq!(parse_array_index(b"0"), Ok(0));
        assert_eq!(parse_array_index(b"4294967295"), Ok(u32::MAX));
        let overflow = parse_array_index(b"4294967296").unwrap_err();
        assert_eq!(overflow.kind, IndexErrorKind::OutOfRange);
        assert_eq!(overflow.offset, 9);
        let leading = parse_array_index(b"01").unwrap_err();
        assert_eq!(leading.kind, IndexErrorKind::LeadingZero);
        assert_eq!(
            parse_array_index(b"+1").unwrap_err().kind,
            IndexErrorKind::InvalidDigit
        );
        assert_eq!(
            parse_array_index(b"").unwrap_err().kind,
            IndexErrorKind::Empty
        );
        assert_eq!(parse_array_index(b"12x").unwrap_err().offset, 2);
    }

    #[test]
    fn renders_canonical_paths() {
        let mut path = Path::new();
        assert_eq!(path.to_string(), "json");
        path.push_key("a");
        path.push_key("class");
        path.push_key("a.b");
        path.push_key("0");
        path.push_index(2);
        path.push_key("x\ny");
        assert_eq!(
            path.to_string(),
            r#"json.a["class"]["a.b"]["0"][2]["x\ny"]"#
        );
        assert!(matches!(path.pop(), Some(PathSegment::Key(key)) if key == "x\ny"));
    }
}
