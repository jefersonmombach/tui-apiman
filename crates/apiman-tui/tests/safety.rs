//! Safety of the screen and the log: control characters and secrets never reach the screen, the
//! log file, or the log viewer (SC-007, SC-008, FR-042, FR-044, FR-091).

mod support;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::redact::Redactor;
use apiman_engine::report::Message;
use apiman_tui::app::{Action, Workspace, update};
use apiman_tui::app::{AppState, Overlay};
use apiman_tui::input::Input;
use apiman_tui::log::{FILE_NAME, Level, Logger};
use apiman_tui::paths::UserDirs;
use apiman_tui::preferences::Preferences;
use apiman_tui::tasks::OpenJob;
use apiman_tui::tasks::files::execute_open;
use crossterm::event::{KeyCode, KeyModifiers};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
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

const HOSTILE_TOKEN: &str = "abc\\e[31mdef";

/// A collection with one request whose token has a control sequence, and a second request.
fn hostile_collection() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("opencollection.yml"), "info:\n  name: H\n").unwrap();
    let folder = dir.path().join("a\u{1b}[31mb");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("folder.yml"), "info:\n  name: \"F\\ax\"\n").unwrap();
    let request = format!(
        "info:\n  name: \"Q\\e\"\n  type: http\n\nhttp:\n  method: GET\n  url: https://h.test\n  target: https://h.test\n  token: \"{HOSTILE_TOKEN}\"\n  mode: json\n  payload: body\n"
    );
    fs::write(dir.path().join("r\u{202e}q.yml"), request.clone()).unwrap();
    fs::write(dir.path().join("second.yml"), request.replace("abc", "two")).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(support::fake::registry_for(
        apiman_core::protocol::ProtocolKind::HTTP,
    ));
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    (dir, state)
}

/// Opens a request the way the runtime does.
fn open(state: &mut AppState, path: &str) {
    let effects = update(state, Action::OpenRequest(PathBuf::from(path))).effects;
    for effect in effects {
        if let apiman_tui::app::Effect::Open(job) = effect {
            let job: OpenJob = job;
            let generation = job.generation;
            let event = execute_open(&job);
            update(
                state,
                Action::Task {
                    kind: apiman_tui::app::TaskKind::Open,
                    generation,
                    event,
                },
            );
        }
    }
}

#[test]
fn hostile_names_and_values_never_reach_the_screen() {
    let (_dir, mut state) = hostile_collection();
    open(&mut state, "r\u{202e}q.yml");
    let mut screen = Screen::new(100, 30, state);
    screen.drive(Vec::new());
    assert_clean(&screen.text());
    assert!(!screen.text().contains(HOSTILE_TOKEN));
}

#[test]
fn the_reveal_key_shows_the_secret_until_a_second_press() {
    let (_dir, mut state) = hostile_collection();
    open(&mut state, "r\u{202e}q.yml");
    let mut screen = Screen::new(100, 30, state);
    let key = || Input::Key(KeyCode::F(7), KeyModifiers::NONE);
    screen.drive(vec![key()]);
    // The screen shows the escape as visible text, never as the control character.
    assert!(
        screen.text().contains("abc\\u{1b}[31mdef"),
        "{}",
        screen.text()
    );
    assert!(!screen.text().contains('\u{1b}'));
    screen.drive(vec![key()]);
    assert!(!screen.text().contains("abc"), "{}", screen.text());
}

#[test]
fn a_reveal_ends_when_another_item_is_opened() {
    let (_dir, mut state) = hostile_collection();
    open(&mut state, "r\u{202e}q.yml");
    update(&mut state, Action::Reveal);
    assert!(state.revealed.is_some());
    open(&mut state, "second.yml");
    assert!(
        state.revealed.is_none(),
        "the reveal stays on the other item"
    );
}
