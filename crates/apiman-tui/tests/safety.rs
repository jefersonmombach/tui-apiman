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
use support::identity;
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

// ---- OAuth 2.0 (feature 006, SC-008, SC-009) ----

/// A collection with one request that has this authorization, and directories for the user files.
fn authorized(
    auth: &str,
) -> (
    tempfile::TempDir,
    tempfile::TempDir,
    Screen,
    Arc<identity::Identity>,
) {
    let dir = identity::collection(&[("a.yml", &identity::request("a", auth))]);
    let user = tempfile::tempdir().unwrap();
    let (mut state, server) = identity::state(dir.path());
    let dirs = UserDirs {
        logs: Some(user.path().join("logs")),
        cache: Some(user.path().join("cache")),
        ..UserDirs::default()
    };
    state.logger = Logger::new(&dirs);
    state.options.temp_dir = Some(dirs.tmp());
    let mut screen = Screen::new(120, 50, state);
    screen.dirs = dirs;
    (dir, user, screen, server)
}

/// The text of each file below a directory, without the `.env` file of the user.
fn all_files(directory: &std::path::Path) -> String {
    let mut text = String::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            text += &all_files(&path);
        } else if !path.ends_with(".env") {
            text += &String::from_utf8_lossy(&fs::read(&path).unwrap());
        }
    }
    text
}

fn has_none(text: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(!text.contains(secret), "{secret} is in:\n{text}");
    }
}

/// Opens the authorization tab of the request.
async fn open_authorization(user: &support::User) {
    user.key(KeyCode::Enter);
    user.sees("Address").await;
    user.typed("]");
    user.sees("Type").await;
}

#[test]
fn no_file_and_no_screen_has_a_credential_or_a_token() {
    let owner = "resource_owner_password_credentials";
    let auth = identity::section(2, owner, &[]);
    let (dir, user_files, mut screen, _server) = authorized(&auth);
    let secrets = [
        identity::CLIENT_SECRET,
        identity::PASSWORD,
        "access-token",
        "refresh-token",
    ];
    let check = |user: &support::User| {
        assert_clean(&user.text());
        has_none(&user.text(), &secrets);
    };
    screen.live(async |user| {
        open_authorization(&user).await;
        check(&user);
        user.typed("t");
        user.sees("Active, 59 min").await;
        check(&user);
        // A change of the scope, so that the save writes the file.
        user.key(KeyCode::Home);
        for _ in 0..8 {
            user.key(KeyCode::Down);
        }
        user.key(KeyCode::Enter);
        user.typed("all");
        user.key(KeyCode::Enter);
        user.ctrl('s');
        user.sees("The request is saved.").await;
        user.typed("r");
        user.sees("There is no refresh token.").await;
        check(&user);
        for key in [KeyCode::F(5), KeyCode::F(6)] {
            user.key(key);
            user.settle().await;
            check(&user);
        }
        user.sees("Active, 59 min").await;
        user.key(KeyCode::F(8));
        user.sees("token_finished").await;
        check(&user);
    });
    let log = fs::read_to_string(user_files.path().join("logs").join(FILE_NAME)).unwrap();
    // The log has only the action and the error key (FR-070).
    assert!(log.contains("action=get"), "{log}");
    assert!(log.contains("error.oauth2.no_refresh_token"), "{log}");
    assert!(!log.contains("id.test"), "{log}");
    for directory in [dir.path(), user_files.path()] {
        has_none(&all_files(directory), &secrets);
    }
    assert!(all_files(dir.path()).contains("scope: all"));
}

/// The text of an identity provider is not trusted (FR-069).
#[test]
fn hostile_texts_of_an_identity_provider_never_reach_the_screen() {
    let auth = identity::section(2, "client_credentials", &[]);
    let (_dir, _user, mut screen, server) = authorized(&auth);
    let hostile = "\\u001b]0;title\\u0007\\u202e\\u001b[31mred";
    let token = format!(
        r#"{{"access_token":"access-token-1","token_type":"Bearer","scope":"{hostile} {}"}}"#,
        identity::CLIENT_SECRET
    );
    server.answer(200, &token);
    let error = format!(
        r#"{{"error":"bad{hostile}","error_description":"{hostile} {}"}}"#,
        identity::CLIENT_SECRET
    );
    server.answer(400, &error);
    screen.live(async |user| {
        open_authorization(&user).await;
        user.typed("t");
        user.sees("Scope").await;
        user.sees("red").await;
        assert_clean(&user.text());
        has_none(&user.text(), &[identity::CLIENT_SECRET]);
        user.typed("t");
        user.sees("The identity provider refused the call").await;
        assert_clean(&user.text());
        has_none(&user.text(), &[identity::CLIENT_SECRET]);
    });
}

