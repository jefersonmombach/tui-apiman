//! Escaping of control characters.

use std::borrow::Cow;

/// C0, DEL, C1, and the Unicode characters that change the text direction.
fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

fn escape(text: &str, keep: fn(char) -> bool) -> Cow<'_, str> {
    let must_escape = |c: char| is_unsafe(c) && !keep(c);
    if !text.chars().any(must_escape) {
        return Cow::Borrowed(text);
    }
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        if must_escape(c) {
            result.extend(c.escape_unicode());
        } else {
            result.push(c);
        }
    }
    Cow::Owned(result)
}

/// Escapes all control characters, for example as `\u{1b}`.
pub fn sanitize(text: &str) -> Cow<'_, str> {
    escape(text, |_| false)
}

/// Escapes all control characters but newline and tab.
pub fn sanitize_multiline(text: &str) -> Cow<'_, str> {
    escape(text, |c| matches!(c, '\n' | '\t'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_control_characters() {
        assert_eq!(sanitize("\u{1b}[2J\r\n"), "\\u{1b}[2J\\u{d}\\u{a}");
        assert_eq!(
            sanitize("a\u{7f}\u{9b}\u{202e}"),
            "a\\u{7f}\\u{9b}\\u{202e}"
        );
        assert_eq!(sanitize_multiline("a\n\tb\r"), "a\n\tb\\u{d}");
    }

    #[test]
    fn borrows_clean_text() {
        assert!(matches!(sanitize("é 日本"), Cow::Borrowed(_)));
        assert!(matches!(sanitize_multiline("a\nb"), Cow::Borrowed(_)));
    }
}
