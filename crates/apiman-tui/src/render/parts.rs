//! The parts that several panels share: the window frame, a text field with its cursor, and the
//! colored spans of values, JSON, and diffs.

use std::ops::Range;

use apiman_core::redact::Redactor;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::theme::{Theme, Tone};
use crate::input::text_input::TextInput;
use crate::text;

/// Draws the frame of a panel and returns its inside. The panel with the focus has a double border
/// and a bold title, and its title row is navy (FR-007, FR-112).
pub fn window(frame: &mut Frame, area: Rect, title: &str, focused: bool, theme: &Theme) -> Rect {
    if area.is_empty() {
        return area;
    }
    let border = if focused {
        BorderType::Double
    } else {
        BorderType::Plain
    };
    let title_style = theme.title(focused);
    let block = Block::bordered()
        .border_type(border)
        .style(theme.body())
        .title(Line::styled(format!(" {title} "), title_style));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if theme.color {
        let row = Rect { height: 1, ..area };
        frame.buffer_mut().set_style(row, title_style);
    }
    inner
}

/// Draws a window over the panels, with a shadow, and returns its inside.
pub fn popup(frame: &mut Frame, area: Rect, title: &str, theme: &Theme) -> Rect {
    let shadow = Rect {
        x: area.x.saturating_add(2),
        y: area.y.saturating_add(1),
        ..area
    };
    let shadow = shadow.intersection(frame.area());
    frame.buffer_mut().set_style(shadow, theme.shadow());
    frame.render_widget(Clear, area);
    window(frame, area, title, true, theme)
}

/// The text of a field while the user types, with its cursor. The lines of a multiline text are
/// joined with ` / `. A text that is wider than `room` scrolls, so the cursor is always visible.
pub fn input_line(
    input: &TextInput,
    redactor: &Redactor,
    room: usize,
    theme: &Theme,
) -> Line<'static> {
    const JOIN: &str = " / ";
    let lines = input.display_lines();
    let (line, column) = input.cursor();
    let mut before = lines[..line].join(JOIN);
    if line > 0 {
        before.push_str(JOIN);
    }
    before.extend(lines[line].graphemes(true).take(column));
    cursor_line(&lines.join(JOIN), &before, redactor, room, theme)
}

/// One line with the cursor after the text `before`.
pub fn cursor_line(
    text: &str,
    before: &str,
    redactor: &Redactor,
    room: usize,
    theme: &Theme,
) -> Line<'static> {
    // Masking and escapes can change the width, so the cursor uses the text as it is shown.
    let shown = text::line(redactor, text, usize::MAX);
    let cursor = text::line(redactor, before, usize::MAX).width();
    let first = (cursor + 1).saturating_sub(room);

    let (mut left, mut under, mut right) = (String::new(), String::new(), String::new());
    let mut position = 0;
    for part in shown.graphemes(true) {
        let end = position + part.width();
        if position >= first && end <= first + room {
            if end <= cursor {
                left.push_str(part);
            } else if under.is_empty() {
                under.push_str(part);
            } else {
                right.push_str(part);
            }
        }
        position = end;
    }
    if under.is_empty() {
        under.push(' ');
    }
    Line::from(vec![
        Span::raw(left),
        Span::styled(under, theme.cursor()),
        Span::raw(right),
    ])
}

/// One line of a long text, masked and cut to `width`. Only the visible start of the line and the
/// text around it are masked, so a very long line costs the same as a short one.
pub fn text_row(redactor: &Redactor, text: &str, line: Range<usize>, width: usize) -> String {
    let edge = |mut index: usize| {
        while !text.is_char_boundary(index) {
            index += 1;
        }
        index
    };
    // No grapheme of a normal text needs more bytes for each column.
    let end = edge(line.end.min(line.start + (width + 1) * 16));
    let pattern = redactor.longest_pattern();
    let start = edge(line.start.saturating_sub(pattern));
    let stop = edge((end + pattern).min(text.len()));
    let shown = text::row(
        redactor,
        &text.as_bytes()[start..stop],
        line.start - start..end - start,
    );
    text::fit(&shown, width)
}

/// A value with its `{{variables}}` colored. The text is already safe.
pub fn value_spans(value: &str, theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut rest = value;
    while let Some(start) = rest.find("{{") {
        let Some(length) = rest[start..].find("}}") else {
            break;
        };
        let end = start + length + 2;
        if start > 0 {
            spans.push(Span::raw(rest[..start].to_owned()));
        }
        spans.push(Span::styled(
            rest[start..end].to_owned(),
            theme.tone(Tone::Variable),
        ));
        rest = &rest[end..];
    }
    if !rest.is_empty() {
        spans.push(Span::raw(rest.to_owned()));
    }
    spans
}

/// One row of formatted JSON on the canvas. The formatter puts no line end inside a text, so each
/// row can be read alone.
pub fn json_spans(row: &str, theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut plain = 0;
    let mut position = 0;
    while let Some(first) = row[position..].chars().next() {
        let rest = &row[position..];
        let (length, tone) = if first == '"' {
            let length = quoted_length(rest);
            let is_key = rest[length..].trim_start().starts_with(':');
            let tone = if is_key { Tone::Name } else { Tone::Good };
            (length, Some(tone))
        } else if first.is_ascii_digit() || first == '-' {
            let number = |c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E');
            (
                rest.find(|c| !number(c)).unwrap_or(rest.len()),
                Some(Tone::Warn),
            )
        } else if first.is_ascii_alphabetic() {
            let length = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            let literal = matches!(&rest[..length], "true" | "false" | "null");
            (length, literal.then_some(Tone::Variable))
        } else {
            (first.len_utf8(), None)
        };
        let end = position + length;
        if let Some(tone) = tone {
            if plain < position {
                spans.push(Span::raw(row[plain..position].to_owned()));
            }
            spans.push(Span::styled(
                row[position..end].to_owned(),
                theme.canvas_tone(tone),
            ));
            plain = end;
        }
        position = end;
    }
    if plain < row.len() {
        spans.push(Span::raw(row[plain..].to_owned()));
    }
    spans
}

