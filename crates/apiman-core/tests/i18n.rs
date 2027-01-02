//! Fallback order, arguments, key coverage (FR-058 to FR-067), and the embedded catalogs (SC-009).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use apiman_core::auth::AuthError;
use apiman_core::error::CoreError;
use apiman_core::i18n::{EmbeddedCatalogs, I18nCatalog, LocaleSource};
use apiman_core::yaml::parse::parse;

const WARNING_KEYS: [&str; 6] = [
    "warning.oauth2.insecure_address",
    "warning.oauth2.token_call_failed",
    "warning.script_not_run",
    "warning.action_unsupported",
    "warning.environment_option_unsupported",
    "warning.unknown_field",
];

/// A source with one secondary catalog. It counts the calls.
struct Source {
    text: &'static str,
    calls: Cell<usize>,
}

impl Source {
    fn new(text: &'static str) -> Self {
        Self {
            text,
            calls: Cell::new(0),
        }
    }
}

impl LocaleSource for Source {
    fn load(&self, locale: &str) -> Option<String> {
        self.calls.set(self.calls.get() + 1);
        (locale == "xx").then(|| self.text.to_owned())
    }
}

const SECONDARY: &str = "error.file.not_found: \"Nope: {path}\"\nonly.here: \"Here\"\n";

#[test]
fn falls_back_to_english_and_then_to_the_key() {
    let catalog = I18nCatalog::with_locale("xx", &Source::new(SECONDARY)).unwrap();
    assert_eq!(catalog.get("error.file.not_found"), "Nope: {path}");
    assert_eq!(catalog.get("only.here"), "Here");
    assert_eq!(
        catalog.get("error.write.conflict"),
        I18nCatalog::english().get("error.write.conflict")
    );
    assert_eq!(catalog.get("no.such.key"), "no.such.key");
}

#[test]
fn an_unknown_locale_gives_english() {
    let source = Source::new(SECONDARY);
    let catalog = I18nCatalog::with_locale("zz", &source).unwrap();
    assert_eq!(source.calls.get(), 1);
    assert_eq!(catalog.get("only.here"), "only.here");
}

#[test]
fn english_needs_no_source() {
    let source = Source::new(SECONDARY);
    let catalog = I18nCatalog::with_locale("en", &source).unwrap();
    assert_eq!(source.calls.get(), 0);
    assert_ne!(catalog.get("error.file.not_found"), "error.file.not_found");
}

#[test]
fn a_damaged_catalog_gives_an_error() {
    for (text, key) in [
        ("a: [", "error.yaml.syntax"),
        ("- a\n", "error.yaml.invalid_field"),
        ("a: {b: c}\n", "error.yaml.invalid_field"),
    ] {
        let error = I18nCatalog::with_locale("xx", &Source::new(text)).unwrap_err();
        assert_eq!(error.key(), key, "{text}");
    }
    assert!(I18nCatalog::with_locale("xx", &Source::new("# empty\n")).is_ok());
}

#[test]
fn argument_text_is_not_a_template() {
    let catalog = I18nCatalog::english();
    let message = catalog.format(
        "error.yaml.invalid_field",
        &[("field", "{path}"), ("path", "{field}")],
    );
    assert_eq!(message, "The field {path} in {field} is not valid.");
    // A name without an argument stays.
    assert_eq!(catalog.format("{a} {b {c}", &[("c", "1")]), "{a} {b 1");
}

#[test]
fn contains_each_core_key_and_warning_key() {
    let catalog = I18nCatalog::english();
    let keys = CoreError::KEYS.iter().chain(AuthError::KEYS);
    for key in keys.chain(&WARNING_KEYS) {
        assert_ne!(catalog.get(key), *key, "{key}");
    }
}

/// The entries of one embedded catalog.
fn entries(locale: &str) -> BTreeMap<String, String> {
    let text = EmbeddedCatalogs.load(locale).unwrap();
    let node = parse(&text, Path::new(locale)).unwrap().node;
    node.as_mapping()
        .unwrap()
        .iter()
        .map(|(key, value)| (key.clone(), value.as_str().unwrap().to_owned()))
        .collect()
}

/// The names in braces, for example `path` in `{path}`.
fn arguments(text: &str) -> BTreeSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|part| part.split_once('}').map(|(name, _)| name))
        .collect()
}

#[test]
fn each_language_has_the_keys_and_the_arguments_of_english() {
    let english = entries("en");
    for locale in EmbeddedCatalogs::LOCALES {
        let other = entries(locale);
        let keys = |catalog: &BTreeMap<String, String>| -> BTreeSet<String> {
            catalog.keys().cloned().collect()
        };
        assert_eq!(keys(&other), keys(&english), "{locale}");
        for (key, text) in &other {
            assert!(!text.trim().is_empty(), "{locale}: {key} is empty");
            assert_eq!(arguments(text), arguments(&english[key]), "{locale}: {key}");
        }
        assert!(EmbeddedCatalogs::name(locale).is_some(), "{locale}");
    }
}

#[test]
fn each_language_gives_its_own_text() {
    for (locale, text) in [("en", "Save"), ("pt-BR", "Salvar"), ("es", "Guardar")] {
        let catalog = I18nCatalog::with_locale(locale, &EmbeddedCatalogs).unwrap();
        assert_eq!(catalog.get("tui.choice.save"), text);
    }
    assert!(EmbeddedCatalogs.load("zz").is_none());
}

/// The editor has 14 columns for the label of a field (feature 006, FR-079).
#[test]
fn each_label_of_the_authorization_fits_its_column() {
    let text = EmbeddedCatalogs.load("en").unwrap();
    let keys: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("ui.http.field.auth_"))
        .filter_map(|line| line.split_once(':'))
        .map(|(key, _)| key)
        .collect();
    assert!(keys.len() >= 24, "{keys:?}");
    for locale in EmbeddedCatalogs::LOCALES {
        let catalog = I18nCatalog::with_locale(locale, &EmbeddedCatalogs).unwrap();
        for key in &keys {
            let label = catalog.get(key);
            assert!(label.chars().count() <= 14, "{locale}: {key}: {label}");
        }
    }
}
