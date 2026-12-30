//! Fallback order, arguments, and key coverage (FR-058 to FR-067).

use std::cell::Cell;

use apiman_core::error::CoreError;
use apiman_core::i18n::{I18nCatalog, LocaleSource};

const WARNING_KEYS: [&str; 4] = [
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
    for key in CoreError::KEYS.iter().chain(&WARNING_KEYS) {
        assert_ne!(catalog.get(key), *key, "{key}");
    }
}
