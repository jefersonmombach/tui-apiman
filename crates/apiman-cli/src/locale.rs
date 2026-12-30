//! Locale selection. The CLI has no locale catalogs yet, so each locale other than `en` gives
//! English text and a warning (R14, FR-096).

use apiman_core::i18n::{I18nCatalog, LocaleSource};

/// The source of the CLI. It has no catalogs.
pub struct NoCatalogs;

impl LocaleSource for NoCatalogs {
    fn load(&self, _locale: &str) -> Option<String> {
        None
    }
}

/// The catalog of the run and the locale name, when that locale has no catalog.
pub struct Selection {
    pub catalog: I18nCatalog,
    pub unknown: Option<String>,
}

/// Selects the locale. The flag has priority over the environment value.
pub fn select(
    flag: Option<&str>,
    environment: Option<&str>,
    source: &dyn LocaleSource,
) -> Selection {
    let locale = flag
        .or(environment)
        .filter(|name| !name.is_empty())
        .unwrap_or("en");
    let catalog =
        I18nCatalog::with_locale(locale, source).unwrap_or_else(|_| I18nCatalog::english());
    let unknown = (locale != "en" && source.load(locale).is_none()).then(|| locale.to_owned());
    Selection { catalog, unknown }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small secondary catalog for the tests.
    struct TestCatalogs;

    impl LocaleSource for TestCatalogs {
        fn load(&self, locale: &str) -> Option<String> {
            (locale == "xx").then(|| "cli.usage.hint: \"Hinweis\"\n".to_owned())
        }
    }

    /// The keys of the fixed texts. The flag table adds its help keys to the test.
    const KEYS: &[&str] = &[
        "cli.usage.unknown_command",
        "cli.usage.unknown_flag",
        "cli.usage.unexpected_argument",
        "cli.usage.missing_target",
        "cli.usage.missing_value",
        "cli.usage.unexpected_value",
        "cli.usage.invalid_value",
        "cli.usage.invalid_number",
        "cli.usage.invalid_variable",
        "cli.usage.invalid_name",
        "cli.usage.invalid_reporter",
        "cli.usage.requires",
        "cli.usage.hint",
        "cli.error.prefix",
        "cli.error.flag_file",
        "cli.error.not_a_file",
        "cli.error.not_a_request",
        "cli.error.no_requests",
        "cli.error.write_report",
        "cli.error.runtime",
        "cli.warning.prefix",
        "cli.warning.insecure",
        "cli.warning.unknown_locale",
        "cli.warning.cancelled",
        "cli.status.passed",
        "cli.status.failed",
        "cli.status.error",
        "cli.status.cancelled",
        "cli.status.skipped",
        "cli.help.main_usage",
        "cli.help.run_usage",
        "cli.help.notice",
        "cli.help.commands_title",
        "cli.help.options_title",
        "cli.help.run_line",
        "cli.help.workspace_line",
        "cli.help.flag.collection",
        "cli.help.target",
        "cli.version",
        "cli.report.collection",
        "cli.report.response",
        "cli.report.assertion",
        "cli.report.expected",
        "cli.report.actual",
        "cli.report.capture",
        "cli.report.steps",
        "cli.report.assertions",
        "cli.report.time",
        "cli.progress.started",
        "cli.progress.finished",
        "cli.progress.skipped",
    ];

    #[test]
    fn the_flag_wins_over_the_environment() {
        let selection = select(Some("xx"), Some("zz"), &TestCatalogs);
        assert_eq!(selection.catalog.get("cli.usage.hint"), "Hinweis");
        assert_eq!(selection.unknown, None);
    }

    #[test]
    fn an_unknown_locale_gives_english_and_its_name() {
        let selection = select(None, Some("zz"), &TestCatalogs);
        assert_eq!(selection.unknown.as_deref(), Some("zz"));
        assert_eq!(
            selection.catalog.get("cli.usage.hint"),
            I18nCatalog::english().get("cli.usage.hint")
        );
    }

    #[test]
    fn an_empty_environment_value_is_not_a_locale() {
        let selection = select(None, Some(""), &NoCatalogs);
        assert_eq!(selection.unknown, None);
    }

    #[test]
    fn every_cli_key_has_an_english_text() {
        let text = include_str!("../../apiman-core/i18n/en.yml");
        let mut keys: Vec<&str> = KEYS.to_vec();
        keys.extend(
            crate::args::FLAGS
                .iter()
                .flat_map(|flag| std::iter::once(flag.help).chain(flag.value)),
        );
        let defined: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("cli."))
            .filter_map(|line| line.split_once(':').map(|(key, _)| key))
            .collect();
        for key in &keys {
            assert!(defined.contains(key), "missing key {key}");
        }
        for key in &defined {
            assert!(keys.contains(key), "unused key {key}");
        }
    }
}
