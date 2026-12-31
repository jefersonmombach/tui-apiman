//! Send, run, and cancel (R7, FR-020, FR-069 to FR-073, FR-077, FR-101, SC-014). The runs use the
//! fake protocol and the engine thread, as the runtime starts them.

mod support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::yaml::Node;
use apiman_engine::report::StepStatus;
use apiman_tui::app::{Action, AppState, Effect, TaskKind, Workspace, update};
use apiman_tui::input::Input;
use apiman_tui::preferences::Preferences;
use apiman_tui::runtime::action_for;
use apiman_tui::tasks::engine;
use apiman_tui::tasks::files::execute_open;
use crossterm::event::{KeyCode, KeyModifiers};
use support::fake;

fn collection_with(files: &[(&str, &str)]) -> (tempfile::TempDir, Collection) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Runs\n",
    )
    .unwrap();
    for (name, mode) in files {
        fs::write(dir.path().join(name), fake::request_text(mode)).unwrap();
    }
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    (dir, collection)
}

fn state_with(collection: Collection) -> AppState {
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    state
}

/// Opens a request the way the runtime does.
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

fn edit_mode(state: &mut AppState, mode: &str) {
    let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    open.document
        .set_field("mode", Some(Node::string(mode)))
        .unwrap();
}

/// Clears the tree selection, so F6 runs the whole collection.
fn select_nothing(state: &mut AppState) {
    state.workspace.as_mut().unwrap().tree.selected = None;
}

fn run_effect(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, Effect::Run(_)))
}

/// Runs the effects of the run on the engine thread, and applies its messages until the run ends.
/// `cancel_after` cancels the run once that many steps have finished. It fails instead of waiting
/// forever.
fn drive(state: &mut AppState, effects: Vec<Effect>, cancel_after: Option<usize>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        for effect in effects {
            if let Effect::Run(start) = effect {
                let _ = engine::start(&sender, start);
            }
        }
        while state.run.is_some() {
            let action = tokio::time::timeout(Duration::from_secs(20), receiver.recv())
                .await
                .expect("the run ends")
                .expect("the channel is open");
            update(state, action);
            if let (Some(limit), Some(run)) = (cancel_after, &state.run)
                && run.completed >= limit
            {
                update(state, Action::CancelRun);
            }
        }
    });
}

#[test]
fn send_runs_the_unsaved_edits_and_writes_no_file() {
    let (dir, collection) = collection_with(&[("fake.yml", "fast")]);
    let original = fs::read(dir.path().join("fake.yml")).unwrap();
    let mut state = state_with(collection);
    open(&mut state, "fake.yml");
    edit_mode(&mut state, "binary");
    let effects = update(&mut state, Action::Send).effects;
    assert!(run_effect(&effects));
    drive(&mut state, effects, None);
    // The fake protocol answers `fast` with 2 bytes and `binary` with 4, so 4 shows the edit ran.
    let results = state.results.as_ref().expect("the results of the run");
    assert_eq!(results.entries().len(), 1);
    assert_eq!(results.total_bytes(), 4);
    assert_eq!(fs::read(dir.path().join("fake.yml")).unwrap(), original);
}

#[test]
fn send_without_an_open_request_shows_a_notice_and_starts_nothing() {
    let (_dir, collection) = collection_with(&[("fake.yml", "fast")]);
    let mut state = state_with(collection);
    let effects = update(&mut state, Action::Send).effects;
    assert!(effects.is_empty());
    assert!(state.run.is_none());
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "tui.notice.send_no_request"
    );
}

#[test]
fn a_collection_run_uses_the_saved_files_and_says_so_when_the_open_request_has_edits() {
    let (_dir, collection) = collection_with(&[("fake.yml", "fast")]);
    let mut state = state_with(collection);
    open(&mut state, "fake.yml");
    edit_mode(&mut state, "binary");
    select_nothing(&mut state);
    let effects = update(&mut state, Action::Run).effects;
    assert!(run_effect(&effects));
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "tui.notice.run_saved_only"
    );
    drive(&mut state, effects, None);
    // The run used the saved file, so the kept body has the 2 bytes of `fast`.
    assert_eq!(state.results.as_ref().unwrap().total_bytes(), 2);
}

