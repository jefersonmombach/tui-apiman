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

/// The allocations that one frame makes, for a tree of the given number of requests. The first frame
/// fills the caches, so the second one is measured.
fn allocations_of_one_frame(count: usize) -> u64 {
    use apiman_core::collection::{Collection, PathAccess};
    use apiman_core::i18n::I18nCatalog;
    use apiman_tui::app::Workspace;
    use apiman_tui::render::layout::LayoutCache;
    use apiman_tui::render::theme::Theme;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("opencollection.yml"), "info:\n  name: T\n").unwrap();
    for index in 0..count {
        let request = format!("info:\n  name: R{index}\n");
        std::fs::write(dir.path().join(format!("req-{index:04}.yml")), request).unwrap();
    }
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.workspace = Some(Workspace::new(std::sync::Arc::new(collection), None));
    let catalog = I18nCatalog::english();
    let theme = Theme::new(false, true);
    let mut cache = LayoutCache::default();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let draw = |terminal: &mut Terminal<TestBackend>, cache: &mut LayoutCache| {
        terminal
            .draw(|frame| apiman_tui::render::draw(frame, &state, &catalog, &theme, cache))
            .unwrap();
    };
    draw(&mut terminal, &mut cache);
    let ((), count) = support::allocations(|| draw(&mut terminal, &mut cache));
    count
}

#[test]
fn the_visible_rows_make_the_same_allocations_for_fifty_and_five_thousand_rows() {
    let small = allocations_of_one_frame(50);
    let large = allocations_of_one_frame(5000);
    // A zero would make the equality trivial, so the counter must have seen the frame.
    assert!(small > 0, "the counter saw no allocation");
    assert_eq!(
        small, large,
        "the frames make different allocations for the same visible rows"
    );
}

#[test]
fn the_counter_counts_the_allocations_of_its_own_thread_only() {
    // One box is one allocation on this thread.
    let ((), own) = support::allocations(|| {
        std::hint::black_box(Box::new(1u8));
    });
    assert_eq!(own, 1);
    // A second thread makes a thousand allocations, and this thread's count stays small.
    let ((), other) = support::allocations(|| {
        std::thread::spawn(|| {
            let boxes: Vec<Box<u32>> = (0..1000u32).map(Box::new).collect();
            std::hint::black_box(boxes);
        })
        .join()
        .unwrap();
    });
    assert!(other < 100, "the other thread was counted: {other}");
}
