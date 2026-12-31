//! The response panel (US3, FR-021, FR-024, FR-074 to FR-076, FR-042). The runs use the fake
//! protocol and the engine thread. The window loads and the searches run here on this thread, the
//! same functions that the blocking pool calls in the runtime.

mod support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::i18n::I18nCatalog;
use apiman_tui::app::response_view::{BodyKind, BodyMode, ResponseTab};
use apiman_tui::app::{
    Action, AppState, Effect, Focus, TaskEvent, TaskKind, TextEdit, Workspace, update,
};
use apiman_tui::preferences::Preferences;
use apiman_tui::render::layout::LayoutCache;
use apiman_tui::render::theme::Theme;
use apiman_tui::tasks::engine;
use apiman_tui::tasks::files::execute_open;
use apiman_tui::tasks::viewer;
use apiman_tui::viewer::search;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use support::fake;

fn state_with_request(mode: &str) -> (tempfile::TempDir, AppState) {
    state_with_requests(&[("fake.yml", mode)])
}

fn state_with_requests(files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Views\n",
    )
    .unwrap();
    for (name, mode) in files {
        fs::write(dir.path().join(name), fake::request_text(mode)).unwrap();
    }
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    (dir, state)
}

/// Opens the request the way the runtime does.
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

/// Runs the effects of the response panel on this thread, and applies their results. A load or a
/// search can start another one, so the list grows until the view is still.
fn pump(state: &mut AppState, effects: Vec<Effect>) {
    let mut pending = effects;
    while let Some(effect) = pending.pop() {
        match effect {
            Effect::Load(slot) => {
                let job = slot.take().expect("the load job");
                let generation = job.generation;
                let loaded = viewer::load(job).expect("the window loads");
                let event = TaskEvent::Loaded(Box::new(loaded));
                let next = update(
                    state,
                    Action::Task {
                        kind: TaskKind::RowIndex,
                        generation,
                        event,
                    },
                );
                pending.extend(next.effects);
            }
            Effect::Search(slot) => {
                let job = slot.take().expect("the search job");
                let generation = job.generation;
                let found =
                    search::search(&job.stored, &job.needle, &job.redactor, &job.cancel, |_| {})
                        .expect("the search runs");
                let next = update(
                    state,
                    Action::Task {
                        kind: TaskKind::Search,
                        generation,
                        event: TaskEvent::SearchFinished(found),
                    },
                );
                pending.extend(next.effects);
            }
            _ => {}
        }
    }
}

/// Sends the open request, runs it on the engine thread, and shows its result.
fn send(state: &mut AppState) {
    run_with(state, Action::Send);
}

/// Starts the run of an action, and applies its messages until the run ends.
fn run_with(state: &mut AppState, action: Action) {
    let effects = update(state, action).effects;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let mut pending = Vec::new();
        for effect in effects {
            match effect {
                Effect::Run(start) => {
                    let _ = engine::start(&sender, start);
                }
                other => pending.push(other),
            }
        }
        pump(state, pending);
        while state.run.is_some() {
            let action = tokio::time::timeout(Duration::from_secs(20), receiver.recv())
                .await
                .expect("the run ends")
                .expect("the channel is open");
            let next = update(state, action);
            pump(state, next.effects);
        }
    });
}

fn view(state: &AppState) -> &apiman_tui::app::response_view::ResponseView {
    state.response.as_ref().expect("the response panel is open")
}

fn window_text(state: &AppState) -> Vec<String> {
    view(state)
        .window
        .iter()
        .map(|row| row.text.clone())
        .collect()
}

#[test]
fn a_send_opens_the_response_with_its_body_as_text() {
    let (_dir, mut state) = state_with_request("fast");
    open(&mut state, "fake.yml");
    send(&mut state);
    assert_eq!(view(&state).kind, BodyKind::Text);
    assert_eq!(window_text(&state), vec!["ok".to_owned()]);
}

