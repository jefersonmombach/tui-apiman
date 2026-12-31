//! A text field: one line or several, with a cursor by grapheme (data-model.md, FR-012,
//! FR-063, FR-068, FR-078).

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// True for a text that has only variables, such as `{{token}}`. It names a secret, but it is
/// none, so a masked field shows it.
pub fn only_variables(text: &str) -> bool {
    let mut rest = text.trim();
    if rest.is_empty() {
        return false;
    }
    while let Some(inner) = rest.strip_prefix("{{") {
        let Some((name, after)) = inner.split_once("}}") else {
            return false;
        };
        if name.contains(['{', '}']) {
            return false;
        }
        rest = after.trim_start();
    }
    rest.is_empty()
}

/// The character that a masked field shows for each grapheme.
pub const MASK: &str = "•";

/// A text field. The lines are stored as the user wrote them. The screen sanitizes them when it
/// draws them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInput {
    lines: Vec<String>,
    /// The line of the cursor.
    line: usize,
    /// The grapheme index of the cursor inside its line.
    column: usize,
    single_line: bool,
    masked: bool,
}

impl TextInput {
    /// An empty field. A single-line field has one line, and a paste replaces each line end
    /// with a space.
    pub fn new(single_line: bool, masked: bool) -> Self {
        Self {
            lines: vec![String::new()],
            line: 0,
            column: 0,
            single_line,
            masked,
        }
    }

    /// A field that starts with the text. The cursor goes to the end.
    pub fn with_text(text: &str, single_line: bool, masked: bool) -> Self {
        let mut field = Self::new(single_line, masked);
        field.paste(text);
        field
    }

    /// The lines of the field.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// The whole text, with a line end between the lines.
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// The cursor as a line and a grapheme index.
    pub fn cursor(&self) -> (usize, usize) {
        (self.line, self.column)
    }

    /// True for a secret. Its lines show a mask for each grapheme.
    pub fn masked(&self) -> bool {
        self.masked
    }

    /// Moves the cursor by some lines. It stops at the first and the last line.
    pub fn move_lines(&mut self, delta: isize) {
        for _ in 0..delta.unsigned_abs().min(self.lines.len()) {
            if delta < 0 {
                self.up();
            } else {
                self.down();
            }
        }
    }

    /// Shows or masks the text (F7).
    pub fn set_masked(&mut self, masked: bool) {
        self.masked = masked;
    }

    /// True when the field takes one line only.
    pub fn single_line(&self) -> bool {
        self.single_line
    }

    /// Moves the cursor to the start of a line, or of the last line.
    pub fn go_to_line(&mut self, line: usize) {
        self.line = line.min(self.lines.len() - 1);
        self.column = 0;
    }

    /// True when the screen shows masks. A text that has only variables is no secret.
    fn hidden(&self) -> bool {
        self.masked && !(self.lines.len() == 1 && only_variables(&self.lines[0]))
    }

    /// The lines as the screen shows them. A masked field shows one mask per grapheme.
    pub fn display_lines(&self) -> Vec<String> {
        let hidden = self.hidden();
        self.lines
            .iter()
            .map(|line| {
                if hidden {
                    MASK.repeat(line.graphemes(true).count())
                } else {
                    line.clone()
                }
            })
            .collect()
    }

    /// The display column of the cursor inside its line. A wide character counts two.
    pub fn cursor_display_column(&self) -> usize {
        let line = &self.lines[self.line];
        let before: String = line.graphemes(true).take(self.column).collect();
        if self.hidden() {
            self.column
        } else {
            UnicodeWidthStr::width(before.as_str())
        }
    }

    /// Inserts text at the cursor. A paste may hold line ends. A single-line field turns each
    /// line end into a space.
    pub fn paste(&mut self, text: &str) {
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.single_line {
            self.insert_str(&normalized.replace('\n', " "));
            return;
        }
        for (index, piece) in normalized.split('\n').enumerate() {
            if index > 0 {
                self.newline();
            }
            self.insert_str(piece);
        }
    }

