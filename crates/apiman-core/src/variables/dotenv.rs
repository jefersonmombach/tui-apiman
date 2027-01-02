//! `.env` files. The parser does not expand variables.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::ops::Range;
use std::path::Path;

use super::environment::Environment;
use crate::collection::PathAccess;
use crate::collection::write::Fingerprint;
use crate::error::{CoreError, Limit};
use crate::limits::MAX_DOTENV_FILE_BYTES;

/// The secret file of an environment without a `dotEnvFilePath`.
pub(crate) const DEFAULT_FILE: &str = ".env";

/// The names and values of one `.env` file.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct DotenvValues(BTreeMap<String, String>);

impl fmt::Debug for DotenvValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map()
            .entries(self.0.keys().map(|name| (name, "[REDACTED]")))
            .finish()
    }
}

impl DotenvValues {
    /// Parses the text of a `.env` file. `path` identifies the source in errors.
    ///
    /// The last value of a repeated name applies.
    pub fn parse(text: &str, path: &Path) -> Result<Self, CoreError> {
        let mut values = BTreeMap::new();
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, value) = parse_line(line).ok_or_else(|| CoreError::DotenvSyntax {
                path: path.to_path_buf(),
                line: index + 1,
            })?;
            values.insert(name.to_owned(), value);
        }
        Ok(Self(values))
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// Adds the values of `other`. The values of `other` replace equal names.
    pub fn merge(&mut self, other: DotenvValues) {
        self.0.extend(other.0);
    }

    /// All values.
    pub fn values(&self) -> impl Iterator<Item = &str> {
        self.0.values().map(String::as_str)
    }
}

/// A `.env` file that a user can edit. A change keeps all other lines, comments, and line ends.
#[derive(Clone)]
pub struct DotenvDocument {
    text: String,
    values: DotenvValues,
    fingerprint: Fingerprint,
}

impl fmt::Debug for DotenvDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DotenvDocument")
            .field("values", &self.values)
            .finish_non_exhaustive()
    }
}

impl DotenvDocument {
    /// Parses the text of an existing file. `path` identifies the source in errors.
    pub fn parse(text: String, path: &Path) -> Result<Self, CoreError> {
        Ok(Self {
            values: DotenvValues::parse(&text, path)?,
            fingerprint: Fingerprint::of(text.as_bytes()),
            text,
        })
    }

    /// Reads a file. A file that does not exist gives an empty document.
    pub(crate) fn load(path: &Path) -> Result<Self, CoreError> {
        match read_text(path) {
            Ok(text) => Self::parse(text, path),
            Err(CoreError::NotFound { .. }) => Ok(Self {
                text: String::new(),
                values: DotenvValues::default(),
                fingerprint: Fingerprint::Absent,
            }),
            Err(error) => Err(error),
        }
    }

    /// The value that the parser gives for a name.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name)
    }

    /// True if at least one entry has a value that is not empty.
    pub(crate) fn has_value(&self) -> bool {
        self.values.values().any(|value| !value.is_empty())
    }

    /// The content of the file before the changes.
    pub(crate) fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Changes the last entry with this name, or adds a new one at the end.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), CoreError> {
        if !is_name(name) {
            return Err(CoreError::SecretNameNotSupported {
                name: name.to_owned(),
            });
        }
        let mut new = encode(value);
        match value_range(&self.text, name) {
            Some(range) => {
                // A comment needs a space before it.
                if self.text[range.end..].starts_with('#') {
                    new.push(' ');
                }
                self.text.replace_range(range, &new);
            }
            None => {
                let end = if self.text.contains("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                let text = self.text.strip_prefix('\u{feff}').unwrap_or(&self.text);
                if !text.is_empty() && !text.ends_with('\n') {
                    self.text.push_str(end);
                }
                self.text.extend([name, "=", &new, end]);
            }
        }
        self.values.0.insert(name.to_owned(), value.to_owned());
        Ok(())
    }
}

/// True for a name that a `.env` file can contain.
pub(crate) fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}

/// The bytes of the value in the last line with this name. The quotes belong to the value.
fn value_range(text: &str, name: &str) -> Option<Range<usize>> {
    let mut start = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut found = None;
    for line in text[start..].split_inclusive('\n') {
        let content = line.trim();
        if !content.starts_with('#')
            && let Some((current, value)) = split_entry(content)
            && current == name
        {
            // `value` is a part of `text`, so the difference of the lengths gives its place.
            let end_of_content = start + line.trim_end().len();
            let first = end_of_content - value.len();
            found = Some(first..first + value_length(value));
        }
        start += line.len();
    }
    found
}

/// The length of a value with its quotes, and without the comment after it.
fn value_length(text: &str) -> usize {
    let Some(quote) = text.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        return plain_length(text);
    };
    let mut escaped = false;
    for (index, character) in text.char_indices().skip(1) {
        match character {
            _ if escaped => escaped = false,
            '\\' if quote == '"' => escaped = true,
            c if c == quote => return index + 1,
            _ => {}
        }
    }
    text.len()
}

