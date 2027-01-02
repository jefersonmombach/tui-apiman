//! The authorization tab: the fields, the token section, and the token actions (feature 006, User
//! Stories 1 and 3). The live tests use the real event loop and its background tasks.

mod support;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use apiman_tui::app::token::TokenRows;
use apiman_tui::app::{Action, AppState, Effect, Overlay, TaskKind, update};
use apiman_tui::log::Level;
use apiman_tui::tasks::files::{execute_open, execute_save};
use crossterm::event::KeyCode;
use support::identity::{self, CLIENT_SECRET, Identity, collection, request, section, token_body};
use support::{Screen, User};

const CLIENT: &str = "client_credentials";
const CODE: &str = "authorization_code";
const OWNER: &str = "resource_owner_password_credentials";

/// A screen for a collection with the files, and the scripts of its server.
fn screen(files: &[(&str, &str)]) -> (tempfile::TempDir, Screen, Arc<Identity>) {
    let dir = collection(files);
    let (state, identity) = identity::state(dir.path());
    (dir, Screen::new(120, 50, state), identity)
}

/// A screen with one request that has a full authorization section.
fn single(flow: &str, more: &[&str]) -> (tempfile::TempDir, Screen, Arc<Identity>) {
    screen(&[("a.yml", &request("a", &section(2, flow, more)))])
}

/// Opens the request under the cursor of the tree, and its authorization tab.
async fn open_tab(user: &User) {
    user.key(KeyCode::Enter);
    user.sees("Address").await;
    user.typed("]");
    user.sees("Type").await;
}

/// Chooses an option of the field under the cursor.
async fn choose(user: &User, option: &str) {
    user.key(KeyCode::Enter);
    user.settle().await;
    user.key(KeyCode::Home);
    let marked = [format!(">  {option}"), format!(">* {option}")];
    for _ in 0..8 {
        user.settle().await;
        if marked.iter().any(|row| user.text().contains(row)) {
            break;
        }
        user.key(KeyCode::Down);
    }
    user.key(KeyCode::Enter);
    user.settle().await;
}

/// Moves the cursor to a row of the tab, and writes a text there.
async fn write(user: &User, row: usize, text: &str) {
    go(user, row);
    user.key(KeyCode::Enter);
    user.input(apiman_tui::input::Input::Paste(text.to_owned()));
    user.key(KeyCode::Enter);
    user.sees(text).await;
}

fn go(user: &User, row: usize) {
    user.key(KeyCode::Home);
    for _ in 0..row {
        user.key(KeyCode::Down);
    }
}

fn status(screen: &Screen) -> &'static str {
    screen.state.status.as_ref().unwrap().message.key
}

fn rows(screen: &Screen) -> &TokenRows {
    let section = screen.state.token.section.as_ref().unwrap();
    section.token.as_ref().unwrap()
}

/// The scenarios 1 to 3 of User Story 1 with the keyboard.
#[test]
fn the_keys_configure_a_request_and_get_a_token() {
    let (dir, mut screen, identity) = screen(&[("a.yml", &request("a", ""))]);
    screen.live(async |user| {
        open_tab(&user).await;
        choose(&user, "oauth2").await;
        // The required grant type is written, and the other defaults are only shown.
        user.sees(CLIENT).await;
        user.sees("Bearer (default)").await;
        user.sees("The authorization field").await;
        write(&user, 2, "https://id.test/token").await;
        write(&user, 3, "app").await;
        write(&user, 4, "{{process.env.client}}").await;
        user.sees("No token").await;
        user.typed("t");
        user.sees("Active, 59 min").await;
        user.sees("The token was received.").await;
        user.sees("{{process.env.client}}").await;
        assert!(!user.text().contains("access-token-1"));
        assert!(!user.text().contains(CLIENT_SECRET));
        user.ctrl('s');
        user.sees("The request is saved.").await;
        user.key(KeyCode::F(5));
        user.sees("the answer").await;
    });
    assert_eq!(identity.calls(), 1);
    let client = identity.client(0).unwrap();
    assert_eq!(client, ("app".to_owned(), CLIENT_SECRET.to_owned()));
    let expected = ["header Authorization: Bearer access-token-1"];
    assert_eq!(identity.tokens(), expected);
    let text = fs::read_to_string(dir.path().join("a.yml")).unwrap();
    assert!(text.contains("flow: client_credentials"), "{text}");
    assert!(!text.contains("Bearer"), "{text}");
}