/// The bytes of a quoted text at the start of `rest`. A cut text ends with the row.
fn quoted_length(rest: &str) -> usize {
    let mut escaped = false;
    for (index, character) in rest.char_indices().skip(1) {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return index + 1,
            _ => {}
        }
    }
    rest.len()
}

/// One row of a diff on the canvas, without the first `left` columns. The sign of a row says what
/// the row is, so it stays in the first column.
pub fn diff_line(row: &str, left: usize, theme: &Theme) -> Line<'static> {
    let header = ["diff ", "index ", "+++", "---", "new file", "deleted file"];
    let style = if header.iter().any(|start| row.starts_with(start)) {
        theme.canvas_dim()
    } else {
        match row.chars().next() {
            Some('+') => theme.canvas_tone(Tone::Good),
            Some('-') => theme.canvas_tone(Tone::Bad),
            Some('@') => theme.canvas_tone(Tone::Info),
            _ => theme.canvas(),
        }
    };
    let sign = usize::from(row.starts_with(['+', '-', ' ']) && style != theme.canvas_dim());
    let (sign, rest) = row.split_at(sign);
    Line::styled(format!("{sign}{}", text::skip(rest, left)), style)
}

/// A number of bytes with its binary unit.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KiB", "MiB", "GiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: Theme = Theme {
        color: true,
        rich: true,
    };

    fn plain() -> Redactor {
        let none = std::iter::empty::<&str>;
        Redactor::new(none(), none(), none())
    }

    fn joined(spans: &[Span]) -> String {
        spans.iter().map(|span| span.content.as_ref()).collect()
    }

    #[test]
    fn the_cursor_stays_visible_in_a_long_text() {
        let mut input = TextInput::with_text("abcdefghij", true, false);
        let line = input_line(&input, &plain(), 5, &THEME);
        assert_eq!(line.to_string(), "ghij ");
        assert_eq!(line.spans[1].content, " ");
        input.home();
        let line = input_line(&input, &plain(), 5, &THEME);
        assert_eq!(line.to_string(), "abcde");
        assert_eq!(line.spans[1].content, "a");
    }

    #[test]
    fn a_masked_text_shows_only_masks_and_the_cursor() {
        let input = TextInput::with_text("key", true, true);
        assert_eq!(input_line(&input, &plain(), 9, &THEME).to_string(), "••• ");
    }

    #[test]
    fn a_row_of_a_long_text_masks_a_secret_that_crosses_its_edge() {
        let none = std::iter::empty::<&str>;
        let redactor = Redactor::new(none(), ["one\ntwo"], none());
        let text = "a one\ntwo b";
        assert_eq!(text_row(&redactor, text, 0..5, 40), "a [REDACTED]");
        assert_eq!(text_row(&redactor, text, 6..11, 40), "[REDACTED] b");
        let long = "x".repeat(1 << 20);
        assert_eq!(text_row(&redactor, &long, 0..long.len(), 4), "xxx…");
    }

    #[test]
    fn a_text_field_without_room_does_not_fail() {
        let input = TextInput::with_text("東京", true, false);
        for room in 0..6 {
            input_line(&input, &plain(), room, &THEME);
        }
    }

    #[test]
    fn a_value_keeps_its_text_and_colors_its_variables() {
        let spans = value_spans("{{host}}/users/{{id}}?q={{", &THEME);
        assert_eq!(joined(&spans), "{{host}}/users/{{id}}?q={{");
        assert_eq!(spans[0].style, THEME.tone(Tone::Variable));
        assert_eq!(spans.len(), 4);
    }

    #[test]
    fn a_json_row_keeps_its_text_and_colors_its_parts() {
        let row = r#"  "a\"b": [1.5e3, "x: y", true, "東"],"#;
        let spans = json_spans(row, &THEME);
        assert_eq!(joined(&spans), row);
        let tone_of = |text: &str| spans.iter().find(|s| s.content == text).map(|s| s.style);
        assert_eq!(tone_of(r#""a\"b""#), Some(THEME.canvas_tone(Tone::Name)));
        assert_eq!(tone_of(r#""x: y""#), Some(THEME.canvas_tone(Tone::Good)));
        assert_eq!(tone_of("1.5e3"), Some(THEME.canvas_tone(Tone::Warn)));
        assert_eq!(tone_of("true"), Some(THEME.canvas_tone(Tone::Variable)));
        // A row that the viewer cut has no closing quote.
        assert_eq!(joined(&json_spans(r#""cut…"#, &THEME)), r#""cut…"#);
    }

    #[test]
    fn a_size_has_its_unit() {
        assert_eq!(size_text(900), "900 B");
        assert_eq!(size_text(1229), "1.2 KiB");
        assert_eq!(size_text(200 * 1024 * 1024), "200.0 MiB");
    }
}
