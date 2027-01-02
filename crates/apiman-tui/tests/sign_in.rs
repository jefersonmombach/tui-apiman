//! The sign-in of a user with a fake browser and a client on the loopback interface (feature 006,
//! User Story 2, SC-003, SC-004, FR-054). No test opens a real browser.

mod support;

use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use apiman_core::auth::address::query_pairs;
use apiman_engine::oauth2::TokenAction;
use apiman_engine::options::RunOptions;
use apiman_engine::runner::{CollectionRunner, RunControl};
use apiman_engine::session::RunSession;
use apiman_tui::app::{Action, Effect, TaskKind, token, update};
use apiman_tui::input::Input;
use apiman_tui::tasks::files::execute_open;
use apiman_tui::tasks::sign_in::{Authorizer, SIGN_IN_MINUTES};
use crossterm::event::KeyCode;
use support::identity::{self, Identity, collection, request, section};
use support::{Opened, Screen, User};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const CODE: &str = "authorization_code";

/// A port that no program uses now.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn is_free(host: &str, port: u16) -> bool {
    TcpListener::bind((host, port)).is_ok()
}

/// A screen with one request whose callback address is `callback`.
fn screen(callback: &str) -> (tempfile::TempDir, Screen, Arc<Identity>) {
    let auth = section(2, CODE, &[&format!("callbackUrl: {callback}")]);
    let dir = collection(&[("a.yml", &request("a", &auth))]);
    let (state, identity) = identity::state(dir.path());
    (dir, Screen::new(120, 40, state), identity)
}

