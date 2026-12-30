//! Frames of the event loop: no frame without a change, one frame for many waiting events, and
//! the animation only during an operation (SC-013, FR-092). The clock is paused.

mod support;

use std::time::Duration;

use apiman_tui::app::AppState;
use apiman_tui::input::Input;
use apiman_tui::preferences::Preferences;
use crossterm::event::{KeyCode, KeyModifiers};
use support::{Screen, Silent};
use tokio::sync::mpsc;

fn paused_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap()
}

/// Runs the loop with no input for the given time and returns the frame count.
fn idle_frames(busy: bool, seconds: u64) -> usize {
    let mut state = AppState::new(Preferences::default());
    state.busy = busy;
    let mut screen = Screen::new(80, 24, state);
    let (_sender, mut tasks) = mpsc::unbounded_channel();
    let runtime = paused_runtime();
    runtime.block_on(async {
        let _ = tokio::time::timeout(
            Duration::from_secs(seconds),
            screen.run_with(Silent, &mut tasks, std::future::pending()),
        )
        .await;
    });
    screen.frames.get()
}

#[test]
fn no_frame_is_drawn_for_ten_seconds_without_an_event() {
    // Only the first frame is drawn, before the first wait.
    assert_eq!(idle_frames(false, 10), 1);
}

#[test]
fn an_operation_draws_frames_on_the_animation_timer() {
    // The animation ticks every 100 milliseconds, so ten seconds give about a hundred frames.
    let frames = idle_frames(true, 10);
    assert!(frames > 50, "{frames}");
}

#[test]
fn many_waiting_events_give_one_frame() {
    let mut screen = Screen::blank(80, 24);
    let inputs = vec![
        Input::Key(KeyCode::Tab, KeyModifiers::NONE),
        Input::Key(KeyCode::Tab, KeyModifiers::NONE),
        Input::Key(KeyCode::Tab, KeyModifiers::NONE),
    ];
    let before = screen.frames.get();
    screen.drive(inputs);
    // The first frame, and one frame for all three changes.
    assert_eq!(screen.frames.get() - before, 2);
}

/// The text of the first frame of a tree with the given number of requests.
fn first_frame_of_tree(count: usize) -> (tempfile::TempDir, String) {
    use apiman_core::collection::{Collection, PathAccess};
    use apiman_tui::app::Workspace;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("opencollection.yml"), "info:\n  name: T\n").unwrap();
    for index in 0..count {
        let request = format!("info:\n  name: R{index}\n");
        std::fs::write(dir.path().join(format!("req-{index:04}.yml")), request).unwrap();
    }
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.workspace = Some(Workspace::new(std::sync::Arc::new(collection), None));
    let mut screen = Screen::new(80, 24, state);
    screen.drive(Vec::new());
    (dir, screen.text())
}

#[test]
fn the_visible_rows_draw_the_same_for_fifty_and_five_thousand_rows() {
    let (_small, small) = first_frame_of_tree(50);
    let (_large, large) = first_frame_of_tree(5000);
    assert!(small.contains("R0"), "{small}");
    assert_eq!(small, large, "the frames differ for the same visible rows");
}