/// FR-068: a literal value stops the save for each secret field and for a secret parameter.
#[test]
fn a_literal_credential_stops_the_save() {
    let owner = "resource_owner_password_credentials";
    let extra = [
        "additionalParameters:",
        "  accessTokenRequest:",
        "    - {name: client_assertion, value: \"{{process.env.client}}\", placement: body}",
        "    - {name: audience, value: api, placement: body}",
    ];
    for (row, entry, stops) in [
        (5, None, true),
        (8, None, true),
        (14, Some(1), true),
        (14, Some(2), false),
    ] {
        let auth = identity::section(2, owner, &extra);
        let (dir, _user, mut screen, _server) = authorized(&auth);
        let before = fs::read_to_string(dir.path().join("a.yml")).unwrap();
        screen.live(async |user| {
            open_authorization(&user).await;
            // A harmless parameter is visible.
            user.sees("audience: api").await;
            user.key(KeyCode::Home);
            let rows = row + entry.unwrap_or(0);
            // The cursor starts on the first row.
            for _ in 1..rows {
                user.key(KeyCode::Down);
            }
            user.key(KeyCode::Enter);
            for _ in 0..40 {
                user.key(KeyCode::Backspace);
            }
            user.typed("literal-value");
            user.settle().await;
            assert_eq!(user.text().contains("literal-value"), !stops);
            user.key(KeyCode::Enter);
            user.ctrl('s');
            let end = match stops {
                true => "is a literal secret",
                false => "The request is saved.",
            };
            user.sees(end).await;
            assert_eq!(user.text().contains("literal-value"), !stops);
        });
        let after = fs::read_to_string(dir.path().join("a.yml")).unwrap();
        assert_eq!(after == before, stops, "{row} {entry:?}:\n{after}");
    }
}

/// The Git panel masks the literal credentials of each item, also when it is not open.
#[test]
fn a_diff_masks_the_credentials_of_an_authorization() {
    let (registry, _) = identity::registry();
    let diff = "@@ -1 +1 @@\n+  clientSecret: literal-1\n+  password: literal-2\n\
        +  - name: client_assertion\n+    value: literal-3\n+  - name: audience\n\
        +    value: visible\n+  clientSecret: \"{{name}}\"\n";
    let redactor = apiman_tui::app::secrets::in_diff(diff, &registry, &Redactor::default());
    let text = redactor.text(diff);
    assert!(!text.contains("literal-"), "{text}");
    assert!(
        text.contains("visible") && text.contains("{{name}}"),
        "{text}"
    );
}

/// The code, the PKCE secret, and the pasted address of a sign-in (FR-064, FR-069).
#[test]
fn a_sign_in_shows_and_keeps_no_secret() {
    let more = [
        "callbackUrl: https://app.test/done",
        "pkce: {method: plain}",
        "state: fixed-state",
    ];
    let auth = identity::section(2, "authorization_code", &more);
    let (dir, user_files, mut screen, server) = authorized(&auth);
    let browser = Arc::clone(&screen.browser);
    let verifier = || {
        let addresses = browser.0.lock().unwrap();
        let (_, query) = addresses.last().unwrap().split_once('?').unwrap();
        apiman_core::auth::address::query_pairs(query)
            .into_iter()
            .find(|(name, _)| name == "code_challenge")
            .unwrap()
            .1
    };
    let mut verifiers = Vec::new();
    screen.live(async |user| {
        open_authorization(&user).await;
        user.typed("t");
        user.sees("╔ Sign in").await;
        // With the method `plain`, the address contains the PKCE secret.
        user.sees("state=fixed-state").await;
        verifiers.push(verifier());
        has_none(&user.text(), &[&verifiers[0][..20]]);
        let hostile = "error_description=%1B%5B31mred%07%E2%80%AE+client-secret-1";
        let denied = format!("https://app.test/done?state=fixed-state&error=denied&{hostile}");
        user.input(Input::Paste(denied));
        user.key(KeyCode::Enter);
        user.sees("The identity provider refused the call: denied")
            .await;
        assert_clean(&user.text());
        has_none(&user.text(), &[identity::CLIENT_SECRET]);
        user.typed("t");
        user.sees("╔ Sign in").await;
        verifiers.push(verifier());
        let address = "https://app.test/done?state=fixed-state&code=the-pasted-code";
        user.input(Input::Paste(address.to_owned()));
        user.settle().await;
        has_none(&user.text(), &["the-pasted-code"]);
        user.key(KeyCode::Enter);
        user.sees("Active").await;
        has_none(&user.text(), &["the-pasted-code"]);
        user.key(KeyCode::F(8));
        user.sees("token_finished").await;
        has_none(&user.text(), &["the-pasted-code", "access-token"]);
    });
    assert_eq!(server.sent(0, "code").unwrap(), "the-pasted-code");
    assert_eq!(server.sent(0, "code_verifier").unwrap(), verifiers[1]);
    assert_ne!(verifiers[0], verifiers[1]);
    for directory in [dir.path(), user_files.path()] {
        let secrets = [
            "the-pasted-code",
            "access-token",
            &verifiers[0],
            &verifiers[1],
        ];
        has_none(&all_files(directory), &secrets);
    }
}
