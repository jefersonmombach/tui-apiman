//! The memory indicator of the status bar, and the way to the help in each window size (feature
//! 006, User Story 6, SC-011 to SC-013, FR-071 to FR-081).

mod support;

use std::time::Duration;

use apiman_core::i18n::I18nCatalog;
use apiman_engine::report::Message;
use apiman_tui::app::{AppState, Overlay};
use apiman_tui::log::Level;
use apiman_tui::memory::{MemoryIndicator, MemoryReader, System};
use apiman_tui::preferences::Preferences;
use apiman_tui::render::status_bar;
use apiman_tui::render::theme::Theme;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use support::{Screen, Silent, places};
use tokio::sync::mpsc;

const MEGABYTE: u64 = 1024 * 1024;

/// Draws the workspace, and returns the last frame with its regions.
fn shown(width: u16, height: u16, state: AppState, color: bool) -> Screen {
    let mut screen = Screen::new(width, height, state);
    screen.theme = Theme::new(color, true);
    screen.memory.values = [Some(1234 * MEGABYTE)].into();
    screen.drive(Vec::new());
    screen
}

/// SC-012: each width from 20 to 200 columns, with and without color, with a warning, and with a
/// long message.
#[test]
fn the_help_is_visible_and_the_indicator_is_complete_in_each_width() {
    for color in [true, false] {
        for busy in [false, true] {
            for width in 20..=200 {
                let (_dir, mut state) = places::state();
                if busy {
                    state.tls_check_off = true;
                    let detail = "a long message ".repeat(20);
                    let message = Message::new("tui.error.terminal", vec![("detail", detail)]);
                    state.set_status(Level::Error, message);
                }
                let mut screen = shown(width, 24, state, color);
                let text = screen.text();
                let rows: Vec<&str> = text.lines().collect();
                assert!(rows[22].ends_with(" F1  Help "), "{width}:\n{text}");
                let bar = rows[23];
                // Each digit and the unit are present, or no part of the indicator.
                let complete = bar.ends_with(" MEM 1234 MB ") || bar.ends_with(" 1234 MB ");
                let absent = !bar.contains("MEM") && !bar.contains("1234");
                assert!(complete || absent, "{width}: {bar}");
                assert!(complete || (busy && width >= 60), "{width}: {bar}");
                if !color && complete && width >= 60 {
                    let sign = bar.contains("| MEM 1234 MB") || bar.contains("| 1234 MB");
                    assert!(sign, "{width}: {bar}");
                }
                // A click on the hint opens the help, also in a small window.
                screen.live(async |user| {
                    user.sees("F1  Help").await;
                    user.click("F1  Help");
                    user.sees("╔ Help").await;
                });
                assert_eq!(screen.state.overlay, Some(Overlay::Help));
            }
        }
    }
}

/// FR-072: the indicator has no click target, and the area of the help does not depend on it.
#[test]
fn the_indicator_changes_no_click_target() {
    let (_dir, state) = places::state();
    let with = shown(100, 24, state, true);
    let (_dir, state) = places::state();
    let mut without = Screen::new(100, 24, state);
    without.drive(Vec::new());
    assert!(!without.text().contains("MEM"));
    assert_eq!(with.cache.regions, without.cache.regions);
}

/// Runs the loop with scripted values, one each 2 seconds, and returns the number of frames.
fn frames(values: &[u64], seconds: u64) -> (usize, Screen) {
    let mut screen = Screen::blank(80, 24);
    screen.memory.values = values.iter().copied().map(Some).collect();
    let (_sender, mut tasks) = mpsc::unbounded_channel();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    runtime.block_on(async {
        let run = screen.run_with(Silent, &mut tasks, std::future::pending());
        let _ = tokio::time::timeout(Duration::from_secs(seconds), run).await;
    });
    (screen.frames.get(), screen)
}

/// SC-011 and SC-013.
#[test]
fn only_a_different_number_draws_a_frame() {
    let same: Vec<u64> = (0..30).map(|count| 12 * MEGABYTE + count * 1000).collect();
    let (count, screen) = frames(&same, 59);
    assert_eq!(count, 1);
    assert!(screen.text().contains("MEM 12 MB"));
    // One read at the start, and one each 2 seconds.
    assert_eq!(screen.memory.reads.get(), 30);

    // The new number is on the screen in less than 3 seconds.
    let (count, screen) = frames(&[12 * MEGABYTE, 40 * MEGABYTE], 3);
    assert_eq!(count, 2);
    assert!(screen.text().contains("MEM 40 MB"));
}

/// FR-077: the draw of the prepared texts allocates nothing.
#[test]
fn the_draw_of_the_indicator_allocates_no_memory() {
    let mut state = AppState::new(Preferences::default());
    state.memory = MemoryIndicator::default();
    state
        .memory
        .set(Some(12 * MEGABYTE), &I18nCatalog::english());
    for color in [true, false] {
        let theme = Theme::new(color, true);
        let mut terminal = Terminal::new(TestBackend::new(80, 1)).unwrap();
        let mut count = None;
        terminal
            .draw(|frame| {
                let area = Rect::new(0, 0, 80, 1);
                let draw = || status_bar::draw_small(frame, area, &state, &theme);
                count = Some(support::allocations(draw).1);
            })
            .unwrap();
        assert_eq!(count, Some(0));
        let text = support::buffer_text(terminal.backend().buffer());
        assert!(text.ends_with(" MEM 12 MB "), "{text}");
    }
}

#[test]
fn the_reader_of_the_system_gives_a_value() {
    let value = System.resident_bytes();
    let known = cfg!(any(target_os = "linux", target_os = "macos", windows));
    assert_eq!(value.is_some(), known);
}

/// SC-011: the value is near the value of a different source of the system.
#[cfg(target_os = "linux")]
#[test]
fn the_value_is_near_the_one_of_the_operating_system() {
    // A larger process makes the small differences between two reads unimportant.
    let block = vec![1_u8; 64 * MEGABYTE as usize];
    std::hint::black_box(&block);
    let near = || {
        let value = System.resident_bytes().unwrap();
        let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
        let line = text.lines().find_map(|line| line.strip_prefix("Rss:"));
        let number = line.unwrap().trim().strip_suffix(" kB").unwrap();
        let other = number.parse::<u64>().unwrap() * 1024;
        value.abs_diff(other) * 20 <= other
    };
    // The other tests of this process change the value between the two reads.
    assert!((0..5).any(|_| near()));
}
