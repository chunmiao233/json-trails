#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum NumberErrorKind {
    ExpectedIntegerDigit,
    LeadingZero,
    ExpectedFractionDigit,
    ExpectedExponentDigit,
    TrailingCharacter,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct NumberError {
    kind: NumberErrorKind,
    pub offset: usize,
}

impl NumberError {
    fn new(kind: NumberErrorKind, offset: usize) -> Self {
        Self { kind, offset }
    }

    pub fn reason(&self) -> &'static str {
        self.kind.messages().0
    }

    pub fn hint(&self) -> &'static str {
        self.kind.messages().1
    }
}

impl NumberErrorKind {
    const fn messages(self) -> (&'static str, &'static str) {
        match self {
            Self::ExpectedIntegerDigit => (
                "expected a decimal digit",
                "write a decimal digit, optionally preceded by '-'",
            ),
            Self::LeadingZero => (
                "leading zero in number",
                "remove leading zeros and write zero as 0",
            ),
            Self::ExpectedFractionDigit => (
                "expected digit after decimal point",
                "write at least one digit after '.' or remove the decimal point",
            ),
            Self::ExpectedExponentDigit => (
                "expected digit in exponent",
                "write at least one digit after 'e' or 'E', optionally after a sign",
            ),
            Self::TrailingCharacter => (
                "unexpected trailing character after number",
                "remove extra characters so the entire token is one number",
            ),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NumberToken(Box<str>);

impl NumberToken {
    pub fn parse(token: &[u8]) -> Result<Self, NumberError> {
        validate(token)?;
        let text: String = token
            .iter()
            .map(|&byte| char::from(byte))
            .collect();
        Ok(Self(text.into_boxed_str()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_digit(token: &[u8], index: usize) -> bool {
    token.get(index).is_some_and(u8::is_ascii_digit)
}

fn consume_digits(token: &[u8], mut index: usize) -> usize {
    while is_digit(token, index) {
        index += 1;
    }
    index
}

fn validate(token: &[u8]) -> Result<(), NumberError> {
    let length = token.len();
    let mut index = 0;
    if token.get(index) == Some(&b'-') {
        index += 1;
    }

    match token.get(index) {
        Some(b'0') => {
            index += 1;
            if is_digit(token, index) {
                return Err(NumberError::new(
                    NumberErrorKind::LeadingZero,
                    index,
                ));
            }
        }
        Some(b'1'..=b'9') => {
            index += 1;
            index = consume_digits(token, index);
        }
        _ => {
            return Err(NumberError::new(
                NumberErrorKind::ExpectedIntegerDigit,
                index,
            ));
        }
    }

    if token.get(index) == Some(&b'.') {
        index += 1;
        let digit_start = index;
        index = consume_digits(token, index);
        if index == digit_start {
            return Err(NumberError::new(
                NumberErrorKind::ExpectedFractionDigit,
                index,
            ));
        }
    }

    if matches!(token.get(index).copied(), Some(b'e' | b'E')) {
        index += 1;
        if matches!(token.get(index).copied(), Some(b'+' | b'-')) {
            index += 1;
        }
        let digit_start = index;
        index = consume_digits(token, index);
        if index == digit_start {
            return Err(NumberError::new(
                NumberErrorKind::ExpectedExponentDigit,
                index,
            ));
        }
    }

    if index != length {
        return Err(NumberError::new(
            NumberErrorKind::TrailingCharacter,
            index,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_number_tokens() {
        for token in [
            "0",
            "-0",
            "10",
            "1.2300E+02",
            "1e400",
            "1e-999",
            "9007199254740993",
            "18446744073709551616",
            "-12.3400e+56",
        ] {
            let parsed = NumberToken::parse(token.as_bytes()).unwrap();
            assert_eq!(parsed.as_str(), token);
        }

        let cases: &[(&[u8], NumberErrorKind, usize)] = &[
            (b"", NumberErrorKind::ExpectedIntegerDigit, 0),
            (b"-", NumberErrorKind::ExpectedIntegerDigit, 1),
            (b"+1", NumberErrorKind::ExpectedIntegerDigit, 0),
            (b".1", NumberErrorKind::ExpectedIntegerDigit, 0),
            (b"01", NumberErrorKind::LeadingZero, 1),
            (b"-00", NumberErrorKind::LeadingZero, 2),
            (b"1.", NumberErrorKind::ExpectedFractionDigit, 2),
            (b"1.e2", NumberErrorKind::ExpectedFractionDigit, 2),
            (b"1e", NumberErrorKind::ExpectedExponentDigit, 2),
            (b"1e+", NumberErrorKind::ExpectedExponentDigit, 3),
            (b"1e-x", NumberErrorKind::ExpectedExponentDigit, 3),
            (b"1.2.3", NumberErrorKind::TrailingCharacter, 3),
            (b"1e2x", NumberErrorKind::TrailingCharacter, 3),
            (b"1x", NumberErrorKind::TrailingCharacter, 1),
            (b"1_0", NumberErrorKind::TrailingCharacter, 1),
            (b"\x80", NumberErrorKind::ExpectedIntegerDigit, 0),
            (b"1\xc3\xa9", NumberErrorKind::TrailingCharacter, 1),
        ];
        for &(token, kind, offset) in cases {
            let error = NumberToken::parse(token).unwrap_err();
            assert_eq!(error.kind, kind, "token {token:?}");
            assert_eq!(error.offset, offset, "token {token:?}");
            assert!(!error.reason().is_empty());
            assert!(!error.hint().is_empty());
        }
    }
}
