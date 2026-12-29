//! Secret redaction.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::fmt;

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
        let Some(matcher) = &self.matcher else {
            return Cow::Borrowed(REDACTED);
        };
        let mut spans: Vec<(usize, usize)> = matcher
            .find_overlapping_iter(text)
            .map(|found| (found.start(), found.end()))
            .collect();
        if spans.is_empty() {
            return Cow::Borrowed(text);
        }
        spans.sort_unstable();
        let mut result = String::new();
        let mut covered = 0;
        for (start, end) in spans {
            if start >= covered {
                result.push_str(&text[covered..start]);
                result.push_str(REDACTED);
            }
            covered = covered.max(end);
        }
        result.push_str(&text[covered..]);
        Cow::Owned(result)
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
    fn encodes_values() {
        assert_eq!(percent_encode("a b/é", false, false), "a%20b%2F%C3%A9");
        assert_eq!(percent_encode("a b/", true, true), "a+b%2f");
        assert_eq!(json_escape("a\"\\\n\u{1}"), "a\\\"\\\\\\n\\u0001");
    }
}
