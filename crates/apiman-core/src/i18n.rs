//! Translation catalog.

use std::collections::HashMap;
use std::path::Path;

use crate::error::CoreError;
use crate::yaml::parse::parse;

const ENGLISH: &str = include_str!("../i18n/en.yml");
const ENGLISH_LOCALE: &str = "en";
const PORTUGUESE: &str = include_str!("../i18n/pt-BR.yml");
const SPANISH: &str = include_str!("../i18n/es.yml");

/// Supplies the text of a non-English catalog.
pub trait LocaleSource {
    /// The catalog text for a locale, or `None` for an unknown locale.
    fn load(&self, locale: &str) -> Option<String>;
}

/// The catalogs that are part of the library: `en`, `pt-BR`, and `es` (FR-102).
#[derive(Clone, Copy, Debug)]
pub struct EmbeddedCatalogs;

impl EmbeddedCatalogs {
    /// The locale names, with English first.
    pub const LOCALES: &'static [&'static str] = &[ENGLISH_LOCALE, "pt-BR", "es"];

    /// The name of a locale in its own language. An unknown locale gives `None`.
    pub fn name(locale: &str) -> Option<&'static str> {
        match locale {
            ENGLISH_LOCALE => Some("English"),
            "pt-BR" => Some("Português (Brasil)"),
            "es" => Some("Español"),
            _ => None,
        }
    }
}

impl LocaleSource for EmbeddedCatalogs {
    fn load(&self, locale: &str) -> Option<String> {
        let text = match locale {
            ENGLISH_LOCALE => ENGLISH,
            "pt-BR" => PORTUGUESE,
            "es" => SPANISH,
            _ => return None,
        };
        Some(text.to_owned())
    }
}

type Messages = HashMap<String, String>;

/// The English messages and the messages of one selected locale.
#[derive(Clone, Debug)]
pub struct I18nCatalog {
    english: Messages,
    selected: Option<Messages>,
}

/// Reads a flat mapping of keys to texts.
fn read(text: &str, path: &Path) -> Result<Messages, CoreError> {
    let node = parse(text, path)?.node;
    let invalid = |field: &str| CoreError::InvalidField {
        path: path.to_path_buf(),
        field: field.to_owned(),
    };
    // A file with comments only has no messages.
    if node.is_null() {
        return Ok(Messages::new());
    }
    node.as_mapping()
        .ok_or_else(|| invalid(""))?
        .iter()
        .map(|(key, value)| {
            let message = value.as_str().ok_or_else(|| invalid(key))?;
            Ok((key.clone(), message.to_owned()))
        })
        .collect()
}

impl I18nCatalog {
    /// The catalog that is part of the library.
    pub fn english() -> Self {
        // A test proves that the embedded file is valid.
        Self {
            english: read(ENGLISH, Path::new("en.yml")).unwrap_or_default(),
            selected: None,
        }
    }

    /// The catalog of a locale, with English as the fallback.
    ///
    /// It calls the source only for a locale that is not `en`. An unknown locale gives
    /// the English catalog. A damaged catalog gives an error.
    pub fn with_locale(locale: &str, source: &dyn LocaleSource) -> Result<Self, CoreError> {
        let mut catalog = Self::english();
        if locale != ENGLISH_LOCALE
            && let Some(text) = source.load(locale)
        {
            let file = format!("{locale}.yml");
            catalog.selected = Some(read(&text, Path::new(&file))?);
        }
        Ok(catalog)
    }

    /// The message of a key. A missing key gives the key. It does not allocate.
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.selected
            .as_ref()
            .and_then(|messages| messages.get(key))
            .or_else(|| self.english.get(key))
            .map_or(key, String::as_str)
    }

    /// The message of a key with each `{name}` replaced by its argument.
    ///
    /// A name without an argument stays. Argument text is never a template.
    pub fn format(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut rest = self.get(key);
        let mut result = String::with_capacity(rest.len());
        while let Some(open) = rest.find('{') {
            result.push_str(&rest[..open]);
            rest = &rest[open..];
            let found = args.iter().find_map(|(name, value)| {
                let after = rest[1..].strip_prefix(name)?.strip_prefix('}')?;
                Some((*value, after))
            });
            if let Some((value, after)) = found {
                result.push_str(value);
                rest = after;
            } else {
                result.push('{');
                rest = &rest[1..];
            }
        }
        result.push_str(rest);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_catalog_is_valid() {
        assert!(!read(ENGLISH, Path::new("en.yml")).unwrap().is_empty());
    }
}
