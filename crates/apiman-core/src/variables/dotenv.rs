//! `.env` files. The parser does not expand variables.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use super::environment::Environment;
use crate::collection::PathAccess;
use crate::error::{CoreError, Limit};
use crate::limits::MAX_DOTENV_FILE_BYTES;

const DEFAULT_FILE: &str = ".env";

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

fn parse_line(line: &str) -> Option<(&str, String)> {
    let line = match line.strip_prefix("export") {
        Some(rest) if rest.starts_with([' ', '\t']) => rest.trim_start(),
        _ => line,
    };
    let (name, value) = line.split_once('=')?;
    let name = name.trim_end();
    let valid = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte));
    if !valid {
        return None;
    }
    Some((name, parse_value(value.trim_start())?))
}

fn parse_value(text: &str) -> Option<String> {
    let Some(quote) = text.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        // A comment starts with `#` after white space.
        let end = text
            .char_indices()
            .find(|&(index, c)| c == '#' && (index == 0 || text[..index].ends_with([' ', '\t'])))
            .map_or(text.len(), |(index, _)| index);
        return Some(text[..end].trim_end().to_owned());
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

/// Reads the `.env` file of the active environment.
///
/// Without a `dotEnvFilePath`, it reads `.env` in the collection root, if it exists. A
/// relative path starts at the collection root.
pub fn load_dotenv(
    root: &Path,
    access: &PathAccess,
    environment: Option<&Environment>,
) -> Result<DotenvValues, CoreError> {
    let selected = environment.and_then(|environment| environment.dotenv_path.as_deref());
    if selected.is_none() {
        let default = root.join(DEFAULT_FILE);
        match fs::metadata(&default) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(DotenvValues::default());
            }
            Err(error) => return Err(CoreError::io(&default, &error)),
            Ok(_) => {}
        }
    }
    let path = access.check(root, selected.unwrap_or(Path::new(DEFAULT_FILE)))?;
    read_dotenv(&path)
}

/// Reads a `.env` file that the caller selects. The file can be outside the collection.
///
/// The size limit and the regular-file check apply. The caller grants no path permission.
pub fn load_dotenv_file(path: &Path) -> Result<DotenvValues, CoreError> {
    read_dotenv(path)
}

/// The read steps of both loaders: a regular file, a size limit, and UTF-8 text.
fn read_dotenv(path: &Path) -> Result<DotenvValues, CoreError> {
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
    let text = std::str::from_utf8(&bytes).map_err(|error| {
        let line = bytes[..error.valid_up_to()]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
            + 1;
        CoreError::DotenvSyntax {
            path: path.to_path_buf(),
            line,
        }
    })?;
    DotenvValues::parse(text, path)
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
