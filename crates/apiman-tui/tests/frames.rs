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

/// The bytes that one full frame sends to a terminal, with a response of some KiB on the screen.
fn frame_bytes(mode: &str) -> usize {
    use apiman_core::i18n::I18nCatalog;
    use apiman_tui::render::layout::LayoutCache;
    use apiman_tui::render::theme::Theme;
    use ratatui::backend::CrosstermBackend;
    use ratatui::layout::Rect;
    use ratatui::{Terminal, TerminalOptions, Viewport};
    let (_dir, state) = support::places::requests(&[("a.yml", mode)]);
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.key(KeyCode::F(6));
        user.sees("xxxx").await;
        user.sees("The run passed.").await;
        user.settle().await;
    });
    let mut bytes = Vec::new();
    let options = TerminalOptions {
        viewport: Viewport::Fixed(Rect::new(0, 0, 120, 34)),
    };
    let backend = CrosstermBackend::new(&mut bytes);
    let mut terminal = Terminal::with_options(backend, options).unwrap();
    let (catalog, theme) = (I18nCatalog::english(), Theme::new(true, true));
    let mut cache = LayoutCache::default();
    terminal
        .draw(|frame| apiman_tui::render::draw(frame, &screen.state, &catalog, &theme, &mut cache))
        .unwrap();
    drop(terminal);
    bytes.len()
}

#[test]
fn a_large_response_makes_no_larger_frame() {
    let (small, large) = (frame_bytes("size-100"), frame_bytes("size-9000"));
    assert!(small > 1000, "{small}");
    // Only the text of the size differs, such as `100.0 KiB` and `8.8 MiB`.
    assert!(small.abs_diff(large) < 32, "{small} and {large}");
}

/// The longest time from a key to its frame. Each key changes the panel with the focus.
async fn longest_reaction(user: &support::User) -> Duration {
    let mut longest = Duration::ZERO;
    for _ in 0..10 {
        let before = user.text();
        let started = std::time::Instant::now();
        user.key(KeyCode::Tab);
        while user.text() == before {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        longest = longest.max(started.elapsed());
    }
    longest
}

const LIMIT: Duration = Duration::from_millis(100);

#[test]
#[ignore = "timing test: run with --release and --ignored on a quiet machine"]
fn a_key_is_fast_during_a_run_and_during_a_search() {
    let (_dir, state) = support::places::requests(&[("a.yml", "size-204800"), ("b.yml", "slow")]);
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.key(KeyCode::F(6));
        user.sees("Run: 1 of 2").await;
        assert!(longest_reaction(&user).await < LIMIT);
        user.ctrl('c');
        user.sees("The run was cancelled").await;
        while !user.text().contains("╔ Response") {
            user.key(KeyCode::Tab);
            user.settle().await;
        }
        user.key(KeyCode::Up);
        user.key(KeyCode::Enter);
        user.sees("xxxx").await;
        user.typed("/not there");
        user.key(KeyCode::Enter);
        assert!(longest_reaction(&user).await < LIMIT);
    });
}

#[cfg(unix)]
#[test]
#[ignore = "timing test: run with --release and --ignored on a quiet machine"]
fn a_key_is_fast_during_a_git_action() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, state) = support::places::requests(&[("a.yml", "fast")]);
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(status.success());
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Test"]);
    git(&["config", "user.email", "test@example.invalid"]);
    let hook = dir.path().join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nexec sleep 20\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&["add", "-A"]);
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.ctrl('g');
        user.sees("Staged").await;
        user.typed("c");
        user.typed("slow");
        user.key(KeyCode::F(10));
        user.sees("Running commit...").await;
        assert!(longest_reaction(&user).await < LIMIT);
    });
}

/// The longest time from a click on a panel to its frame.
async fn longest_click(user: &support::User) -> Duration {
    let mut longest = Duration::ZERO;
    for _ in 0..5 {
        for (panel, shown) in [("Collection", "╔ Collection"), ("Response", "╔ Response")] {
            let started = std::time::Instant::now();
            user.click(panel);
            while !user.text().contains(shown) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            longest = longest.max(started.elapsed());
        }
    }
    longest
}

/// The actions of feature 006 never stop the input (SC-010). The memory is read during the test,
/// because the test is longer than the interval of its timer.
#[test]
#[ignore = "timing test: run with --release and --ignored on a quiet machine"]
fn a_key_and_a_click_are_fast_during_a_token_call_and_a_sign_in() {
    use support::identity::{self, collection, request, section};
    let code = ["callbackUrl: https://app.test/callback"];
    let dir = collection(&[
        (
            "a.yml",
            &request("a", &section(2, "client_credentials", &[])),
        ),
        (
            "b.yml",
            &request("b", &section(2, "authorization_code", &code)),
        ),
    ]);
    let (state, identity) = identity::state(dir.path());
    let mut screen = Screen::new(120, 40, state);
    screen.memory.values = (1..1000).map(|count| Some(count * 1024 * 1024)).collect();
    screen.live(async |user| {
        user.click("• a");
        user.sees("Address").await;
        user.click("Access");
        user.sees("No token").await;
        identity.hang();
        user.typed("t");
        user.sees("Getting the token.").await;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_millis(2500) {
            assert!(longest_reaction(&user).await < LIMIT);
            assert!(longest_click(&user).await < LIMIT);
        }
        user.sees("MEM 2 MB").await;
        user.ctrl('c');
        user.sees("The sign-in was cancelled.").await;
        user.click("• b");
        user.sees("╔ b").await;
        user.click("Access");
        user.sees("No token").await;
        user.click("Get token");
        user.sees("╔ Sign in").await;
        for letter in ["x", "y", "z"] {
            let before = user.text();
            let started = std::time::Instant::now();
            user.typed(letter);
            while user.text() == before {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            assert!(started.elapsed() < LIMIT);
        }
        let started = std::time::Instant::now();
        user.click("Cancel");
        user.loses("╔ Sign in").await;
        assert!(started.elapsed() < LIMIT);
    });
}
