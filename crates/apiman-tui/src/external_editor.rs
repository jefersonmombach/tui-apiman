//! The external text editor (Ctrl+E, R12, FR-016, FR-017, FR-067). The text goes to a file in a new
//! private directory. The editor runs with the terminal in its normal mode, and the file is read
//! back after an exit with code 0. The directory is removed in every case.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::paths::create_private_dir;

/// The largest text that the editor takes and gives back (R12).
pub const LIMIT: usize = 32 * 1024 * 1024;

/// A text that the editor opens: the field path, the text, and the suffix of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalEdit {
    pub path: String,
    pub text: String,
    pub suffix: &'static str,
}

/// Why an edit gave no text back. The old text stays in each case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorError {
    /// Neither `VISUAL` nor `EDITOR` is set.
    NoCommand,
    /// The program does not exist.
    Missing,
    /// The editor ended with a code other than 0.
    Failed(Option<i32>),
    NotUtf8,
    TooLarge,
    /// The private directory or the file could not be used. The text is not in the message.
    Io(String),
}

impl EditorError {
    /// The translation key of the error.
    pub fn key(&self) -> &'static str {
        match self {
            Self::NoCommand => "tui.error.editor_no_command",
            Self::Missing => "tui.error.editor_missing",
            Self::Failed(_) => "tui.error.editor_failed",
            Self::NotUtf8 => "tui.error.editor_not_utf8",
            Self::TooLarge => "tui.error.editor_too_large",
            Self::Io(_) => "tui.error.editor_io",
        }
    }
}

/// The command of the editor. `VISUAL` has priority over `EDITOR`, and an empty value counts as
/// not set.
pub fn command(visual: Option<&str>, editor: Option<&str>) -> Result<Vec<String>, EditorError> {
    let value = [visual, editor]
        .into_iter()
        .flatten()
        .find(|value| !value.trim().is_empty())
        .ok_or(EditorError::NoCommand)?;
    let words = split_command(value);
    if words.is_empty() {
        return Err(EditorError::NoCommand);
    }
    Ok(words)
}

/// Splits a command into its words, without a shell. Single quotes keep their text, double
/// quotes allow a backslash before `"` and `\`, and a backslash outside quotes takes the next
/// character as it is. An unclosed quote ends at the end of the text.
pub fn split_command(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\'' => {
                started = true;
                for inner in characters.by_ref() {
                    if inner == '\'' {
                        break;
                    }
                    word.push(inner);
                }
            }
            '"' => {
                started = true;
                while let Some(inner) = characters.next() {
                    match inner {
                        '"' => break,
                        '\\' if matches!(characters.peek(), Some('"' | '\\')) => {
                            if let Some(escaped) = characters.next() {
                                word.push(escaped);
                            }
                        }
                        other => word.push(other),
                    }
                }
            }
            '\\' => {
                started = true;
                if let Some(escaped) = characters.next() {
                    word.push(escaped);
                }
            }
            whitespace if whitespace.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            other => {
                started = true;
                word.push(other);
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// The suffix of the file, from the editor hint of the field (`content_type`). A hint that is not
/// known gives `txt`, so the editor does not guess a language.
pub fn suffix(content_type: &str) -> &'static str {
    match content_type {
        "json" => "json",
        "yaml" | "yml" => "yml",
        "xml" => "xml",
        "markdown" | "md" => "md",
        _ => "txt",
    }
}

/// Runs the editor on the text, in a new private directory in `tmp`. It returns the text that the
/// file has after an exit with code 0. The directory is removed in every case.
pub fn edit(
    text: &str,
    suffix: &str,
    command: &[String],
    tmp: &Path,
) -> Result<String, EditorError> {
    if text.len() > LIMIT {
        return Err(EditorError::TooLarge);
    }
    let program = command.first().ok_or(EditorError::NoCommand)?;
    create_private_dir(tmp).map_err(|error| EditorError::Io(error.to_string()))?;
    let directory = tempfile::Builder::new()
        .prefix("edit-")
        .tempdir_in(tmp)
        .map_err(|error| EditorError::Io(error.to_string()))?;
    let file = directory.path().join(format!("text.{suffix}"));
    fs::write(&file, text).map_err(|error| EditorError::Io(error.to_string()))?;
    let status = Command::new(program)
        .args(&command[1..])
        .arg(&file)
        .status()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => EditorError::Missing,
            _ => EditorError::Io(error.to_string()),
        })?;
    if !status.success() {
        return Err(EditorError::Failed(status.code()));
    }
    let bytes = fs::read(&file).map_err(|error| EditorError::Io(error.to_string()))?;
    if bytes.len() > LIMIT {
        return Err(EditorError::TooLarge);
    }
    String::from_utf8(bytes).map_err(|_| EditorError::NotUtf8)
    // The directory and its file are removed when `directory` is dropped here.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_has_priority_over_editor_and_an_empty_value_is_not_set() {
        assert_eq!(
            command(Some("code --wait"), Some("vi")).unwrap(),
            vec!["code", "--wait"]
        );
        assert_eq!(command(Some("  "), Some("vi")).unwrap(), vec!["vi"]);
        assert_eq!(command(None, None), Err(EditorError::NoCommand));
        assert_eq!(command(Some(""), Some("   ")), Err(EditorError::NoCommand));
    }

    #[test]
    fn quotes_and_spaces_split_the_words_without_a_shell() {
        assert_eq!(
            split_command(r#"editor "two words" 'single $HOME' a\ b"#),
            vec!["editor", "two words", "single $HOME", "a b"]
        );
        assert_eq!(split_command(r#""say \"hi\"""#), vec![r#"say "hi""#]);
        assert_eq!(split_command("  spaced   out  "), vec!["spaced", "out"]);
        assert_eq!(split_command(""), Vec::<String>::new());
        assert_eq!(split_command("'unclosed words"), vec!["unclosed words"]);
        assert_eq!(split_command("''"), vec![""]);
    }

    #[test]
    fn the_suffix_follows_the_hint_and_defaults_to_txt() {
        assert_eq!(suffix("json"), "json");
        assert_eq!(suffix("yaml"), "yml");
        assert_eq!(suffix("text"), "txt");
        assert_eq!(suffix("unknown"), "txt");
    }

    #[test]
    fn each_error_has_its_key() {
        assert_eq!(EditorError::Missing.key(), "tui.error.editor_missing");
        assert_eq!(
            EditorError::Failed(Some(1)).key(),
            "tui.error.editor_failed"
        );
        assert_eq!(EditorError::TooLarge.key(), "tui.error.editor_too_large");
    }

    #[test]
    fn a_missing_program_gives_missing_and_removes_its_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let command = vec!["/no/such/editor-for-apiman".to_owned()];
        let result = edit("text", "txt", &command, tmp.path());
        assert_eq!(result, Err(EditorError::Missing));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_text_above_the_limit_is_refused_before_the_editor_starts() {
        let tmp = tempfile::tempdir().unwrap();
        let big = "a".repeat(LIMIT + 1);
        let command = vec!["/no/such/editor-for-apiman".to_owned()];
        assert_eq!(
            edit(&big, "txt", &command, tmp.path()),
            Err(EditorError::TooLarge)
        );
    }
}