/// The same with the mouse, and the token in a query parameter.
#[test]
fn a_click_gets_shows_and_clears_the_token() {
    let more = ["tokenConfig: {placement: {query: key}}"];
    let (_dir, mut screen, identity) = single(CLIENT, &more);
    screen.live(async |user| {
        user.click("• a");
        user.sees("Address").await;
        user.click("Access");
        user.sees("No token").await;
        // The placement in the query has no prefix and no header.
        assert!(!user.text().contains("(default) Authorization"));
        user.click("Get token");
        user.sees("Active, 59 min").await;
        user.click("Show");
        user.sees("access-token-1").await;
        user.click("Show");
        user.loses("access-token-1").await;
        user.key(KeyCode::F(5));
        user.sees("the answer").await;
        user.click("Clear");
        user.sees("No token").await;
        user.sees("The token was cleared.").await;
    });
    assert_eq!(identity.tokens(), ["query key: access-token-1"]);
    assert_eq!(identity.calls(), 1);
}

/// The scenario 4 of User Story 1.
#[test]
fn a_refused_client_shows_the_reason_and_keeps_the_old_token() {
    let (_dir, mut screen, identity) = single(CLIENT, &[]);
    screen.live(async |user| {
        open_tab(&user).await;
        user.typed("t");
        user.sees("Active, 59 min").await;
        let body = r#"{"error":"invalid_client","error_description":"The client is unknown."}"#;
        identity.answer(401, body);
        user.typed("t");
        user.sees("The identity provider refused the call: invalid_client")
            .await;
        user.sees("The client is unknown.").await;
        user.sees("Active, 59 min").await;
    });
    assert_eq!(status(&screen), "error.oauth2.provider");
    assert_eq!(identity.calls(), 2);
}

#[test]
fn the_token_is_shown_and_copied_like_a_secret() {
    let (_dir, mut screen, _identity) = single(CLIENT, &[]);
    screen.live(async |user| {
        open_tab(&user).await;
        user.typed("t");
        user.sees("Active, 59 min").await;
        user.key(KeyCode::End);
        user.typed("y");
        user.sees("Copied. The text contains a secret").await;
        user.key(KeyCode::F(7));
        user.sees("access-token-1").await;
        user.key(KeyCode::F(7));
        user.loses("access-token-1").await;
    });
    let copies = &screen.clipboard.0;
    assert_eq!(copies.len(), 1);
    assert_eq!(&*copies[0].text, "access-token-1");
}

#[test]
fn each_grant_type_has_its_fields_and_its_values_come_back() {
    let (dir, mut screen, _identity) = single(CODE, &["scope: read"]);
    screen.live(async |user| {
        open_tab(&user).await;
        user.sees("Sign-in URL").await;
        assert!(!user.text().contains("Owner"));
        user.key(KeyCode::Down);
        choose(&user, OWNER).await;
        user.sees("Owner").await;
        user.sees("Password").await;
        user.loses("Sign-in URL").await;
        choose(&user, CLIENT).await;
        user.loses("Owner").await;
        user.ctrl('s');
        user.sees("The request is saved.").await;
        let text = fs::read_to_string(dir.path().join("a.yml")).unwrap();
        assert!(text.contains("flow: client_credentials"), "{text}");
        assert!(!text.contains("authorizationUrl"), "{text}");
        // The value of the old grant type comes back with it.
        choose(&user, CODE).await;
        user.sees("https://id.test/authorize").await;
    });
}