/// The length of a value without quotes. A comment starts with `#` after white space.
fn plain_length(text: &str) -> usize {
    let end = text
        .char_indices()
        .find(|&(index, c)| c == '#' && (index == 0 || text[..index].ends_with([' ', '\t'])))
        .map_or(text.len(), |(index, _)| index);
    text[..end].trim_end().len()
}

/// The form of a value in the file. The parser gives the same value again.
fn encode(value: &str) -> String {
    let simple = |byte: u8| byte.is_ascii_alphanumeric() || b"_-./:@%+=,".contains(&byte);
    if !value.is_empty() && value.bytes().all(simple) {
        return value.to_owned();
    }
    // Single quotes also stop the expansion of `$` in other programs.
    if !value.contains(['\'', '\n', '\r']) {
        return format!("'{value}'");
    }
    let mut text = String::with_capacity(value.len() + 2);
    text.push('"');
    for character in value.chars() {
        match character {
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            '"' | '\\' => text.extend(['\\', character]),
            _ => text.push(character),
        }
    }
    text.push('"');
    text
}

fn parse_line(line: &str) -> Option<(&str, String)> {
    let (name, value) = split_entry(line)?;
    Some((name, parse_value(value)?))
}

/// The name of an entry, and the text from the start of its value.
fn split_entry(line: &str) -> Option<(&str, &str)> {
    let line = match line.strip_prefix("export") {
        Some(rest) if rest.starts_with([' ', '\t']) => rest.trim_start(),
        _ => line,
    };
    let (name, value) = line.split_once('=')?;
    let name = name.trim_end();
    is_name(name).then(|| (name, value.trim_start()))
}

fn parse_value(text: &str) -> Option<String> {
    let Some(quote) = text.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        return Some(text[..plain_length(text)].to_owned());
    };
    let mut value = String::new();
    let mut chars = text[1..].chars();
    loop {
        match chars.next()? {
            c if c == quote => break,
            // Only double quotes have escapes.
            '\\' if quote == '"' => match chars.next()? {
                'n' => value.push('\n'),
                'r' => value.push('\r'),
                't' => value.push('\t'),
                c @ ('"' | '\\') => value.push(c),
                c => value.extend(['\\', c]),
            },
            c => value.push(c),
        }
    }
    let rest = chars.as_str().trim_start();
    (rest.is_empty() || rest.starts_with('#')).then_some(value)
}

/// True if the path names the own secret file `.env.<environment>` in the collection root.
pub(crate) fn is_own_file(root: &Path, path: &Path, environment: &str) -> bool {
    let path = root.join(path);
    path.parent() == Some(root)
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix(".env."))
            == Some(environment)
}

/// Reads the `.env` file of the active environment.
///
/// Without a `dotEnvFilePath`, it reads `.env` in the collection root, if it exists. A
/// relative path starts at the collection root. An own secret file that does not exist counts as
/// empty, for example after a clone. The file `.env` does not apply then.
pub fn load_dotenv(
    root: &Path,
    access: &PathAccess,
    environment: Option<&Environment>,
) -> Result<DotenvValues, CoreError> {
    let selected = environment.and_then(|environment| environment.dotenv_path.as_deref());
    let own = environment
        .zip(selected)
        .is_some_and(|(environment, path)| is_own_file(root, path, &environment.name));
    let optional_file = own || selected.is_none();
    let selected = selected.unwrap_or(Path::new(DEFAULT_FILE));
    if optional_file {
        let optional = root.join(selected);
        match fs::metadata(&optional) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(DotenvValues::default());
            }
            Err(error) => return Err(CoreError::io(&optional, &error)),
            Ok(_) => {}
        }
    }
    let path = access.check(root, selected)?;
    read_dotenv(&path)
}

/// Reads a `.env` file that the caller selects. The file can be outside the collection.
///
/// The size limit and the regular-file check apply. The caller grants no path permission.
pub fn load_dotenv_file(path: &Path) -> Result<DotenvValues, CoreError> {
    read_dotenv(path)
}

fn read_dotenv(path: &Path) -> Result<DotenvValues, CoreError> {
    DotenvValues::parse(&read_text(path)?, path)
}

