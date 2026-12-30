//! Safety of the screen and the log: control characters and secrets never reach the screen, the
//! log file, or the log viewer (SC-007, SC-008, FR-042, FR-044, FR-091).

mod support;

use apiman_core::redact::Redactor;
use apiman_engine::report::Message;
use apiman_tui::app::{AppState, Overlay};
use apiman_tui::input::Input;
use apiman_tui::log::{FILE_NAME, Level, Logger};
use apiman_tui::paths::UserDirs;
use apiman_tui::preferences::Preferences;
use crossterm::event::{KeyCode, KeyModifiers};
use support::Screen;

const SECRET: &str = "hunter22-secret";

fn redactor() -> Redactor {
    Redactor::new(
        std::iter::empty::<&str>(),
        [SECRET],
        std::iter::empty::<&str>(),
    )
}

/// A state with a hostile status message: a control sequence, a bell, and the secret.
fn hostile_state() -> AppState {
    let mut state = AppState::new(Preferences::default());
    state.redactor = redactor();
    state.set_status(
        Level::Error,
        Message::new(
            "tui.error.terminal",
            vec![(
                "detail",
                format!("token {SECRET}\u{1b}[31m red\u{7} bell\u{202e}rtl"),
            )],
        ),
    );
    state
}

fn assert_clean(text: &str) {
    for character in text.chars() {
        let is_control = character.is_control() && character != '\n';
        assert!(
            !is_control,
            "control character {:?} on the screen",
            character
        );
        assert!(
            !('\u{202a}'..='\u{202e}').contains(&character),
            "bidi override on the screen"
        );
    }
    assert!(
        !text.contains(SECRET),
        "the secret is on the screen:\n{text}"
    );
}

#[test]
fn the_screen_has_no_control_character_and_no_secret() {
    let mut screen = Screen::new(80, 24, hostile_state());
    screen.drive(Vec::new());
    assert_clean(&screen.text());
}

#[test]
fn the_log_file_and_the_log_viewer_hide_the_secret() {
    let base = tempfile::tempdir().unwrap();
    let logs = base.path().join("logs");
    let dirs = UserDirs {
        logs: Some(logs.clone()),
        ..UserDirs::default()
    };
    let mut logger = Logger::new(&dirs);
    logger.record(
        "step_failed",
        &[
            ("request", "login\u{1b}[0m".to_owned()),
            ("error", format!("token {SECRET}")),
        ],
        &redactor(),
    );
    let text = std::fs::read_to_string(logs.join(FILE_NAME)).unwrap();
    assert!(text.contains("step_failed"), "{text}");
    assert!(!text.contains(SECRET), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");

    let mut state = AppState::new(Preferences::default());
    state.logger = logger;
    state.overlay = Some(Overlay::LogViewer);
    let mut screen = Screen::new(80, 24, state);
    screen.drive(vec![Input::Key(KeyCode::Char('x'), KeyModifiers::NONE)]);
    assert!(screen.text().contains("step_failed"));
    assert_clean(&screen.text());
}