#[test]
fn a_shown_default_changes_with_its_field_and_comes_back() {
    let (_dir, mut screen, _identity) = single(CLIENT, &[]);
    screen.live(async |user| {
        open_tab(&user).await;
        user.sees("Authorization (default)").await;
        user.sees("true (default)").await;
        // A toggle with the default `true` changes to `false` first.
        go(&user, 10);
        user.typed(" ");
        user.loses("true (default)").await;
        // A query placement removes the header, and the header has then no default.
        write(&user, 9, "token").await;
        user.loses("Authorization (default)").await;
        user.loses("Bearer (default)").await;
        write(&user, 7, "X-Auth").await;
        user.sees("Bearer (default)").await;
        // An empty prefix is a value. Backspace gives the default back.
        go(&user, 8);
        user.key(KeyCode::Enter);
        for _ in 0..8 {
            user.key(KeyCode::Backspace);
        }
        user.key(KeyCode::Enter);
        user.sees("(none)").await;
        user.key(KeyCode::Backspace);
        user.sees("Bearer (default)").await;
    });
}

#[test]
fn a_waiting_token_call_refuses_other_actions_and_can_be_cancelled() {
    let (_dir, mut screen, identity) = single(CLIENT, &[]);
    let refused = "Wait for the token action to finish";
    screen.live(async |user| {
        open_tab(&user).await;
        identity.hang();
        user.typed("t");
        user.sees("Getting the token.").await;
        let keys = [KeyCode::F(5), KeyCode::F(6), KeyCode::F(4)];
        for key in keys {
            user.key(key);
            user.sees(refused).await;
            user.settle().await;
        }
        for letter in ['r', 'o'] {
            user.ctrl(letter);
            user.sees(refused).await;
        }
        user.typed("t");
        user.sees(refused).await;
        user.ctrl('c');
        user.sees("No token").await;
    });
    assert_eq!(status(&screen), "error.oauth2.sign_in_cancelled");
    let level = screen.state.status.as_ref().unwrap().level;
    assert_eq!(level, Level::Warning);
    assert!(identity.tokens().is_empty());
}

#[test]
fn a_run_refuses_a_new_token_but_permits_a_clear() {
    let (_dir, mut screen, identity) = single(CLIENT, &[]);
    screen.live(async |user| {
        open_tab(&user).await;
        user.typed("t");
        user.sees("Active, 59 min").await;
        user.typed("x");
        user.sees("No token").await;
        identity.hang();
        user.key(KeyCode::F(5));
        user.settle().await;
        for key in ["t", "r"] {
            user.typed(key);
            user.sees("Wait for the run to finish").await;
        }
        user.typed("x");
        user.sees("The token was cleared.").await;
        user.ctrl('c');
        user.sees("cancelled").await;
    });
    assert!(identity.tokens().is_empty());
}

#[test]
fn the_keys_of_the_token_work_only_on_their_tab() {
    let (_dir, mut screen, identity) = single(CLIENT, &[]);
    screen.live(async |user| {
        user.key(KeyCode::Enter);
        user.sees("Address").await;
        user.typed("trx");
        user.settle().await;
        assert!(!user.text().contains("token"), "{}", user.text());
    });
    assert_eq!(identity.calls(), 0);
}

/// FR-023: a token address without encryption on a different computer gives a warning.
#[test]
fn a_token_warning_is_visible_after_an_action_a_send_and_a_run() {
    let auth = section(2, CLIENT, &[]).replace("https://id.test", "http://id.test");
    let (_dir, mut screen, _identity) = screen(&[("a.yml", &request("a", &auth))]);
    let warning = "The token address at id.test has no encryption.";
    screen.live(async |user| {
        open_tab(&user).await;
        user.typed("t");
        user.sees(warning).await;
        user.typed("x");
        user.sees("The token was cleared.").await;
        user.key(KeyCode::F(5));
        user.sees("the answer").await;
        user.sees(warning).await;
        user.key(KeyCode::BackTab);
        user.settle().await;
        while !user.text().contains("╔ Collection") {
            user.key(KeyCode::Tab);
            user.settle().await;
        }
        user.key(KeyCode::F(6));
        user.settle().await;
        user.sees("1").await;
        user.key(KeyCode::Tab);
        user.key(KeyCode::Tab);
        user.key(KeyCode::Enter);
        user.settle().await;
    });
    let store = screen.state.results.as_ref().unwrap();
    assert_eq!(store.entries().len(), 1);
}