#[test]
fn a_second_run_command_shows_a_notice_and_leaves_the_active_run() {
    let (_dir, collection) = collection_with(&[("a.yml", "fast")]);
    let mut state = state_with(collection);
    let first = update(&mut state, Action::Run).effects;
    assert!(run_effect(&first));
    let cancel_before = state.run.as_ref().unwrap().cancel.clone();
    let second = update(&mut state, Action::Run).effects;
    assert!(second.is_empty());
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "tui.notice.run_active"
    );
    assert!(state.run.is_some());
    assert!(!cancel_before.is_cancelled());
    drive(&mut state, first, None);
}

#[test]
fn while_a_run_is_active_create_and_delete_are_refused() {
    let (dir, collection) = collection_with(&[("a.yml", "fast")]);
    let mut state = state_with(collection);
    let effects = update(&mut state, Action::Run).effects;
    assert!(run_effect(&effects));
    update(&mut state, Action::NewRequest);
    assert!(
        state.name_draft.is_none(),
        "the name prompt opened during a run"
    );
    assert_eq!(state.status.as_ref().unwrap().message.key, "tui.error.busy");
    update(&mut state, Action::DeleteItem);
    assert!(dir.path().join("a.yml").exists());
    drive(&mut state, effects, None);
}

#[test]
fn the_run_keeps_one_result_per_step_and_gives_the_session_back() {
    let (_dir, collection) = collection_with(&[("a.yml", "fast"), ("b.yml", "binary")]);
    let mut state = state_with(collection);
    select_nothing(&mut state);
    let effects = update(&mut state, Action::Run).effects;
    drive(&mut state, effects, None);
    assert!(state.run.is_none());
    assert!(!state.busy);
    let results = state.results.as_ref().unwrap();
    assert_eq!(results.entries().len(), 2);
    assert_eq!(results.entries()[0].result.name, "Fake");
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "tui.notice.run_passed"
    );
}

#[test]
fn a_cancelled_run_keeps_the_results_of_the_finished_steps() {
    let (_dir, collection) = collection_with(&[("a.yml", "fast"), ("b.yml", "slow")]);
    let mut state = state_with(collection);
    select_nothing(&mut state);
    let effects = update(&mut state, Action::Run).effects;
    drive(&mut state, effects, Some(1));
    let results = state.results.as_ref().unwrap();
    assert!(!results.entries().is_empty());
    assert!(matches!(
        results.entries()[0].body,
        apiman_tui::app::responses::BodyState::Kept(_)
    ));
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "tui.notice.run_cancelled"
    );
    assert_eq!(results.entries()[0].result.status, StepStatus::Passed);
}

#[test]
fn quit_cancels_an_active_run_before_the_exit() {
    let (_dir, collection) = collection_with(&[("a.yml", "slow")]);
    let mut state = state_with(collection);
    let _ = update(&mut state, Action::Run);
    let cancel = state.run.as_ref().unwrap().cancel.clone();
    let quit = update(&mut state, Action::Quit).effects;
    assert!(cancel.is_cancelled());
    assert_eq!(quit, vec![Effect::Quit]);
}

#[test]
fn the_run_keys_are_bound_to_their_actions() {
    let (_dir, collection) = collection_with(&[("a.yml", "fast")]);
    let state = state_with(collection);
    let action = |code, modifiers| action_for(&Input::Key(code, modifiers), &state);
    assert!(matches!(
        action(KeyCode::F(5), KeyModifiers::NONE),
        Some(Action::Send)
    ));
    assert!(matches!(
        action(KeyCode::F(6), KeyModifiers::NONE),
        Some(Action::Run)
    ));
    assert!(matches!(
        action(KeyCode::Char('c'), KeyModifiers::CONTROL),
        Some(Action::CancelRun)
    ));
}
