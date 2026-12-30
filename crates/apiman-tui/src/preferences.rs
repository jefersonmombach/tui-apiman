//! The preference file of the workspace (user-files.md, FR-056, FR-057).

use std::path::Path;

use apiman_core::collection::write;
use apiman_core::error::CoreError;
use apiman_core::yaml::Node;
use apiman_core::yaml::parse::parse;
use apiman_engine::report::Message;

use crate::paths::UserDirs;

/// The file name below the preference directory.
pub const FILE_NAME: &str = "preferences.yml";

const MEBIBYTE: u64 = 1024 * 1024;

/// The clipboard method that the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardMode {
    Auto,
    Native,
    Osc52,
}

impl ClipboardMode {
    /// The text of the file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Native => "native",
            Self::Osc52 => "osc52",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(Self::Auto),
            "native" => Some(Self::Native),
            "osc52" => Some(Self::Osc52),
            _ => None,
        }
    }
}

/// The settings of the workspace. The defaults apply to each missing or invalid value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    /// The language of the texts. `None` selects English.
    pub language: Option<String>,
    pub clipboard: ClipboardMode,
    pub color: bool,
    pub mouse: bool,
    /// The maximum number of response body bytes in RAM.
    pub ram_limit: u64,
    /// The total size of the response bodies that one run keeps.
    pub run_size_limit: u64,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: None,
            clipboard: ClipboardMode::Auto,
            color: true,
            mouse: true,
            ram_limit: 10 * MEBIBYTE,
            run_size_limit: 200 * MEBIBYTE,
        }
    }
}

impl Preferences {
    /// Reads the preference file. It never fails. A damaged file gives the default values and
    /// warnings.
    pub fn load(dirs: &UserDirs) -> (Self, Vec<Message>) {
        let Some(directory) = &dirs.config else {
            return (
                Self::default(),
                vec![Message::new("tui.error.no_user_dirs", Vec::new())],
            );
        };
        let path = directory.join(FILE_NAME);
        let Ok(text) = std::fs::read_to_string(&path) else {
            // A missing file is normal. Other read errors give the default values.
            return if path.exists() {
                (
                    Self::default(),
                    vec![Message::new("tui.error.preferences", Vec::new())],
                )
            } else {
                (Self::default(), Vec::new())
            };
        };
        match parse(&text, &path) {
            Ok(parsed) => Self::from_node(&parsed.node),
            Err(_) => (
                Self::default(),
                vec![Message::new("tui.error.preferences", Vec::new())],
            ),
        }
    }

    /// Writes the known keys to the preference file. Comments and unknown keys are not kept.
    pub fn save(&self, dirs: &UserDirs) -> Result<(), CoreError> {
        let Some(directory) = &dirs.config else {
            let path = Path::new(FILE_NAME);
            let error = std::io::Error::from(std::io::ErrorKind::NotFound);
            return Err(CoreError::io(path, &error));
        };
        crate::paths::create_private_dir(directory)
            .map_err(|error| CoreError::io(directory, &error))?;
        let path = directory.join(FILE_NAME);
        write::replace(&path, self.text().as_bytes())
    }

    /// The text of the preference file.
    pub fn text(&self) -> String {
        let mut text = String::new();
        if let Some(language) = &self.language {
            text.push_str(&format!("language: {language}\n"));
        }
        text.push_str(&format!("clipboard: {}\n", self.clipboard.as_str()));
        text.push_str(&format!("color: {}\n", self.color));
        text.push_str(&format!("mouse: {}\n", self.mouse));
        text.push_str(&format!("ram_limit: {}\n", self.ram_limit));
        text.push_str(&format!("run_size_limit: {}\n", self.run_size_limit));
        text
    }

