//! Secret redaction.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::ops::Range;

use aho_corasick::AhoCorasick;

/// The text that replaces each secret.
pub const REDACTED: &str = "[REDACTED]";

/// The headers that are always sensitive.
const SENSITIVE_HEADERS: [&str; 6] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "api-key",
];

/// The minimum number of characters of a value that has no secret flag.
const MIN_LIMITED_LENGTH: usize = 6;

/// Masks sensitive headers and secret values.
#[derive(Clone)]
pub struct Redactor {
    headers: HashSet<String>,
    /// Each value and its encoded forms.
    patterns: BTreeSet<String>,
    matcher: Option<AhoCorasick>,
    /// The length in bytes of the longest pattern.
    longest: usize,
}

impl Default for Redactor {
    /// Masks the default headers only.
    fn default() -> Self {
        Self::new(
            std::iter::empty::<&str>(),
            std::iter::empty::<&str>(),
            std::iter::empty::<&str>(),
        )
    }
}

impl fmt::Debug for Redactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Redactor")
            .field("headers", &self.headers)
            .finish_non_exhaustive()
    }
}

impl Redactor {
    /// Creates a redactor.
    ///
    /// The redactor masks each non-empty value of `secrets`. It masks a value of
    /// `limited` only if it has 6 or more characters.
    pub fn new(
        custom_headers: impl IntoIterator<Item = impl AsRef<str>>,
        secrets: impl IntoIterator<Item = impl AsRef<str>>,
        limited: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Self {
        let mut redactor = Self {
            headers: SENSITIVE_HEADERS.map(str::to_owned).into(),
            patterns: BTreeSet::new(),
            matcher: None,
            longest: 0,
        };
        redactor.headers.extend(
            custom_headers
                .into_iter()
                .map(|name| name.as_ref().to_lowercase()),
        );
        for value in secrets {
            redactor.insert(value.as_ref());
        }
        for value in limited {
            redactor.insert_limited(value.as_ref());
        }
        redactor.build();
        redactor
    }

    /// Adds the name of a sensitive header.
    pub fn add_header(&mut self, name: &str) {
        self.headers.insert(name.to_lowercase());
    }

    /// Adds a value that a step captured. It masks a value of 6 or more characters.
    pub fn add_captured(&mut self, value: &str) {
        if self.insert_limited(value) {
            self.build();
        }
    }

    /// Adds a value that is always secret, for example a certificate passphrase.
    pub fn add_secret(&mut self, value: &str) {
        if self.insert(value) {
            self.build();
        }
    }

    /// Adds values that are always secret. The matcher is built one time for all of them.
    pub fn add_secrets(&mut self, values: impl IntoIterator<Item = impl AsRef<str>>) {
        let mut changed = false;
        for value in values {
            changed |= self.insert(value.as_ref());
        }
        if changed {
            self.build();
        }
    }

    fn insert_limited(&mut self, value: &str) -> bool {
        value.chars().count() >= MIN_LIMITED_LENGTH && self.insert(value)
    }

    /// Returns true if the patterns changed.
    fn insert(&mut self, value: &str) -> bool {
        if value.is_empty() || !self.patterns.insert(value.to_owned()) {
            return false;
        }
        self.patterns.extend([
            percent_encode(value, false, false),
            percent_encode(value, true, false),
            percent_encode(value, false, true),
            json_escape(value),
        ]);
        true
    }

    fn build(&mut self) {
        self.longest = self.patterns.iter().map(String::len).max().unwrap_or(0);
        if self.patterns.is_empty() {
            return;
        }
        // The build fails only for billions of pattern bytes. In that case, `text`
        // hides each text.
        self.matcher = AhoCorasick::new(&self.patterns).ok();
    }

    /// Masks each secret value in the text.
    ///
    /// Secrets that overlap get one marker, so no part of a secret stays visible.
    pub fn text<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.patterns.is_empty() {
            return Cow::Borrowed(text);
        }
        if self.matcher.is_none() {
            return Cow::Borrowed(REDACTED);
        }
        let mut spans = Vec::new();
        self.spans(text.as_bytes(), &mut spans);
        if spans.is_empty() {
            return Cow::Borrowed(text);
        }
        let mut result = String::with_capacity(text.len());
        let mut covered = 0;
        for span in spans {
            result.push_str(&text[covered..span.start]);
            result.push_str(REDACTED);
            covered = span.end;
        }
        result.push_str(&text[covered..]);
        Cow::Owned(result)
    }

