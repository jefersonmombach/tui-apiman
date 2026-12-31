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
#[cfg(unix)]
use support::fake;
use support::places::requests;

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
    // Windows does not permit a control character in a name.
    let folder = dir.path().join(if cfg!(windows) {
        "a\u{202d}[31mb"
    } else {
        "a\u{1b}[31mb"
    });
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

/// A state with one request of the fake protocol, and a log file.
fn with_log(mode: &str) -> (tempfile::TempDir, AppState, PathBuf) {
    let (dir, mut state) = requests(&[("a.yml", mode)]);
    let logs = dir.path().join("logs");
    let dirs = UserDirs {
        logs: Some(logs.clone()),
        ..UserDirs::default()
    };
    state.logger = Logger::new(&dirs);
    (dir, state, logs.join(FILE_NAME))
}

/// The screen has no control character and no secret of the requests.
fn assert_safe(text: &str) {
    assert_clean(text);
    for secret in ["secret-token", "-token", "secret-"] {
        assert!(!text.contains(secret), "{secret} is on the screen:\n{text}");
    }
}

#[test]
fn a_hostile_response_never_reaches_the_screen() {
    let (_dir, state, _) = with_log("hostile");
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.key(KeyCode::F(6));
        user.sees("[REDACTED]").await;
        assert_safe(&user.text());
        user.key(KeyCode::Tab);
        user.key(KeyCode::Tab);
        user.typed("[");
        user.sees("x-").await;
        assert_safe(&user.text());
    });
    // The secret crosses the edge of the row, and both rows hide their part.
    let window = &screen.state.response.as_ref().unwrap().window;
    assert_eq!(window.len(), 3);
    assert!(window[1].text.ends_with("y[REDACTED]"));
    assert!(window[2].text.starts_with("[REDACTED]"));
    for row in window {
        assert!(!row.text.contains("token"));
        assert!(!row.text.chars().any(char::is_control));
    }
}

#[test]
fn a_failed_step_is_logged_and_its_error_shows_no_secret() {
    let (_dir, state, log) = with_log("fail");
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.key(KeyCode::F(6));
        user.sees("the server refused").await;
        assert_safe(&user.text());
        user.key(KeyCode::F(8));
        user.sees("step_failed").await;
        assert_safe(&user.text());
    });
    let text = fs::read_to_string(log).unwrap();
    let entry = text.lines().find(|line| line.contains("step_failed"));
    let entry = entry.expect("the step is in the log");
    assert!(
        entry.contains("a.yml") && entry.contains("error.io"),
        "{entry}"
    );
    assert!(text.contains("run_finished"), "{text}");
    assert_safe(&text);
}

#[cfg(unix)]
fn git(dir: &std::path::Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .status()
        .unwrap();
    assert!(status.success(), "{args:?}");
}

#[cfg(unix)]
#[test]
fn the_git_panel_masks_a_diff_and_escapes_its_names() {
    let (dir, state) = requests(&[("a.yml", "fast"), ("b.yml", "fast")]);
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    // The old text has secrets that the workspace does not use now.
    let old = fake::request_text("fast").replace("secret-token", "older-token");
    let old = old + "  headers:\n    - name: Authorization\n      value: Bearer older-value\n";
    fs::write(root.join("a.yml"), old).unwrap();
    fs::write(root.join(".env"), "PASSWORD=older-password\n").unwrap();
    git(root, &["add", "-A", "-f"]);
    git(root, &["commit", "-q", "-m", "first"]);
    let new = fake::request_text("fast") + "\u{1b}[31m# red\u{202e}\n";
    fs::write(root.join("a.yml"), new).unwrap();
    fs::write(root.join(".env"), "PASSWORD=newer-password\n").unwrap();
    fs::write(root.join("x\u{1b}[31m-secret-token\u{202e}"), "text\n").unwrap();
    let mut screen = Screen::new(120, 34, state);
    let check = |text: &str| {
        assert_safe(text);
        for secret in ["older", "newer"] {
            assert!(!text.contains(secret), "{secret}:\n{text}");
        }
    };
    screen.live(async |user| {
        // The open request gives its secret to the masks of the session.
        user.key(KeyCode::Down);
        user.key(KeyCode::Enter);
        user.sees("https://fake.test").await;
        user.settle().await;
        user.ctrl('g');
        user.sees("PASSWORD=[REDACTED]").await;
        check(&user.text());
        user.key(KeyCode::Down);
        user.sees("token: [REDACTED]").await;
        user.sees("# red").await;
        check(&user.text());
        user.key(KeyCode::Down);
        user.sees("+text").await;
        check(&user.text());
    });
}