    /// Reads each known key. A value of the wrong type or a negative number gives the default
    /// of that key and one warning.
    fn from_node(node: &Node) -> (Self, Vec<Message>) {
        let mut preferences = Self::default();
        let mut warnings = Vec::new();
        let mut invalid = |field: &'static str| {
            warnings.push(Message::new(
                "tui.error.preference_value",
                vec![("field", field.to_owned())],
            ));
        };
        let Some(entries) = node
            .as_mapping()
            .or(if node.is_null() { Some(&[]) } else { None })
        else {
            return (
                preferences,
                vec![Message::new("tui.error.preferences", Vec::new())],
            );
        };
        for (key, value) in entries {
            match key.as_str() {
                "language" => match value.as_str().filter(|text| !text.is_empty()) {
                    Some(language) => preferences.language = Some(language.to_owned()),
                    None => invalid("language"),
                },
                "clipboard" => match value.as_str().and_then(ClipboardMode::parse) {
                    Some(mode) => preferences.clipboard = mode,
                    None => invalid("clipboard"),
                },
                "color" => match value.as_bool() {
                    Some(flag) => preferences.color = flag,
                    None => invalid("color"),
                },
                "mouse" => match value.as_bool() {
                    Some(flag) => preferences.mouse = flag,
                    None => invalid("mouse"),
                },
                "ram_limit" => match bytes(value) {
                    Some(limit) => preferences.ram_limit = limit,
                    None => invalid("ram_limit"),
                },
                "run_size_limit" => match bytes(value) {
                    Some(limit) => preferences.run_size_limit = limit,
                    None => invalid("run_size_limit"),
                },
                _ => {}
            }
        }
        (preferences, warnings)
    }
}

/// A byte count of 0 or more.
fn bytes(node: &Node) -> Option<u64> {
    u64::try_from(node.as_i64()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs_with(text: Option<&str>) -> (tempfile::TempDir, UserDirs) {
        let base = tempfile::tempdir().unwrap();
        let config = base.path().join("tui-apiman");
        std::fs::create_dir_all(&config).unwrap();
        if let Some(text) = text {
            std::fs::write(config.join(FILE_NAME), text).unwrap();
        }
        let dirs = UserDirs {
            config: Some(config),
            ..UserDirs::default()
        };
        (base, dirs)
    }

    #[test]
    fn a_missing_file_gives_the_defaults_without_a_warning() {
        let (_base, dirs) = dirs_with(None);
        let (preferences, warnings) = Preferences::load(&dirs);
        assert_eq!(preferences, Preferences::default());
        assert!(warnings.is_empty());
    }

    #[test]
    fn a_valid_file_gives_its_values_and_ignores_unknown_keys() {
        let (_base, dirs) = dirs_with(Some(
            "language: pt-BR\nclipboard: osc52\ncolor: false\nmouse: false\nram_limit: 1024\nrun_size_limit: 4096\nother: 1\n",
        ));
        let (preferences, warnings) = Preferences::load(&dirs);
        assert_eq!(preferences.language.as_deref(), Some("pt-BR"));
        assert_eq!(preferences.clipboard, ClipboardMode::Osc52);
        assert!(!preferences.color);
        assert!(!preferences.mouse);
        assert_eq!(preferences.ram_limit, 1024);
        assert_eq!(preferences.run_size_limit, 4096);
        assert!(warnings.is_empty());
    }

    #[test]
    fn each_invalid_value_gives_its_default_and_one_warning() {
        let (_base, dirs) = dirs_with(Some(
            "clipboard: sometimes\ncolor: maybe\nram_limit: -5\nrun_size_limit: lots\nmouse: false\n",
        ));
        let (preferences, warnings) = Preferences::load(&dirs);
        assert_eq!(preferences.clipboard, ClipboardMode::Auto);
        assert!(preferences.color);
        assert_eq!(preferences.ram_limit, 10 * MEBIBYTE);
        assert_eq!(preferences.run_size_limit, 200 * MEBIBYTE);
        assert!(!preferences.mouse);
        assert_eq!(warnings.len(), 4);
        assert!(
            warnings
                .iter()
                .all(|w| w.key == "tui.error.preference_value")
        );
    }

    #[test]
    fn a_damaged_file_gives_the_defaults_and_one_warning() {
        let (_base, dirs) = dirs_with(Some("color: [unclosed\n"));
        let (preferences, warnings) = Preferences::load(&dirs);
        assert_eq!(preferences, Preferences::default());
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].key, "tui.error.preferences");
    }

    #[test]
    fn save_writes_the_known_keys_and_loads_back() {
        let (_base, dirs) = dirs_with(None);
        let preferences = Preferences {
            language: Some("es".into()),
            clipboard: ClipboardMode::Native,
            mouse: false,
            ..Preferences::default()
        };
        preferences.save(&dirs).unwrap();
        let (loaded, warnings) = Preferences::load(&dirs);
        assert_eq!(loaded, preferences);
        assert!(warnings.is_empty());
    }

    #[test]
    fn without_a_config_directory_the_load_warns_and_the_save_fails() {
        let dirs = UserDirs::default();
        let (preferences, warnings) = Preferences::load(&dirs);
        assert_eq!(preferences, Preferences::default());
        assert_eq!(warnings[0].key, "tui.error.no_user_dirs");
        assert!(preferences.save(&dirs).is_err());
    }
}