    /// The positions of all secrets in the bytes. The list is sorted, and no two ranges
    /// overlap. Two secrets that touch each other give two ranges. The list is cleared
    /// first. If the matcher cannot be built, the list holds one range for all bytes.
    pub fn spans(&self, bytes: &[u8], spans: &mut Vec<Range<usize>>) {
        spans.clear();
        if self.patterns.is_empty() {
            return;
        }
        let Some(matcher) = &self.matcher else {
            spans.push(0..bytes.len());
            return;
        };
        spans.extend(
            matcher
                .find_overlapping_iter(bytes)
                .map(|found| found.start()..found.end()),
        );
        spans.sort_unstable_by_key(|range| (range.start, range.end));
        // Merge the overlapping ranges in place. `merged` counts the ranges that are kept.
        let mut merged = 0;
        for index in 0..spans.len() {
            let range = spans[index].clone();
            if merged > 0 && range.start < spans[merged - 1].end {
                spans[merged - 1].end = spans[merged - 1].end.max(range.end);
            } else {
                spans[merged] = range;
                merged += 1;
            }
        }
        spans.truncate(merged);
    }

    /// The length in bytes of the longest pattern. A window of this size keeps each secret
    /// whole.
    pub fn longest_pattern(&self) -> usize {
        self.longest
    }

    /// Masks the whole value of a sensitive header, and the secrets of other values.
    pub fn header<'a>(&self, name: &str, value: &'a str) -> Cow<'a, str> {
        if self.is_sensitive_header(name) {
            Cow::Borrowed(REDACTED)
        } else {
            self.text(value)
        }
    }

    /// True for a sensitive header name. The case has no effect.
    pub fn is_sensitive_header(&self, name: &str) -> bool {
        self.headers.contains(&name.to_lowercase())
    }
}

/// The names whose values are credentials in form text, in JSON text, and in an address.
const CREDENTIAL_NAMES: [&str; 8] = [
    "client_secret",
    "client_assertion",
    "password",
    "access_token",
    "refresh_token",
    "id_token",
    "code",
    "code_verifier",
];

/// Masks the values of credential names in form text, JSON text, and addresses.
///
/// This mask finds a credential that the application does not know, for example one in the error
/// text of an identity provider. The case of a name has no effect. `extra_names` has more names.
pub fn credential_values<'a>(text: &'a str, extra_names: &[&str]) -> Cow<'a, str> {
    let bytes = text.as_bytes();
    let names: Vec<&str> = CREDENTIAL_NAMES
        .iter()
        .chain(extra_names)
        .copied()
        .filter(|name| !name.is_empty())
        .collect();
    let mut result = String::new();
    let mut covered = 0;
    let mut index = 0;
    while index < bytes.len() {
        let starts = index == 0 || !is_name_byte(bytes[index - 1]);
        let value = starts
            .then(|| {
                names
                    .iter()
                    .find_map(|name| value_after(bytes, index, name))
            })
            .flatten();
        match value {
            Some(range) => {
                result.push_str(&text[covered..range.start]);
                result.push_str(REDACTED);
                covered = range.end;
                index = range.end;
            }
            None => index += 1,
        }
    }
    if covered == 0 {
        return Cow::Borrowed(text);
    }
    result.push_str(&text[covered..]);
    Cow::Owned(result)
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_-".contains(&byte) || !byte.is_ascii()
}

/// The range of the value of `name`, when the name starts at `index`. An empty value has no range.
fn value_after(bytes: &[u8], index: usize, name: &str) -> Option<Range<usize>> {
    let skip = |mut at: usize, wanted: &[u8]| {
        while bytes.get(at).is_some_and(|byte| wanted.contains(byte)) {
            at += 1;
        }
        at
    };
    let end = index + name.len();
    if !bytes.get(index..end)?.eq_ignore_ascii_case(name.as_bytes()) {
        return None;
    }
    // JSON text inside of a JSON string has `\"` instead of `"`.
    let quoted = skip(end, b"\\\"'");
    let sign = skip(quoted, b" \t\r\n");
    match bytes.get(sign)? {
        b'=' => {}
        // Plain text can contain "code: 5", which is not a credential.
        b':' if quoted > end || name != "code" => {}
        _ => return None,
    }
    let value = skip(sign + 1, b" \t\r\n");
    let start = skip(value, b"\\\"'");
    let length = if start > value {
        // The value ends at the same quote. A quote with more escape signs is part of the value.
        let (escapes, quote) = (start - value - 1, bytes[start - 1]);
        let mut slashes = 0;
        let end = bytes[start..].iter().position(|byte| {
            let ends = *byte == quote && slashes <= escapes;
            if !ends {
                slashes = if *byte == b'\\' { slashes + 1 } else { 0 };
            }
            ends
        });
        end.map(|end| end - slashes)
    } else {
        bytes[start..]
            .iter()
            .position(|byte| byte.is_ascii_whitespace() || b"&#\"',;)}]<>\\".contains(byte))
    };
    let length = length.unwrap_or(bytes.len() - start);
    (length > 0).then(|| start..start + length)
}

/// The percent-encoded form. `form` writes a space as `+`.
fn percent_encode(value: &str, lowercase: bool, form: bool) -> String {
    let mut result = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            result.push(char::from(byte));
        } else if byte == b' ' && form {
            result.push('+');
        } else if lowercase {
            result.push_str(&format!("%{byte:02x}"));
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}

