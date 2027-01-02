//! The copy actions (`y` and `Y`, FR-031, FR-034, FR-080, FR-081). A copy queues one clipboard
//! effect, which the loop writes between two frames. The tests read the effect, so no real
//! clipboard is needed.

mod support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_tui::app::{Action, AppState, Effect, Focus, TaskKind, Workspace, update};
use apiman_tui::clipboard::{Environment, Method, TmuxSetting, Wrap};
use apiman_tui::preferences::{ClipboardMode, Preferences};
use apiman_tui::tasks::files::execute_open;
use support::fake;

fn state_with(mode: &str) -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Copy\n",
    )
    .unwrap();
    fs::write(dir.path().join("fake.yml"), fake::request_text(mode)).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    state.preferences.clipboard = ClipboardMode::Osc52;
    state.clipboard_env = Environment {
        ssh: false,
        tmux: Some(TmuxSetting::Passthrough),
    };
    (dir, state)
}

fn open(state: &mut AppState, path: &str) {
    let Effect::Open(job) = update(state, Action::OpenRequest(PathBuf::from(path)))
        .effects
        .remove(0)
    else {
        panic!("not an open job");
    };
    let generation = job.generation;
    let event = execute_open(&job);
    update(
        state,
        Action::Task {
            kind: TaskKind::Open,
            generation,
            event,
        },
    );
}

/// The clipboard effects of an action.
fn copies(state: &mut AppState, action: Action) -> Vec<apiman_tui::clipboard::Copy> {
    update(state, action)
        .effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Clipboard(copy) => Some(copy),
            _ => None,
        })
        .collect()
}

fn status_key(state: &AppState) -> &'static str {
    state.status.as_ref().expect("a status").message.key
}

#[test]
fn y_copies_the_selected_field_once_with_its_real_value() {
    let (_dir, mut state) = state_with("fast");
    open(&mut state, "fake.yml");
    state.focus = Focus::Editor;
    let effects = copies(&mut state, Action::Copy);
    assert_eq!(effects.len(), 1, "exactly one write");
    assert_eq!(status_key(&state), "tui.notice.copied");
    assert_eq!(effects[0].method, Method::Osc52(Wrap::Tmux));
}

#[test]
fn a_secret_field_is_copied_but_the_status_never_shows_its_value() {
    let (_dir, mut state) = state_with("fast");
    open(&mut state, "fake.yml");
    state.focus = Focus::Editor;
    let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    // The token of the fake protocol is the secret field.
    let token = open
        .visible_fields(state.registry.descriptor(&fake::kind()).unwrap().tabs())
        .iter()
        .position(|field| field.secret)
        .expect("the fake protocol has a secret field");
    open.field = token;
    let effects = copies(&mut state, Action::Copy);
    assert_eq!(effects.len(), 1);
    assert_eq!(&*effects[0].text, "secret-token");
    assert_eq!(status_key(&state), "tui.notice.copied_secret");
    let message = format!("{:?}", state.status);
    assert!(!message.contains("secret-token"), "{message}");
}

#[test]
fn a_sensitive_header_is_copied_with_its_real_value() {
    let (_dir, mut state) = state_with("echo");
    open(&mut state, "fake.yml");
    run_send(&mut state);
    state.focus = Focus::Response;
    update(&mut state, Action::ResponseTabAt(0));
    let effects = copies(&mut state, Action::Copy);
    assert_eq!(effects.len(), 1);
    assert_eq!(&*effects[0].text, "authorization: Bearer abc123");
    assert_eq!(status_key(&state), "tui.notice.copied_secret");
}

#[test]
fn y_on_a_response_body_copies_the_full_body() {
    let (_dir, mut state) = state_with("fast");
    open(&mut state, "fake.yml");
    run_send(&mut state);
    state.focus = Focus::Response;
    let effects = copies(&mut state, Action::Copy);
    assert_eq!(effects.len(), 1);
    assert_eq!(&*effects[0].text, "ok");
}

#[test]
fn y_upper_copies_the_visible_rows_without_line_numbers() {
    let (_dir, mut state) = state_with("echo");
    open(&mut state, "fake.yml");
    run_send(&mut state);
    state.focus = Focus::Response;
    let effects = copies(&mut state, Action::CopyRows);
    assert_eq!(effects.len(), 1);
    assert_eq!(
        &*effects[0].text,
        "first line\ntoken=secret-token\nlast line"
    );
    // The screen keeps the mask, and the message names no value.
    assert_eq!(status_key(&state), "tui.notice.copied_secret");
    let window = &state.response.as_ref().unwrap().window;
    assert_eq!(window[1].text, "token=[REDACTED]");
    assert!(!format!("{window:?}").contains("secret-token"));
}

#[test]
fn a_blocked_clipboard_writes_nothing_and_names_the_tmux_setting() {
    let (_dir, mut state) = state_with("fast");
    open(&mut state, "fake.yml");
    state.focus = Focus::Editor;
    state.clipboard_env = Environment {
        ssh: false,
        tmux: Some(TmuxSetting::Blocked),
    };
    let effects = copies(&mut state, Action::Copy);
    assert!(effects.is_empty(), "nothing is written");
    assert_eq!(status_key(&state), "tui.notice.clipboard_tmux");
}

#[test]
fn the_native_clipboard_is_used_when_the_preference_says_so() {
    let (_dir, mut state) = state_with("fast");
    open(&mut state, "fake.yml");
    state.focus = Focus::Editor;
    state.preferences.clipboard = ClipboardMode::Native;
    let effects = copies(&mut state, Action::Copy);
    assert_eq!(effects[0].method, Method::Native);
}

/// Sends the open request and applies its result, on the engine thread.
fn run_send(state: &mut AppState) {
    let effects = update(state, Action::Send).effects;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        for effect in effects {
            if let Effect::Run(start) = effect {
                let _ = apiman_tui::tasks::engine::start(&sender, start, &support::tools());
            }
        }
        while state.run.is_some() {
            let action = receiver.recv().await.expect("the channel is open");
            let next = update(state, action);
            for effect in next.effects {
                if let Effect::Load(slot) = effect {
                    let job = slot.take().expect("the load job");
                    let generation = job.generation;
                    let loaded = apiman_tui::tasks::viewer::load(job).expect("the window loads");
                    update(
                        state,
                        Action::Task {
                            kind: TaskKind::RowIndex,
                            generation,
                            event: apiman_tui::app::TaskEvent::Loaded(Box::new(loaded)),
                        },
                    );
                }
            }
        }
    });
}