    /// Inserts one character at the cursor. A single-line field gets a space for a line end.
    pub fn insert(&mut self, character: char) {
        if character == '\n' {
            if self.single_line {
                self.insert_str(" ");
            } else {
                self.newline();
            }
            return;
        }
        let mut buffer = [0_u8; 4];
        self.insert_str(character.encode_utf8(&mut buffer));
    }

    fn insert_str(&mut self, text: &str) {
        let line = &mut self.lines[self.line];
        let byte = byte_index(line, self.column);
        line.insert_str(byte, text);
        self.column += text.graphemes(true).count();
    }

    fn newline(&mut self) {
        let line = &mut self.lines[self.line];
        let byte = byte_index(line, self.column);
        let rest = line.split_off(byte);
        self.lines.insert(self.line + 1, rest);
        self.line += 1;
        self.column = 0;
    }

    /// Deletes the grapheme before the cursor. At the start of a line, it joins the line with
    /// the one before.
    pub fn backspace(&mut self) {
        if self.column > 0 {
            let line = &mut self.lines[self.line];
            let start = byte_index(line, self.column - 1);
            let end = byte_index(line, self.column);
            line.replace_range(start..end, "");
            self.column -= 1;
        } else if self.line > 0 {
            let current = self.lines.remove(self.line);
            self.line -= 1;
            self.column = self.lines[self.line].graphemes(true).count();
            self.lines[self.line].push_str(&current);
        }
    }

    /// Deletes the grapheme under the cursor. At the end of a line, it joins the next line.
    pub fn delete(&mut self) {
        let length = self.lines[self.line].graphemes(true).count();
        if self.column < length {
            let line = &mut self.lines[self.line];
            let start = byte_index(line, self.column);
            let end = byte_index(line, self.column + 1);
            line.replace_range(start..end, "");
        } else if self.line + 1 < self.lines.len() {
            let next = self.lines.remove(self.line + 1);
            self.lines[self.line].push_str(&next);
        }
    }

    /// Moves the cursor one grapheme to the left. At the start of a line, it goes to the end
    /// of the line before.
    pub fn left(&mut self) {
        if self.column > 0 {
            self.column -= 1;
        } else if self.line > 0 {
            self.line -= 1;
            self.column = self.lines[self.line].graphemes(true).count();
        }
    }

    /// Moves the cursor one grapheme to the right. At the end of a line, it goes to the start
    /// of the next line.
    pub fn right(&mut self) {
        let length = self.lines[self.line].graphemes(true).count();
        if self.column < length {
            self.column += 1;
        } else if self.line + 1 < self.lines.len() {
            self.line += 1;
            self.column = 0;
        }
    }

    /// Moves the cursor up one line, to the grapheme at the same index or the end of the line.
    pub fn up(&mut self) {
        if self.line > 0 {
            self.line -= 1;
            self.column = self
                .column
                .min(self.lines[self.line].graphemes(true).count());
        }
    }

    /// Moves the cursor down one line, to the grapheme at the same index or the end of the line.
    pub fn down(&mut self) {
        if self.line + 1 < self.lines.len() {
            self.line += 1;
            self.column = self
                .column
                .min(self.lines[self.line].graphemes(true).count());
        }
    }

    /// Moves the cursor to the start of its line.
    pub fn home(&mut self) {
        self.column = 0;
    }

    /// Moves the cursor to the end of its line.
    pub fn end(&mut self) {
        self.column = self.lines[self.line].graphemes(true).count();
    }
}

