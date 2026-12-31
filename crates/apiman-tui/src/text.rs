//! Safe text: the only path from untrusted text to a widget (R9, FR-042, FR-044, FR-088).
//!
//! The order matters. Secrets are masked in the raw bytes first. Sanitizing then changes the
//! bytes, so a mask applied later could miss a secret. The cut to the width comes last.

use std::ops::Range;

use apiman_core::redact::{REDACTED, Redactor};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// The marker for one part of a secret in a row.
const TAB_WIDTH: usize = 4;

/// Masks the secrets of one row of a window, and sanitizes the result.
///
/// `window` holds bytes from the middle of a body or a text, and `rows` is the row inside it.
/// The window should contain the longest secret on both sides of the row. A secret that
/// crosses the row edge is masked in this row too.
pub fn row(redactor: &Redactor, window: &[u8], rows: Range<usize>) -> String {
    let mut spans = Vec::new();
    redactor.spans(window, &mut spans);
    let mut bytes = Vec::with_capacity(rows.len());
    let mut position = rows.start;
    for span in &spans {
        if span.end <= rows.start || span.start >= rows.end {
            continue;
        }
        let start = span.start.max(rows.start);
        let end = span.end.min(rows.end);
        bytes.extend_from_slice(&window[position..start]);
        bytes.extend_from_slice(REDACTED.as_bytes());
        position = end;
    }
    bytes.extend_from_slice(&window[position..rows.end]);
    sanitize(&String::from_utf8_lossy(&bytes))
}

/// Masks the secrets of a text, sanitizes it, and cuts it to `width` columns. A cut text ends
/// with `…`. Labels, names, and messages use this function.
pub fn line(redactor: &Redactor, text: &str, width: usize) -> String {
    let masked = row(redactor, text.as_bytes(), 0..text.len());
    fit(&masked, width)
}

/// Replaces each control character with a visible escape, and each tab with spaces. Bidirectional
/// override characters are escaped too, so they cannot change the order of the screen.
pub fn sanitize(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\t' => result.extend(std::iter::repeat_n(' ', TAB_WIDTH)),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            character if character.is_control() || is_bidi_control(character) => {
                result.push_str(&format!("\\u{{{:x}}}", u32::from(character)));
            }
            character => result.push(character),
        }
    }
    result
}

/// The characters that change the direction of the text on the screen.
fn is_bidi_control(character: char) -> bool {
    matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The part of a text after the first `columns` columns. A wide character on the edge is left out.
pub fn skip(text: &str, columns: usize) -> &str {
    let mut used = 0;
    for (position, grapheme) in text.grapheme_indices(true) {
        if used >= columns {
            return &text[position..];
        }
        used += UnicodeWidthStr::width(grapheme);
    }
    ""
}

/// Cuts a text that has no control characters to `width` columns. A wide character counts
/// two columns, and a grapheme cluster is never split. A cut text ends with `…`.
pub fn fit(text: &str, width: usize) -> String {
    if UnicodeWidthStr::width(text) <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let budget = width - 1;
    let mut result = String::new();
    let mut used = 0;
    for grapheme in text.graphemes(true) {
        let columns = UnicodeWidthStr::width(grapheme);
        if used + columns > budget {
            break;
        }
        result.push_str(grapheme);
        used += columns;
    }
    result.push('…');
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redactor() -> Redactor {
        Redactor::new(
            std::iter::empty::<&str>(),
            ["s3cret-value"],
            std::iter::empty::<&str>(),
        )
    }

    #[test]
    fn control_sequences_become_visible_escapes() {
        let text = sanitize("\u{1b}[31mred\u{1b}[0m\u{9b}\u{7}");
        assert_eq!(text, "\\u{1b}[31mred\\u{1b}[0m\\u{9b}\\u{7}");
        assert!(!text.chars().any(char::is_control));
    }

    #[test]
    fn osc_sequences_and_c1_characters_are_escaped() {
        let text = sanitize("\u{1b}]0;title\u{7}\u{90}\u{9c}");
        assert_eq!(text, "\\u{1b}]0;title\\u{7}\\u{90}\\u{9c}");
    }

    #[test]
    fn tabs_become_spaces_and_line_ends_become_text() {
        assert_eq!(sanitize("a\tb\nc\r"), "a    b\\nc\\r");
    }

    #[test]
    fn bidirectional_overrides_are_escaped() {
        assert_eq!(sanitize("a\u{202e}b"), "a\\u{202e}b");
    }

    #[test]
    fn wide_characters_count_two_columns() {
        assert_eq!(fit("漢字漢字", 4), "漢…");
        assert_eq!(fit("漢字", 4), "漢字");
        assert_eq!(fit("漢字", 3), "漢…");
    }

    #[test]
    fn a_grapheme_cluster_is_never_split() {
        // `e` followed by a combining acute accent is one column wide.
        let text = "e\u{301}e\u{301}e\u{301}";
        assert_eq!(fit(text, 3), text);
        assert_eq!(fit(text, 2), "e\u{301}…");
    }

    #[test]
    fn zero_width_gives_an_empty_text() {
        assert_eq!(fit("abc", 0), "");
        assert_eq!(fit("", 0), "");
    }

    #[test]
    fn a_secret_is_masked_before_the_cut_and_the_sanitizing() {
        assert_eq!(
            line(&redactor(), "a\u{1b}s3cret-value", 40),
            "a\\u{1b}[REDACTED]"
        );
        // A cut never shows the beginning of a secret.
        assert_eq!(line(&redactor(), "xs3cret-value", 40), "x[REDACTED]");
        let cut = line(&redactor(), "xs3cret-value", 10);
        assert_eq!(cut, "x[REDACTE…");
        assert!(!cut.contains("s3cret"));
    }

    #[test]
    fn a_secret_that_crosses_the_row_edge_stays_masked() {
        let window = b"..s3cret-value..";
        // The row starts in the middle of the secret, and it ends after the secret.
        assert_eq!(row(&redactor(), window, 4..16), "[REDACTED]..");
        // The row ends in the middle of the secret.
        assert_eq!(row(&redactor(), window, 0..6), "..[REDACTED]");
        assert_eq!(row(&redactor(), window, 0..2), "..");
    }

    #[test]
    fn invalid_utf8_is_replaced_and_secrets_are_still_masked() {
        let window = b"\xff\xfe s3cret-value \x80";
        let text = row(&redactor(), window, 0..window.len());
        // The replacement character is visible text, so it stays as it is.
        assert_eq!(text, "\u{fffd}\u{fffd} [REDACTED] \u{fffd}");
    }

    #[test]
    fn a_repeated_call_with_the_same_list_gives_the_same_text() {
        let redactor = redactor();
        let first = line(&redactor, "s3cret-value and s3cret-value", 80);
        let second = line(&redactor, "s3cret-value and s3cret-value", 80);
        assert_eq!(first, second);
        assert_eq!(first, "[REDACTED] and [REDACTED]");
    }
}