/// A configuration problem takes the place of the state.
#[test]
fn an_empty_required_field_is_visible_as_a_problem() {
    let auth = section(2, CLIENT, &[]).replace("https://id.test/token", "\"\"");
    let (_dir, mut screen, identity) = screen(&[("a.yml", &request("a", &auth))]);
    screen.live(async |user| {
        open_tab(&user).await;
        user.sees("The authorization field accessTokenUrl is empty.")
            .await;
        user.typed("t");
        user.settle().await;
    });
    assert_eq!(identity.calls(), 0);
}

// ---- User Story 3 ----

fn inheriting() -> Vec<(&'static str, String)> {
    let auth = "  auth: inherit\n";
    vec![
        ("a.yml", request("a", auth)),
        ("b.yml", request("b", auth)),
        ("c.yml", request("c", auth)),
    ]
}

/// A screen for three requests that inherit from the collection.
fn shared(more: &[&str]) -> (tempfile::TempDir, Screen, Arc<Identity>) {
    let files = inheriting();
    let root = format!(
        "info:\n  name: Sample\n\nrequest:\n{}",
        section(2, CLIENT, more)
    );
    let mut all = vec![("opencollection.yml", root.as_str())];
    all.extend(files.iter().map(|(name, text)| (*name, text.as_str())));
    screen(&all)
}

/// The independent test and the scenario 1 of User Story 3. The user writes the configuration in
/// the settings of the collection.
#[test]
fn one_configuration_of_the_collection_serves_each_request() {
    let files = inheriting();
    let files: Vec<_> = files.iter().map(|(name, text)| (*name, &**text)).collect();
    let (dir, mut screen, identity) = screen(&files);
    screen.live(async |user| {
        user.typed("E");
        user.sees("╔ Sample").await;
        choose(&user, "oauth2").await;
        write(&user, 2, "https://id.test/token").await;
        write(&user, 3, "app").await;
        write(&user, 4, "{{process.env.client}}").await;
        // A send needs a request.
        user.key(KeyCode::F(5));
        user.sees("Open a request to send it.").await;
        user.ctrl('s');
        user.sees("The settings are saved.").await;
        user.typed("t");
        user.sees("Active, 59 min").await;
        user.click("• a");
        user.sees("Address").await;
        user.typed("]");
        user.sees("Inherited from").await;
        user.sees("Active, 59 min").await;
        user.key(KeyCode::BackTab);
        user.sees("╔ Collection").await;
        user.key(KeyCode::Home);
        for name in ["a", "b", "c"] {
            user.click(&format!("• {name}"));
            user.sees(&format!("╔ {name}")).await;
            user.key(KeyCode::F(5));
            user.settle().await;
            user.sees("the answer").await;
        }
    });
    assert_eq!(identity.calls(), 1);
    let expected = ["header Authorization: Bearer access-token-1"; 3];
    assert_eq!(identity.tokens(), expected);
    let text = fs::read_to_string(dir.path().join("opencollection.yml")).unwrap();
    assert!(text.contains("accessTokenUrl"), "{text}");
}

/// The scenario 2 of User Story 3, and the key for a refresh.
#[test]
fn an_expired_token_is_refreshed_before_a_send() {
    let (_dir, mut screen, identity) = shared(&[]);
    identity.answer(200, &token_body(1, 1));
    screen.live(async |user| {
        open_tab(&user).await;
        user.typed("t");
        user.sees("Expired").await;
        user.key(KeyCode::F(5));
        user.sees("the answer").await;
        user.sees("Active, 59 min").await;
        user.typed("r");
        user.sees("The token was refreshed.").await;
    });
    assert_eq!(identity.sent(1, "grant_type").unwrap(), "refresh_token");
    assert_eq!(
        identity.sent(1, "refresh_token").unwrap(),
        "refresh-token-1"
    );
    assert_eq!(
        identity.sent(2, "refresh_token").unwrap(),
        "refresh-token-2"
    );
    let expected = ["header Authorization: Bearer access-token-2"];
    assert_eq!(identity.tokens(), expected);
}