/// The byte index of the grapheme with this index, or the end of the text.
fn byte_index(text: &str, grapheme: usize) -> usize {
    text.grapheme_indices(true)
        .nth(grapheme)
        .map_or(text.len(), |(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_with_only_variables_is_no_secret() {
        assert!(only_variables("{{token}}"));
        assert!(only_variables(" {{user}} {{id}} "));
        for text in ["", "abc", "{{token}}x", "x{{token}}", "{{token", "{{a{{b}}"] {
            assert!(!only_variables(text), "{text}");
        }
        let mut field = TextInput::with_text("{{a}}", true, true);
        assert_eq!(field.display_lines(), ["{{a}}"]);
        field.insert('x');
        assert_eq!(field.display_lines(), ["••••••"]);
    }

    #[test]
    fn typing_inserts_at_the_cursor() {
        let mut field = TextInput::new(true, false);
        for character in "abc".chars() {
            field.insert(character);
        }
        field.left();
        field.insert('X');
        assert_eq!(field.text(), "abXc");
        assert_eq!(field.cursor(), (0, 3));
    }

    #[test]
    fn a_grapheme_cluster_is_one_step() {
        // A letter with a combining accent and a flag are each one grapheme.
        let mut field = TextInput::with_text("e\u{301}🇧🇷x", true, false);
        assert_eq!(field.cursor(), (0, 3));
        field.left();
        assert_eq!(field.cursor(), (0, 2));
        field.backspace();
        assert_eq!(field.text(), "e\u{301}x");
    }

    #[test]
    fn wide_characters_count_two_columns_on_screen() {
        let mut field = TextInput::with_text("東京", true, false);
        assert_eq!(field.cursor_display_column(), 4);
        field.left();
        assert_eq!(field.cursor_display_column(), 2);
        field.home();
        assert_eq!(field.cursor_display_column(), 0);
        field.end();
        assert_eq!(field.cursor_display_column(), 4);
    }

    #[test]
    fn a_single_line_paste_turns_line_ends_into_spaces() {
        let mut field = TextInput::new(true, false);
        field.paste("one\r\ntwo\nthree");
        assert_eq!(field.lines(), ["one two three"]);
        assert_eq!(field.cursor(), (0, 13));
    }

    #[test]
    fn a_multiline_paste_keeps_the_lines() {
        let mut field = TextInput::new(false, false);
        field.paste("a\nb\r\nc");
        assert_eq!(field.lines(), ["a", "b", "c"]);
        assert_eq!(field.cursor(), (2, 1));
    }

    #[test]
    fn enter_splits_a_multiline_field_and_joins_back() {
        let mut field = TextInput::with_text("hello world", false, false);
        field.left();
        field.left();
        field.left();
        field.left();
        field.left();
        field.left();
        field.insert('\n');
        assert_eq!(field.lines(), ["hello", " world"]);
        field.backspace();
        assert_eq!(field.lines(), ["hello world"]);
    }

    #[test]
    fn a_single_line_field_has_one_line_even_for_enter() {
        let mut field = TextInput::new(true, false);
        field.insert('a');
        field.insert('\n');
        field.insert('b');
        assert_eq!(field.lines(), ["a b"]);
    }

    #[test]
    fn movement_crosses_lines_and_keeps_the_column_within_a_line() {
        let mut field = TextInput::with_text("long line\nab", false, false);
        field.up();
        assert_eq!(field.cursor(), (0, 2));
        field.up();
        assert_eq!(field.cursor(), (0, 2));
        field.down();
        assert_eq!(field.cursor(), (1, 2));
        field.right();
        assert_eq!(field.cursor(), (1, 2));
        field.left();
        field.left();
        field.left();
        assert_eq!(field.cursor(), (0, 9));
    }

    #[test]
    fn delete_joins_the_next_line_at_the_end() {
        let mut field = TextInput::with_text("ab\ncd", false, false);
        field.up();
        field.end();
        field.delete();
        assert_eq!(field.lines(), ["abcd"]);
    }

    #[test]
    fn a_masked_field_shows_one_mask_per_grapheme() {
        let field = TextInput::with_text("pa🇧🇷", true, true);
        assert_eq!(field.display_lines(), ["•••"]);
        assert_eq!(field.text(), "pa🇧🇷");
    }

    #[test]
    fn a_masked_cursor_is_at_the_mask_position() {
        let mut field = TextInput::with_text("東京", true, true);
        field.home();
        field.right();
        assert_eq!(field.cursor_display_column(), 1);
    }
}
