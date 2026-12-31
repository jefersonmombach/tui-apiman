//! The formatted view of a JSON body (R8, FR-075).
//!
//! The formatter adds line ends and spaces outside strings. It copies every string and every number
//! as the source text, so the key order and the exact numbers stay. It refuses invalid JSON, nesting
//! too deep, and output above four times the input.

/// The largest output relative to the input.
const MAX_GROWTH: usize = 4;
/// The deepest nesting that is formatted.
const MAX_DEPTH: usize = 128;
const INDENT: &str = "  ";

/// Formats the text, or gives `None` when it is not JSON or the output would be too large.
pub fn format(text: &str) -> Option<String> {
    let mut parser = Parser {
        text,
        bytes: text.as_bytes(),
        position: 0,
        out: String::with_capacity(text.len() * 2),
        limit: text.len().saturating_mul(MAX_GROWTH),
    };
    parser.skip_whitespace();
    parser.value(0)?;
    parser.skip_whitespace();
    (parser.position == parser.bytes.len()).then_some(parser.out)
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    position: usize,
    out: String,
    limit: usize,
}

impl Parser<'_> {
    fn push(&mut self, text: &str) -> Option<()> {
        self.out.push_str(text);
        (self.out.len() <= self.limit).then_some(())
    }

    fn line(&mut self, depth: usize) -> Option<()> {
        self.push("\n")?;
        for _ in 0..depth {
            self.push(INDENT)?;
        }
        Some(())
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.position += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        if self.peek() == Some(byte) {
            self.position += 1;
            Some(())
        } else {
            None
        }
    }

    fn value(&mut self, depth: usize) -> Option<()> {
        match self.peek()? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => self.string(),
            b'-' | b'0'..=b'9' => self.number(),
            b't' => self.literal("true"),
            b'f' => self.literal("false"),
            b'n' => self.literal("null"),
            _ => None,
        }
    }

    fn object(&mut self, depth: usize) -> Option<()> {
        if depth >= MAX_DEPTH {
            return None;
        }
        self.position += 1;
        self.push("{")?;
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.position += 1;
            return self.push("}");
        }
        loop {
            self.line(depth + 1)?;
            self.skip_whitespace();
            self.string()?;
            self.skip_whitespace();
            self.expect(b':')?;
            self.push(": ")?;
            self.skip_whitespace();
            self.value(depth + 1)?;
            self.skip_whitespace();
            match self.peek()? {
                b',' => {
                    self.position += 1;
                    self.push(",")?;
                    self.skip_whitespace();
                }
                b'}' => {
                    self.position += 1;
                    self.line(depth)?;
                    return self.push("}");
                }
                _ => return None,
            }
        }
    }

    fn array(&mut self, depth: usize) -> Option<()> {
        if depth >= MAX_DEPTH {
            return None;
        }
        self.position += 1;
        self.push("[")?;
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.position += 1;
            return self.push("]");
        }
        loop {
            self.line(depth + 1)?;
            self.skip_whitespace();
            self.value(depth + 1)?;
            self.skip_whitespace();
            match self.peek()? {
                b',' => {
                    self.position += 1;
                    self.push(",")?;
                    self.skip_whitespace();
                }
                b']' => {
                    self.position += 1;
                    self.line(depth)?;
                    return self.push("]");
                }
                _ => return None,
            }
        }
    }

    /// Copies a string, after checking its escapes and that it has no control character.
    fn string(&mut self) -> Option<()> {
        let start = self.position;
        self.expect(b'"')?;
        loop {
            match self.peek()? {
                b'"' => {
                    self.position += 1;
                    break;
                }
                b'\\' => {
                    self.position += 1;
                    match self.peek()? {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                            self.position += 1
                        }
                        b'u' => {
                            self.position += 1;
                            for _ in 0..4 {
                                if !self.peek()?.is_ascii_hexdigit() {
                                    return None;
                                }
                                self.position += 1;
                            }
                        }
                        _ => return None,
                    }
                }
                byte if byte < 0x20 => return None,
                _ => self.position += 1,
            }
        }
        // The quotes are ASCII, so the slice starts and ends on character boundaries.
        let text = self.text;
        self.push(&text[start..self.position])
    }

    /// Copies a number after checking the JSON grammar.
    fn number(&mut self) -> Option<()> {
        let start = self.position;
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        match self.peek()? {
            b'0' => self.position += 1,
            b'1'..=b'9' => self.digits(),
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            self.digits_required()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            self.digits_required()?;
        }
        let text = self.text;
        self.push(&text[start..self.position])
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.position += 1;
        }
    }

    fn digits_required(&mut self) -> Option<()> {
        if !matches!(self.peek(), Some(b'0'..=b'9')) {
            return None;
        }
        self.digits();
        Some(())
    }

    fn literal(&mut self, word: &str) -> Option<()> {
        if self.bytes[self.position..].starts_with(word.as_bytes()) {
            self.position += word.len();
            self.push(word)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_is_indented_and_keeps_its_key_order() {
        let input = r#"{"zeta":1,"alpha":[true,null],"mid":{"k":"v"}}"#;
        let expected = "{\n  \"zeta\": 1,\n  \"alpha\": [\n    true,\n    null\n  ],\n  \"mid\": {\n    \"k\": \"v\"\n  }\n}";
        assert_eq!(format(input).unwrap(), expected);
    }

    #[test]
    fn numbers_stay_exactly_as_written() {
        let input = "[12345678901234567890123.5e-3, -0.0, 1E+2]";
        let output = format(input).unwrap();
        assert!(output.contains("12345678901234567890123.5e-3"));
        assert!(output.contains("-0.0"));
        assert!(output.contains("1E+2"));
    }

    #[test]
    fn strings_stay_with_their_escapes() {
        let output = format(r#"{"a":"x\"y\\z\u00e9\n"}"#).unwrap();
        assert!(output.contains(r#""x\"y\\z\u00e9\n""#), "{output}");
    }

    #[test]
    fn empty_containers_stay_on_one_line() {
        assert_eq!(format("{}").unwrap(), "{}");
        assert_eq!(format(" [ ] ").unwrap(), "[]");
    }

    #[test]
    fn invalid_json_is_refused() {
        for input in [
            "{\"a\":1,}",
            "{a:1}",
            "[1,2",
            "01",
            "1.",
            "\"tab\there\"",
            "[1] x",
            "",
            "nul",
            "\"\\x\"",
        ] {
            assert!(format(input).is_none(), "accepted: {input}");
        }
    }

    #[test]
    fn output_above_four_times_the_input_is_refused() {
        let deep = format!("{}1{}", "[".repeat(12), "]".repeat(12));
        assert!(format(&deep).is_none());
        let shallow = "{\"a\":[1]}";
        assert!(format(shallow).is_some());
    }

    #[test]
    fn nesting_beyond_the_limit_is_refused() {
        let deep = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
        assert!(format(&deep).is_none());
    }
}