/// The form of the value inside a JSON string.
fn json_escape(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            '\u{8}' => result.push_str("\\b"),
            '\u{c}' => result.push_str("\\f"),
            c if c < ' ' => result.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => result.push(c),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_values_later() {
        let mut redactor = Redactor::default();
        assert!(matches!(redactor.text("captured"), Cow::Borrowed(_)));
        redactor.add_captured("short");
        redactor.add_captured("captured");
        redactor.add_secret("pw");
        assert_eq!(
            redactor.text("short captured pw"),
            "short [REDACTED] [REDACTED]"
        );
        assert!(!format!("{redactor:?}").contains("captured"));
    }

    #[test]
    fn overlapping_secrets_share_one_range() {
        let redactor = Redactor::new(
            std::iter::empty::<&str>(),
            ["abcdef", "defghi"],
            std::iter::empty::<&str>(),
        );
        let mut spans = Vec::new();
        redactor.spans(b"x abcdefghi y", &mut spans);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0], 2..11);
        assert_eq!(redactor.text("x abcdefghi y"), "x [REDACTED] y");
    }

    #[test]
    fn secrets_side_by_side_keep_two_ranges() {
        let redactor = Redactor::new(
            std::iter::empty::<&str>(),
            ["secret-one", "secret-two"],
            std::iter::empty::<&str>(),
        );
        let mut spans = Vec::new();
        redactor.spans(b"secret-onesecret-two", &mut spans);
        assert_eq!(spans, [0..10, 10..20]);
        assert_eq!(
            redactor.text("secret-onesecret-two"),
            "[REDACTED][REDACTED]"
        );
    }

    #[test]
    fn bytes_that_are_not_utf8_are_searched() {
        let redactor = Redactor::new(
            std::iter::empty::<&str>(),
            ["token-42"],
            std::iter::empty::<&str>(),
        );
        let mut spans = Vec::new();
        redactor.spans(b"\xff\xfe token-42 \x80", &mut spans);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0], 3..11);
    }

    #[test]
    fn a_second_call_clears_the_list_and_gives_the_same_result() {
        let redactor = Redactor::new(
            std::iter::empty::<&str>(),
            ["token-42"],
            std::iter::empty::<&str>(),
        );
        let mut spans = vec![100..200, 300..400];
        redactor.spans(b"token-42", &mut spans);
        let first = spans.clone();
        redactor.spans(b"token-42", &mut spans);
        assert_eq!(spans, first);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0], 0..8);
    }

    #[test]
    fn longest_pattern_counts_the_encoded_forms() {
        let redactor = Redactor::new(
            std::iter::empty::<&str>(),
            ["a b\"c"],
            std::iter::empty::<&str>(),
        );
        // The percent-encoded form `a%20b%22c` is the longest one, at 9 bytes.
        assert_eq!(redactor.longest_pattern(), 9);
        assert_eq!(Redactor::default().longest_pattern(), 0);
    }

    #[test]
    fn a_new_header_name_is_sensitive() {
        let mut redactor = Redactor::default();
        redactor.add_header("X-Token");
        assert_eq!(redactor.header("x-token", "value"), REDACTED);
    }

    #[test]
    fn credential_names_hide_their_values() {
        for (text, expected) in [
            (
                "grant_type=x&client_secret=a%20b&scope=s",
                "grant_type=x&client_secret=[REDACTED]&scope=s",
            ),
            (
                r#"{"access_token": "a\"b", "n": 1}"#,
                r#"{"access_token": "[REDACTED]", "n": 1}"#,
            ),
            (
                r#"{"password":42,"x":1}"#,
                r#"{"password":[REDACTED],"x":1}"#,
            ),
            ("http://h/cb?CODE=abc#x", "http://h/cb?CODE=[REDACTED]#x"),
            (
                r#"body: {\"refresh_token\":\"abc\"}"#,
                r#"body: {\"refresh_token\":\"[REDACTED]\"}"#,
            ),
            (
                "Bad code_verifier=1 here",
                "Bad code_verifier=[REDACTED] here",
            ),
            ("http://h/?tok=1&x=2", "http://h/?tok=[REDACTED]&x=2"),
        ] {
            assert_eq!(credential_values(text, &["tok"]), expected, "{text}");
        }
    }

    #[test]
    fn other_text_stays_without_a_copy() {
        for text in [
            "error_code=5",
            "code: 5",
            "the password is wrong",
            "client_secret=",
            "zip-code=5",
            "é",
            "",
        ] {
            assert!(
                matches!(credential_values(text, &[""]), Cow::Borrowed(same) if same == text),
                "{text}"
            );
        }
    }

    #[test]
    fn encodes_values() {
        assert_eq!(percent_encode("a b/é", false, false), "a%20b%2F%C3%A9");
        assert_eq!(percent_encode("a b/", true, true), "a+b%2f");
        assert_eq!(json_escape("a\"\\\n\u{1}"), "a\\\"\\\\\\n\\u0001");
    }
}