#[test]
fn a_binary_body_is_not_shown_as_text() {
    let (_dir, mut state) = state_with_request("binary");
    open(&mut state, "fake.yml");
    send(&mut state);
    assert_eq!(view(&state).kind, BodyKind::Binary);
    assert!(view(&state).window.is_empty());
}

#[test]
fn the_tabs_cycle_in_both_directions() {
    let (_dir, mut state) = state_with_request("fast");
    open(&mut state, "fake.yml");
    send(&mut state);
    assert_eq!(view(&state).tab, ResponseTab::Body);
    let next = update(&mut state, Action::ResponseTab(1));
    pump(&mut state, next.effects);
    assert_eq!(view(&state).tab, ResponseTab::Assertions);
    let next = update(&mut state, Action::ResponseTab(1));
    pump(&mut state, next.effects);
    assert_eq!(view(&state).tab, ResponseTab::Headers);
    let next = update(&mut state, Action::ResponseTab(-1));
    pump(&mut state, next.effects);
    assert_eq!(view(&state).tab, ResponseTab::Assertions);
}

#[test]
fn a_json_body_is_formatted_on_request_and_the_raw_view_comes_back() {
    let (_dir, mut state) = state_with_request("json");
    open(&mut state, "fake.yml");
    send(&mut state);
    assert_eq!(view(&state).mode, BodyMode::Raw);
    let next = update(&mut state, Action::ResponseMode);
    pump(&mut state, next.effects);
    assert_eq!(view(&state).mode, BodyMode::Formatted);
    assert_eq!(view(&state).shown, BodyMode::Formatted);
    let text = window_text(&state);
    assert!(
        text.len() > 1,
        "the formatted text has more than one row: {text:?}"
    );
    assert!(text.iter().any(|row| row.contains("\"a\"")), "{text:?}");
    let next = update(&mut state, Action::ResponseMode);
    pump(&mut state, next.effects);
    assert_eq!(view(&state).shown, BodyMode::Raw);
    assert_eq!(window_text(&state), vec![r#"{"b":[2,3],"a":1}"#.to_owned()]);
}

#[test]
fn search_finds_every_match_and_moves_between_them() {
    let (_dir, mut state) = state_with_request("echo");
    open(&mut state, "fake.yml");
    send(&mut state);
    let next = update(&mut state, Action::ResponseSearch);
    pump(&mut state, next.effects);
    for letter in "line".chars() {
        update(&mut state, Action::Text(TextEdit::Insert(letter)));
    }
    let next = update(&mut state, Action::TextConfirm);
    pump(&mut state, next.effects);
    // The stored text is "first line", the token line, and "last line". The matches are at the
    // bytes 6 and 35, and the second one is in row 2.
    let search = view(&state).search.as_ref().expect("the search ran");
    assert_eq!(search.positions, vec![6, 35]);
    assert_eq!(search.total, 2);
    assert_eq!(search.current, Some(0));
    let next = update(&mut state, Action::ResponseMatch(1));
    pump(&mut state, next.effects);
    assert_eq!(view(&state).search.as_ref().unwrap().current, Some(1));
    assert_eq!(view(&state).top, 2);
    let next = update(&mut state, Action::ResponseMatch(1));
    pump(&mut state, next.effects);
    assert_eq!(view(&state).search.as_ref().unwrap().current, Some(0));
    assert_eq!(view(&state).top, 0);
}

/// The screen as text, drawn at the given size.
fn screen(state: &AppState, width: u16, height: u16) -> String {
    let catalog = I18nCatalog::english();
    let theme = Theme::new(false, true);
    let mut cache = LayoutCache::default();
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| apiman_tui::render::draw(frame, state, &catalog, &theme, &mut cache))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[test]
fn a_sensitive_header_stays_masked_until_the_reveal() {
    let (_dir, mut state) = state_with_request("echo");
    open(&mut state, "fake.yml");
    send(&mut state);
    state.focus = Focus::Response;
    let next = update(&mut state, Action::ResponseTab(-1));
    pump(&mut state, next.effects);
    assert_eq!(view(&state).tab, ResponseTab::Headers);
    let shown = screen(&state, 100, 30);
    assert!(shown.contains("authorization"), "{shown}");
    assert!(!shown.contains("abc123"), "{shown}");
    let next = update(&mut state, Action::Reveal);
    pump(&mut state, next.effects);
    assert!(view(&state).revealed);
    assert!(screen(&state, 100, 30).contains("abc123"));
    let next = update(&mut state, Action::Reveal);
    pump(&mut state, next.effects);
    assert!(!view(&state).revealed);
    assert!(!screen(&state, 100, 30).contains("abc123"));
}

#[test]
fn a_collection_run_lists_each_result_and_opens_the_one_chosen() {
    let (_dir, mut state) = state_with_requests(&[("a.yml", "fast"), ("b.yml", "binary")]);
    state.workspace.as_mut().unwrap().tree.selected = None;
    run_with(&mut state, Action::Run);
    // The first result is on show, and the list has both results.
    assert_eq!(view(&state).entry, 0);
    assert_eq!(state.results.as_ref().unwrap().entries().len(), 2);
    let next = update(&mut state, Action::ResponseList);
    pump(&mut state, next.effects);
    assert!(view(&state).list);
    let next = update(&mut state, Action::ResponseMove(1));
    pump(&mut state, next.effects);
    assert_eq!(view(&state).list_cursor, 1);
    let next = update(&mut state, Action::ResponseOpen);
    pump(&mut state, next.effects);
    assert_eq!(view(&state).entry, 1);
    assert!(!view(&state).list);
    assert_eq!(view(&state).kind, BodyKind::Binary);
}

#[test]
fn ctrl_c_stops_a_running_search_and_says_so() {
    let (_dir, mut state) = state_with_request("echo");
    open(&mut state, "fake.yml");
    send(&mut state);
    state.focus = Focus::Response;
    let next = update(&mut state, Action::ResponseSearch);
    pump(&mut state, next.effects);
    for letter in "line".chars() {
        update(&mut state, Action::Text(TextEdit::Insert(letter)));
    }
    // The search is started, but it does not run yet, so Ctrl+C reaches it first.
    let started = update(&mut state, Action::TextConfirm).effects;
    let job_cancel = match started.first() {
        Some(Effect::Search(_)) => true,
        _ => panic!("a search was started"),
    };
    assert!(job_cancel);
    update(&mut state, Action::CancelRun);
    assert!(
        view(&state)
            .search
            .as_ref()
            .unwrap()
            .cancel
            .load(std::sync::atomic::Ordering::Relaxed),
        "the cancel flag is set"
    );
    pump(&mut state, started);
    assert!(!view(&state).search.as_ref().unwrap().running);
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "tui.notice.search_cancelled"
    );
}

#[test]
fn the_panel_draws_the_status_tabs_and_the_body() {
    let (_dir, mut state) = state_with_request("fast");
    open(&mut state, "fake.yml");
    send(&mut state);
    let catalog = I18nCatalog::english();
    let theme = Theme::new(false, true);
    let mut cache = LayoutCache::default();
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| apiman_tui::render::draw(frame, &state, &catalog, &theme, &mut cache))
        .unwrap();
    let screen: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(screen.contains("Body"), "{screen}");
    assert!(screen.contains("200"), "{screen}");
    assert!(screen.contains("ok"), "{screen}");
}

#[test]
fn a_long_list_keeps_the_selected_row_on_the_screen() {
    let names: Vec<String> = (0..30).map(|index| format!("r{index:02}.yml")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "fast")).collect();
    let (_dir, mut state) = state_with_requests(&files);
    state.workspace.as_mut().unwrap().tree.selected = None;
    run_with(&mut state, Action::Run);
    let next = update(&mut state, Action::ResponseList);
    pump(&mut state, next.effects);
    assert!(!screen(&state, 100, 30).contains(">  30. "));
    let next = update(&mut state, Action::ResponseMove(29));
    pump(&mut state, next.effects);
    assert!(screen(&state, 100, 30).contains(">  30. "));
}