/// The read steps of all loaders: a regular file, a size limit, and UTF-8 text.
fn read_text(path: &Path) -> Result<String, CoreError> {
    let io_error = |error: io::Error| CoreError::io(path, &error);
    // A pipe or a device could block the read.
    if !fs::metadata(path).map_err(io_error)?.is_file() {
        return Err(io_error(io::Error::from(io::ErrorKind::InvalidInput)));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(io_error)?
        .take(MAX_DOTENV_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > MAX_DOTENV_FILE_BYTES {
        return Err(CoreError::LimitExceeded {
            path: path.to_path_buf(),
            limit: Limit::FileSize,
        });
    }
    String::from_utf8(bytes).map_err(|error| {
        let valid = error.utf8_error().valid_up_to();
        let line = error.as_bytes()[..valid]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
            + 1;
        CoreError::DotenvSyntax {
            path: path.to_path_buf(),
            line,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<DotenvValues, CoreError> {
        DotenvValues::parse(text, Path::new(".env"))
    }

    #[test]
    fn reads_quotes_comments_and_export() {
        let values = parse(concat!(
            "\u{feff}# comment\r\n\r\n",
            "A=plain # comment\r\n",
            "export B = \"two\\nlines # kept\" # comment\n",
            "C='$A \\n'\n",
            "D=a#b\n",
            "E=\n",
            "F= # only a comment\n",
            "exported=1\nA=last\n",
        ))
        .unwrap();
        let get = |name| values.get(name).unwrap();
        assert_eq!(get("A"), "last");
        assert_eq!(get("B"), "two\nlines # kept");
        assert_eq!(get("C"), "$A \\n");
        assert_eq!(get("D"), "a#b");
        assert_eq!((get("E"), get("F")), ("", ""));
        assert_eq!(get("exported"), "1");
        assert!(!format!("{values:?}").contains("last"));
    }

    #[test]
    fn merge_replaces_equal_names() {
        let mut values = parse("A=1\nB=2\n").unwrap();
        values.merge(parse("B=3\nC=4\n").unwrap());
        assert_eq!(values.get("A"), Some("1"));
        assert_eq!(values.get("B"), Some("3"));
        assert_eq!(values.get("C"), Some("4"));
    }

    #[test]
    fn loads_a_selected_file_outside_any_collection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ci.env");
        std::fs::write(&path, "TOKEN=abc\n").unwrap();
        assert_eq!(load_dotenv_file(&path).unwrap().get("TOKEN"), Some("abc"));
        let missing = load_dotenv_file(&dir.path().join("none.env")).unwrap_err();
        assert_eq!(missing.key(), "error.file.not_found");
        // A directory is not a regular file.
        assert!(load_dotenv_file(dir.path()).is_err());
    }

    fn document(text: &str) -> DotenvDocument {
        DotenvDocument::parse(text.to_owned(), Path::new(".env")).unwrap()
    }

    #[test]
    fn a_change_keeps_the_rest_of_the_file() {
        let mut file = document("# top\nA=1 # one\nexport B = \"x # y\" # two\nA=2\nC=\n");
        for (name, value) in [("A", "3"), ("B", "b c"), ("C", "4"), ("D", "5")] {
            file.set(name, value).unwrap();
            assert_eq!(file.get(name), Some(value));
        }
        assert_eq!(
            file.text(),
            "# top\nA=1 # one\nexport B = 'b c' # two\nA=3\nC=4\nD=5\n"
        );
        assert_eq!(parse(file.text()).unwrap(), file.values);
        assert!(!format!("{file:?}").contains("b c"));
    }

    #[test]
    fn a_comment_after_a_value_stays_a_comment() {
        for text in ["A= # note\n", "A=# note\n", "A=\"x\"# note\n"] {
            let mut file = document(text);
            file.set("A", "new").unwrap();
            assert!(file.text().ends_with("new # note\n"), "{}", file.text());
            assert_eq!(parse(file.text()).unwrap().get("A"), Some("new"));
        }
    }

    #[test]
    fn an_unsupported_name_changes_nothing() {
        let mut file = document("A=1\n");
        for name in ["", "a b", "é", "a=b", "a#b"] {
            let error = file.set(name, "x").unwrap_err();
            assert_eq!(error.key(), "error.environment.secret_name");
        }
        assert_eq!(file.text(), "A=1\n");
    }

    #[test]
    fn only_a_file_in_the_root_is_an_own_file() {
        let root = Path::new("/c");
        for path in [".env.dev", "./.env.dev", "/c/.env.dev"] {
            assert!(is_own_file(root, Path::new(path), "dev"), "{path}");
        }
        for path in [
            ".env",
            ".env.prod",
            "sub/.env.dev",
            "/d/.env.dev",
            ".env.a/dev",
        ] {
            assert!(!is_own_file(root, Path::new(path), "dev"), "{path}");
        }
    }

    #[test]
    fn errors_hold_the_line_number_only() {
        for line in [
            "s3cret",
            "=s3cret",
            "a b=s3cret",
            "A=\"s3cret",
            "A='x' s3cret",
        ] {
            let error = parse(&format!("OK=1\n{line}\n")).unwrap_err();
            assert_eq!(error.key(), "error.dotenv.syntax", "{line}");
            assert_eq!(error.args()[1], ("line", "2".to_owned()));
            assert!(!format!("{error:?}").contains("s3cret"));
        }
    }
}