fn local(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

/// Opens the authorization tab, and starts the action for a token.
async fn start(user: &User) {
    user.key(KeyCode::Enter);
    user.sees("Address").await;
    user.typed("]");
    user.sees("No token").await;
    user.typed("t");
    user.sees("╔ Sign in").await;
}

/// The state value of the last opened address.
fn state_of(browser: &Opened) -> String {
    let addresses = browser.0.lock().unwrap();
    let (_, query) = addresses.last().unwrap().split_once('?').unwrap();
    let pairs = query_pairs(query);
    let state = pairs.iter().find(|(name, _)| name == "state").unwrap();
    state.1.clone()
}

/// Sends a request as a browser does, and reads the full answer.
async fn get(host: &str, port: u16, target: &str) -> String {
    let address: SocketAddr = format!("{host}:{port}").parse().unwrap();
    let mut stream = TcpStream::connect(address).await.unwrap();
    let text = format!("GET {target} HTTP/1.1\r\nHost: {host}\r\nAccept: */*\r\n\r\n");
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

fn paste(user: &User, text: &str) {
    user.input(Input::Paste(text.to_owned()));
    user.key(KeyCode::Enter);
}

/// The scenario 1: the browser opens, and the workspace receives the code.
#[test]
fn the_callback_of_the_browser_completes_the_sign_in() {
    for (host, name) in [
        ("127.0.0.1", "127.0.0.1"),
        ("[::1]", "[::1]"),
        ("127.0.0.1", "localhost"),
        ("[::1]", "localhost"),
    ] {
        // Some systems have no IPv6.
        if host == "[::1]" && TcpListener::bind("[::1]:0").is_err() {
            continue;
        }
        let port = free_port();
        let callback = format!("http://{name}:{port}/callback");
        let (_dir, mut screen, identity) = screen(&callback);
        let browser = Arc::clone(&screen.browser);
        screen.live(async |user| {
            start(&user).await;
            user.sees(&format!("Waiting for {callback}")).await;
            let target = format!("/callback?code=code-1&state={}", state_of(&browser));
            let page = get(host, port, &target).await;
            assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
            assert!(page.contains("Sign-in received"), "{page}");
            user.sees("Active, 59 min").await;
            user.loses("╔ Sign in").await;
            user.sees("The token was received.").await;
            assert!(is_free(host.trim_matches(['[', ']']), port));
        });
        assert_eq!(identity.calls(), 1, "{name}");
        assert_eq!(identity.sent(0, "code").unwrap(), "code-1");
        assert_eq!(identity.sent(0, "redirect_uri").unwrap(), callback);
        assert!(identity.sent(0, "code_verifier").unwrap().len() >= 43);
        let addresses = browser.0.lock().unwrap();
        assert_eq!(addresses.len(), 1);
        assert!(addresses[0].starts_with("https://id.test/authorize?response_type=code&"));
    }
}

/// The scenario 2, started by a send: the user copies the address and pastes the callback.
#[test]
fn a_pasted_callback_completes_the_sign_in_of_a_send() {
    let (_dir, mut screen, identity) = screen("https://app.test/done");
    let browser = Arc::clone(&screen.browser);
    screen.live(async |user| {
        user.key(KeyCode::Enter);
        user.sees("Address").await;
        user.key(KeyCode::F(5));
        user.sees("External callback address. Paste it below.")
            .await;
        user.key(KeyCode::F(3));
        user.sees("Copied.").await;
        paste(&user, "https://app.test/done?nothing=1");
        user.sees("This is not a callback address and not a code.")
            .await;
        // The scenario 3 with a pasted address.
        paste(&user, "https://app.test/done?code=c&state=wrong");
        user.sees("Security: the state value").await;
        assert_eq!(identity.calls(), 0);
        let state = state_of(&browser);
        let address = format!("https://app.test/done?code=code-2&state={state}");
        user.input(Input::Paste(address));
        user.settle().await;
        assert!(!user.text().contains("code-2"), "the text is masked");
        user.key(KeyCode::Enter);
        user.sees("the answer").await;
        user.loses("╔ Sign in").await;
    });
    assert_eq!(identity.sent(0, "code").unwrap(), "code-2");
    let expected = ["header Authorization: Bearer access-token-1"];
    assert_eq!(identity.tokens(), expected);
    let addresses = screen.browser.0.lock().unwrap();
    assert_eq!(&*screen.clipboard.0[0].text, addresses[0].as_str());
}

/// The scenario 3: other programs of the computer cannot stop a correct sign-in.
#[test]
fn wrong_connections_do_not_stop_the_wait() {
    let port = free_port();
    let (_dir, mut screen, identity) = screen(&local(port));
    let browser = Arc::clone(&screen.browser);
    screen.live(async |user| {
        start(&user).await;
        // A browser can open a connection and send nothing.
        let address = ("127.0.0.1", port);
        let _silent = TcpStream::connect(address).await.unwrap();
        for target in ["/favicon.ico", "/", "/callback/x?code=a"] {
            let page = get("127.0.0.1", port, target).await;
            assert!(page.starts_with("HTTP/1.1 404"), "{page}");
        }
        let mut post = TcpStream::connect(address).await.unwrap();
        post.write_all(b"POST /callback HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut answer = String::new();
        post.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
        // A head above the limit has no answer of the sign-in.
        let long = format!("/callback?code={}", "a".repeat(9000));
        let mut stream = TcpStream::connect(address).await.unwrap();
        let _ = stream.write_all(format!("GET {long}").as_bytes()).await;
        let page = get("127.0.0.1", port, "/callback?code=evil&state=wrong<script>").await;
        assert!(page.starts_with("HTTP/1.1 400"), "{page}");
        assert!(!page.contains("evil") && !page.contains("script"), "{page}");
        user.sees("Security: the state value").await;
        assert_eq!(identity.calls(), 0);
        let target = format!("/callback?code=good&state={}", state_of(&browser));
        let page = get("127.0.0.1", port, &target).await;
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        user.sees("Active, 59 min").await;
    });
    assert_eq!(identity.sent(0, "code").unwrap(), "good");
}

#[test]
fn a_used_port_permits_only_the_paste() {
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    let (_dir, mut screen, identity) = screen(&local(port));
    screen.live(async |user| {
        start(&user).await;
        user.sees("The port is in use. Paste the address below.")
            .await;
        paste(&user, "only-the-code");
        user.sees("Active, 59 min").await;
    });
    assert_eq!(identity.sent(0, "code").unwrap(), "only-the-code");
}

#[test]
fn a_denied_access_ends_the_sign_in() {
    let port = free_port();
    let (_dir, mut screen, identity) = screen(&local(port));
    let browser = Arc::clone(&screen.browser);
    screen.live(async |user| {
        start(&user).await;
        let state = state_of(&browser);
        let target =
            format!("/callback?error=access_denied&error_description=No+access&state={state}");
        let page = get("127.0.0.1", port, &target).await;
        assert!(page.starts_with("HTTP/1.1 400"), "{page}");
        assert!(!page.contains("access_denied"), "{page}");
        user.loses("╔ Sign in").await;
        user.sees("refused the call: access_denied No access").await;
        assert!(is_free("127.0.0.1", port));
    });
    assert_eq!(identity.calls(), 0);
}

/// The scenario 4, and the copy of a long address on a small screen.
#[test]
fn escape_cancels_the_sign_in_and_closes_the_port() {
    let port = free_port();
    let (_dir, mut screen, identity) = screen(&local(port));
    screen.live(async |user| {
        start(&user).await;
        assert!(!is_free("127.0.0.1", port));
        // The help is over the dialog, and the dialog comes back.
        user.key(KeyCode::F(1));
        user.sees("╔ Help").await;
        user.key(KeyCode::Esc);
        user.sees("╔ Sign in").await;
        user.click("Cancel");
        user.loses("╔ Sign in").await;
        user.sees("The sign-in was cancelled.").await;
        assert!(is_free("127.0.0.1", port));
        // A new sign-in can use the same port.
        user.typed("t");
        user.sees("Waiting for").await;
        user.key(KeyCode::Esc);
        user.loses("╔ Sign in").await;
    });
    assert_eq!(identity.calls(), 0);
}

/// `Esc` cancels only the sign-in, and the run does not ask again (FR-061). `Ctrl+C` cancels the
/// run too.
#[test]
fn a_run_continues_after_escape_and_ends_after_a_cancel() {
    let port = free_port();
    let callback = format!("callbackUrl: {}", local(port));
    let root = format!(
        "info:\n  name: Sample\n\nrequest:\n{}",
        section(2, CODE, &[&callback])
    );
    let inherit = |name| request(name, "  auth: inherit\n");
    let files = [
        ("opencollection.yml", root),
        ("a.yml", inherit("a")),
        ("b.yml", inherit("b")),
        ("c.yml", request("c", "")),
    ];
    let files: Vec<_> = files.iter().map(|(name, text)| (*name, &**text)).collect();
    let dir = collection(&files);
    let (state, identity) = identity::state(dir.path());
    let mut screen = Screen::new(120, 40, state);
    let browser = Arc::clone(&screen.browser);
    let run = async |user: &User| {
        user.click("Sample");
        user.key(KeyCode::F(6));
        user.sees("╔ Sign in").await;
    };
    // Without a selected item, the run has the full collection.
    screen.state.workspace.as_mut().unwrap().tree.selected = None;
    screen.live(async |user| {
        run(&user).await;
        user.key(KeyCode::Esc);
        user.sees("The run finished with failures.").await;
    });
    assert_eq!(browser.0.lock().unwrap().len(), 1);
    // Only the request without an authorization was sent.
    assert_eq!(identity.tokens(), ["none"]);
    assert_eq!(screen.state.results.as_ref().unwrap().entries().len(), 3);

    screen.live(async |user| {
        run(&user).await;
        user.ctrl('c');
        user.sees("The run was cancelled.").await;
        assert!(!user.text().contains("╔ Sign in"));
    });
    assert_eq!(identity.tokens(), ["none"]);
    assert!(is_free("127.0.0.1", port));
}

#[test]
fn an_exit_during_a_sign_in_closes_the_port() {
    let port = free_port();
    let (_dir, mut screen, identity) = screen(&local(port));
    screen.live(async |user| {
        start(&user).await;
        user.ctrl('q');
        user.exit().await;
    });
    assert!(is_free("127.0.0.1", port));
    assert_eq!(identity.calls(), 0);
}

/// FR-045: a tab with an authorization starts nothing.
#[test]
fn no_browser_opens_without_an_action_of_the_user() {
    let (_dir, mut screen, identity) = screen(&local(free_port()));
    screen.live(async |user| {
        user.key(KeyCode::Enter);
        user.sees("Address").await;
        user.typed("]");
        user.sees("No token").await;
        user.settle().await;
    });
    assert!(screen.browser.0.lock().unwrap().is_empty());
    assert_eq!(identity.calls(), 0);
}

/// FR-054: the wait has a limit of 5 minutes. The clock of the test moves without a wait.
#[tokio::test(start_paused = true)]
async fn the_sign_in_ends_after_five_minutes() {
    let port = free_port();
    let (_dir, mut screen, _identity) = screen(&local(port));
    let state = &mut screen.state;
    let effects = update(state, Action::OpenRequest("a.yml".into())).effects;
    let [Effect::Open(job)] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    let (kind, generation) = (TaskKind::Open, job.generation);
    let event = execute_open(job);
    update(
        state,
        Action::Task {
            kind,
            generation,
            event,
        },
    );
    let (jobs, _messages) = tokio::sync::mpsc::unbounded_channel();
    let authorizer = Authorizer::new(support::tools(), jobs, TaskKind::Token, 1);
    let runner =
        CollectionRunner::new(Arc::clone(&state.registry)).with_authorizer(Arc::new(authorizer));
    let item = token::item(state).unwrap();
    let started = tokio::time::Instant::now();
    let error = runner
        .token_action(
            item.item().unwrap(),
            TokenAction::Get,
            &RunOptions::default(),
            &RunControl::default(),
            &RunSession::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(error.key(), "error.oauth2.sign_in_timeout");
    assert_eq!(SIGN_IN_MINUTES, 5);
    assert_eq!(started.elapsed().as_secs(), 300);
    assert!(started.elapsed() < Duration::from_secs(301));
    assert!(is_free("127.0.0.1", port));
}