/// The scenarios 3 and 4 of User Story 3.
#[test]
fn a_cleared_token_and_a_refused_refresh_give_a_new_token() {
    let (_dir, mut screen, identity) = shared(&[]);
    identity.answer(200, &token_body(1, 1));
    identity.answer(400, r#"{"error":"invalid_grant"}"#);
    screen.live(async |user| {
        open_tab(&user).await;
        user.typed("t");
        user.sees("Expired").await;
        user.key(KeyCode::F(5));
        user.sees("the answer").await;
        user.sees("Active, 59 min").await;
        user.typed("x");
        user.sees("No token").await;
        user.typed("r");
        user.sees("There is no refresh token.").await;
        user.key(KeyCode::F(5));
        user.sees("Active, 59 min").await;
    });
    let kinds: Vec<_> = (0..identity.calls())
        .map(|call| identity.sent(call, "grant_type").unwrap())
        .collect();
    assert_eq!(kinds, [CLIENT, "refresh_token", CLIENT, CLIENT]);
    let tokens = ["access-token-3", "access-token-4"];
    let expected = tokens.map(|token| format!("header Authorization: Bearer {token}"));
    assert_eq!(identity.tokens(), expected);
}

/// FR-039: a different environment or a different collection has no old token.
#[test]
fn a_different_environment_or_collection_deletes_the_tokens() {
    let (dir, mut screen, _identity) = shared(&[]);
    fs::create_dir(dir.path().join("environments")).unwrap();
    fs::write(dir.path().join("environments/dev.yml"), "name: dev\n").unwrap();
    let other = collection(&[("z.yml", &request("z", ""))]);
    let target = other.path().to_str().unwrap().to_owned();
    screen.live(async |user| {
        open_tab(&user).await;
        user.typed("t");
        user.sees("Active, 59 min").await;
        user.key(KeyCode::F(4));
        user.sees("dev").await;
        user.key(KeyCode::Down);
        user.key(KeyCode::Enter);
        user.sees("No token").await;
        user.typed("t");
        user.sees("Active, 59 min").await;
    });
    let (_, view) = screen.state.token.view.as_ref().unwrap();
    let key = view.key.clone().unwrap();
    assert!(screen.state.session.tokens().access_token(&key).is_some());
    screen.live(async |user| {
        user.ctrl('o');
        user.sees("folder").await;
        // The prompt starts with the current folder.
        for _ in 0..100 {
            user.key(KeyCode::Backspace);
        }
        user.input(apiman_tui::input::Input::Paste(target.clone()));
        user.key(KeyCode::Enter);
        user.sees("• z").await;
    });
    assert!(screen.state.session.tokens().access_token(&key).is_none());
}

/// FR-080: an answer 401 to a token shows a hint, and the token stays.
#[test]
fn a_rejected_token_shows_the_keys_to_refresh_and_to_clear() {
    let (_dir, mut screen, identity) = shared(&[]);
    identity.status(401);
    screen.live(async |user| {
        open_tab(&user).await;
        user.key(KeyCode::F(5));
        user.sees("The server rejected the token.").await;
        user.sees("Active, 59 min").await;
        user.key(KeyCode::F(5));
        user.loses("The server rejected the token.").await;
    });
    assert_eq!(identity.calls(), 1);
    assert!(rows(&screen).has_refresh_token);
}

// ---- The settings of a folder and of a collection ----

/// Opens an item with its job, as the runtime does.
fn open(state: &mut AppState, path: &str) {
    let effects = update(state, Action::OpenSettings(path.into())).effects;
    let [Effect::Open(job)] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    let event = execute_open(job);
    let (kind, generation) = (TaskKind::Open, job.generation);
    update(
        state,
        Action::Task {
            kind,
            generation,
            event,
        },
    );
}

fn set(state: &mut AppState, path: &str, text: &str) {
    let tabs = [identity::auth_tab()];
    let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    let fields = open.visible_fields(&tabs);
    open.field = fields
        .iter()
        .position(|field| field.payload_path == path)
        .unwrap();
    update(state, Action::EditorActivate);
    use apiman_tui::app::TextEdit;
    for _ in 0..40 {
        update(state, Action::Text(TextEdit::Backspace));
    }
    update(state, Action::Text(TextEdit::Paste(text.into())));
    update(state, Action::TextConfirm);
}

/// Saves with the job of the runtime. `None` means that the save did not start.
fn save(state: &mut AppState) -> Option<()> {
    let effects = update(state, Action::Save).effects;
    let [Effect::Save(request)] = effects.as_slice() else {
        return None;
    };
    let workspace = state.workspace.as_ref().unwrap();
    let open = workspace.open.as_ref().unwrap();
    let event = execute_save(
        &Arc::clone(&workspace.collection),
        open.path.clone(),
        open.document.clone(),
        *request,
    );
    let (kind, generation) = (TaskKind::FileChange, request.generation);
    update(
        state,
        Action::Task {
            kind,
            generation,
            event,
        },
    );
    Some(())
}

fn read(root: &Path, name: &str) -> String {
    fs::read_to_string(root.join(name)).unwrap()
}

#[test]
fn a_literal_secret_stops_the_save_of_a_folder_and_of_the_collection() {
    let (dir, mut screen, _identity) = shared(&[]);
    let folder = format!(
        "info:\n  name: Users\n  type: folder\n\nrequest:\n{}",
        section(2, CLIENT, &[])
    );
    fs::create_dir(dir.path().join("users")).unwrap();
    fs::write(dir.path().join("users/folder.yml"), &folder).unwrap();
    screen.state = identity::state(dir.path()).0;
    for (path, file) in [("users", "users/folder.yml"), ("", "opencollection.yml")] {
        let before = read(dir.path(), file);
        open(&mut screen.state, path);
        set(
            &mut screen.state,
            "auth.credentials.clientSecret",
            "literal-secret",
        );
        assert_eq!(save(&mut screen.state), None);
        assert_eq!(status(&screen), "tui.error.secret_literal");
        assert_eq!(read(dir.path(), file), before);
        set(
            &mut screen.state,
            "auth.credentials.clientSecret",
            "{{other}}",
        );
        save(&mut screen.state).unwrap();
        assert_eq!(status(&screen), "tui.notice.settings_saved", "{file}");
        assert!(read(dir.path(), file).contains("{{other}}"));
    }
}

/// FR-008: the prefix needs a collection file. Without one, the save writes no file.
#[test]
fn a_prefix_without_a_collection_file_keeps_the_edits() {
    let dir = collection(&[(
        "users/folder.yml",
        &format!(
            "info:\n  name: Users\n  type: folder\n\nrequest:\n{}",
            section(2, CLIENT, &[])
        ),
    )]);
    fs::remove_file(dir.path().join("opencollection.yml")).unwrap();
    let (mut state, _) = identity::state(dir.path());
    let before = read(dir.path(), "users/folder.yml");
    open(&mut state, "users");
    set(&mut state, "auth.tokenConfig.prefix", "JWT");
    save(&mut state).unwrap();
    assert_eq!(state.status.as_ref().unwrap().level, Level::Error);
    let open = state.workspace.as_ref().unwrap().open.as_ref().unwrap();
    assert!(open.modified());
    assert_eq!(read(dir.path(), "users/folder.yml"), before);
    assert!(!dir.path().join("opencollection.yml").exists());
}

/// The prefix is in the collection file, and it returns with the next open.
#[test]
fn a_prefix_of_a_folder_is_saved_in_the_collection_file() {
    let (dir, mut screen, _identity) = shared(&[]);
    open(&mut screen.state, "");
    set(&mut screen.state, "auth.tokenConfig.prefix", "JWT");
    save(&mut screen.state).unwrap();
    assert!(read(dir.path(), "opencollection.yml").contains("JWT"));
    let open_again = screen.state.workspace.as_ref().unwrap();
    assert!(!open_again.open.as_ref().unwrap().modified());
    let (mut state, _) = identity::state(dir.path());
    open(&mut state, "");
    let open = state.workspace.as_ref().unwrap().open.as_ref().unwrap();
    assert_eq!(open.saved_prefix.as_deref(), Some("JWT"));
    assert_eq!(state.overlay, None::<Overlay>);
}
