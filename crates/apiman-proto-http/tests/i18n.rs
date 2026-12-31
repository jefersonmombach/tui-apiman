//! FR-060: the English catalog contains every HTTP key, and no HTTP key is unused.

use std::collections::BTreeSet;

use apiman_core::i18n::I18nCatalog;
use apiman_proto_http::{HTTP_ERROR_KEYS, HTTP_UI_KEYS};

const CATALOG: &str = include_str!("../../apiman-core/i18n/en.yml");

/// The keys of the catalog that start with a given prefix.
fn catalog_keys(prefix: &str) -> BTreeSet<&str> {
    CATALOG
        .lines()
        .filter_map(|line| line.split(':').next())
        .filter(|key| key.starts_with(prefix))
        .collect()
}

#[test]
fn english_catalog_has_each_listed_key() {
    let catalog = I18nCatalog::english();
    for key in HTTP_ERROR_KEYS.iter().chain(HTTP_UI_KEYS) {
        assert_ne!(catalog.get(key), *key, "missing text for {key}");
    }
}

#[test]
fn every_http_catalog_key_is_listed() {
    let listed: BTreeSet<&str> = HTTP_ERROR_KEYS
        .iter()
        .chain(HTTP_UI_KEYS)
        .copied()
        .collect();
    let mut found = catalog_keys("error.http.");
    found.extend(catalog_keys("ui.http."));
    for key in &found {
        assert!(listed.contains(key), "unlisted catalog key {key}");
    }
    assert_eq!(found.len(), listed.len());
}

/// The request panel has 52 columns in a terminal of 80 columns. Each label has a space on both
/// sides, and only the last space can be cut (FR-105 of feature 004).
#[test]
fn the_tabs_fit_in_the_smallest_common_terminal_in_each_language() {
    use apiman_core::i18n::EmbeddedCatalogs;
    use apiman_core::protocol::ProtocolUiDescriptor;

    let descriptor = apiman_proto_http::HttpUiDescriptor::new();
    for locale in EmbeddedCatalogs::LOCALES {
        let catalog = I18nCatalog::with_locale(locale, &EmbeddedCatalogs).unwrap();
        let columns: usize = descriptor
            .tabs()
            .iter()
            .map(|tab| catalog.get(tab.label_key).chars().count() + 2)
            .sum();
        assert!(columns <= 53, "{locale}: {columns}");
    }
}
