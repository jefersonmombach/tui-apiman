//! The texts of the workspace in each language (SC-009, FR-049, FR-050, FR-102, FR-105).

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use apiman_core::i18n::{EmbeddedCatalogs, I18nCatalog, LocaleSource};
use apiman_tui::app::{AppState, Overlay};
use apiman_tui::render::layout::LayoutCache;
use apiman_tui::render::theme::Theme;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use support::places::{places, state};

fn catalog(locale: &str) -> I18nCatalog {
    I18nCatalog::with_locale(locale, &EmbeddedCatalogs).unwrap()
}

fn draw(state: &AppState, catalog: &I18nCatalog) -> Buffer {
    let mut cache = LayoutCache::default();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let theme = Theme::new(true, true);
    terminal
        .draw(|frame| apiman_tui::render::draw(frame, state, catalog, &theme, &mut cache))
        .unwrap();
    terminal.backend().buffer().clone()
}

fn rows(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// The positions of the corners and the vertical borders. A title is on a horizontal border, so
/// only that border can change with the language.
fn frame_of(buffer: &Buffer) -> Vec<(u16, u16, String)> {
    let mut found = Vec::new();
    for position in buffer.area.positions() {
        let symbol = buffer[position].symbol();
        if "│║┌┐└┘╔╗╚╝".contains(symbol) {
            found.push((position.x, position.y, symbol.to_owned()));
        }
    }
    found
}

/// The texts between double quotes that start with the prefix, in all files below a directory.
fn keys_in(directory: &Path, prefix: &str, found: &mut BTreeSet<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            keys_in(&path, prefix, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let text = fs::read_to_string(&path).unwrap();
            // The tests at the end of a file can use other names.
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
            for part in code.split('"').filter(|part| part.starts_with(prefix)) {
                found.insert(part.to_owned());
            }
        }
    }
}

/// The `tui.` keys of the English catalog.
fn defined_keys() -> BTreeSet<String> {
    let text = EmbeddedCatalogs.load("en").unwrap();
    text.lines()
        .filter(|line| line.starts_with("tui."))
        .filter_map(|line| line.split_once(':').map(|(key, _)| key.to_owned()))
        .collect()
}

#[test]
fn the_source_and_the_catalog_have_the_same_keys() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut used = BTreeSet::new();
    keys_in(&root, "tui.", &mut used);
    let defined = defined_keys();
    let missing: Vec<_> = used.difference(&defined).collect();
    assert!(missing.is_empty(), "no text: {missing:?}");
    let unused: Vec<_> = defined.difference(&used).collect();
    assert!(unused.is_empty(), "not in use: {unused:?}");
}

#[test]
fn each_place_keeps_its_layout_in_each_language() {
    let keys = defined_keys();
    for locale in EmbeddedCatalogs::LOCALES {
        let catalog = catalog(locale);
        for (place, _dir, state) in places() {
            let buffer = draw(&state, &catalog);
            let english = draw(&state, &I18nCatalog::english());
            assert_eq!(frame_of(&buffer), frame_of(&english), "{locale}: {place}");
            let rows = rows(&buffer);
            let text = rows.join("\n");
            // The fake protocol has no texts, so only the keys of the catalog count.
            for key in &keys {
                assert!(
                    !text.contains(key.as_str()),
                    "{locale}: {place}: {key}\n{text}"
                );
            }
            // The key of the help is never left out. The help itself does not show it.
            let hints = &rows[22];
            let help = catalog.get("tui.hint.help");
            assert!(
                place == "help" || hints.trim_end().ends_with(help),
                "{locale}: {place}: {hints}"
            );
        }
    }
}

#[test]
fn the_text_of_each_prompt_fits_in_each_language() {
    for locale in EmbeddedCatalogs::LOCALES {
        let catalog = catalog(locale);
        for (place, _dir, state) in places() {
            if !matches!(place, "dialog" | "preferences" | "sign-in") {
                continue;
            }
            // The status bar and the panels can shorten a name. A prompt must not.
            let buffer = draw(&state, &catalog);
            let text = rows(&buffer)[..22].join("\n");
            assert!(!text.contains('…'), "{locale}: {place}\n{text}");
        }
        // The box of a name has 62 columns for its text. The fake protocol has a longer name.
        let label = catalog.get("tui.label.protocol");
        let hint = format!("{label}: HTTP. {}", catalog.get("tui.prompt.name.text"));
        assert!(hint.chars().count() <= 62, "{locale}: {hint}");
        let (_dir, mut state) = state();
        state.overlay = Some(Overlay::EnvironmentSelector);
        let text = rows(&draw(&state, &catalog)).join("\n");
        let hint = catalog.get("tui.prompt.environment.text");
        assert!(text.contains(hint), "{locale}\n{text}");
    }
}

#[test]
fn a_missing_entry_shows_the_english_text() {
    struct Partial;
    impl LocaleSource for Partial {
        fn load(&self, _locale: &str) -> Option<String> {
            Some("tui.panel.collection: \"Sammlung\"\n".to_owned())
        }
    }
    let catalog = I18nCatalog::with_locale("xx", &Partial).unwrap();
    let (_dir, state) = state();
    let text = rows(&draw(&state, &catalog)).join("\n");
    assert!(text.contains(" Sammlung "), "{text}");
    assert!(text.contains(" Response "), "{text}");
}
