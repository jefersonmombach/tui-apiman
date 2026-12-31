//! The response viewer on bodies of several shapes (US3, FR-024, FR-025, FR-075). The bodies are
//! written in RAM or to a file the way the store writes them.

mod support;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use apiman_core::redact::Redactor;
use apiman_core::response::{ResponseBody, ResponseBodyWriter};
use apiman_tui::app::response_view::{BodyKind, BodyMode, Source};
use apiman_tui::tasks::viewer::{LoadJob, Loaded, Seek, load};
use apiman_tui::viewer::index::{MAX_ROW_BYTES, RowIndex};
use apiman_tui::viewer::search::search;
use apiman_tui::viewer::window::read_window;
use crossterm::event::KeyCode;
use support::Screen;
use support::places::requests;

fn body(bytes: &[u8], ram_limit: u64) -> ResponseBody {
    let mut writer = ResponseBodyWriter::new(ram_limit, None);
    writer.write_chunk(bytes).unwrap();
    writer.finish().unwrap()
}

fn redactor() -> Redactor {
    Redactor::new(Vec::<&str>::new(), Vec::<&str>::new(), Vec::<&str>::new())
}

fn job(stored: ResponseBody, mode: BodyMode, first: u64) -> LoadJob {
    LoadJob {
        generation: 1,
        stored: Arc::new(stored),
        redactor: Arc::new(redactor()),
        mode,
        raw_source: None,
        formatted_source: None,
        formatted_tried: false,
        first,
        seek: None,
    }
}

#[test]
fn an_empty_body_has_no_rows_and_says_it_is_empty() {
    let loaded = load(job(body(b"", 1024), BodyMode::Raw, 0)).unwrap();
    assert_eq!(loaded.kind, BodyKind::Empty);
    assert!(loaded.window.is_empty());
}

#[test]
fn a_binary_body_is_detected_by_a_zero_byte_and_by_invalid_utf8() {
    let zero = load(job(body(&[b'a', 0, b'b'], 1024), BodyMode::Raw, 0)).unwrap();
    assert_eq!(zero.kind, BodyKind::Binary);
    let invalid = load(job(body(&[0xff, 0xfe, b'a'], 1024), BodyMode::Raw, 0)).unwrap();
    assert_eq!(invalid.kind, BodyKind::Binary);
    assert!(invalid.window.is_empty());
}

#[test]
fn a_very_long_line_is_cut_to_the_row_limit() {
    let long = vec![b'x'; MAX_ROW_BYTES * 2];
    let loaded = load(job(body(&long, 1024 * 1024), BodyMode::Raw, 0)).unwrap();
    assert_eq!(loaded.kind, BodyKind::Text);
    let first = &loaded.window[0];
    assert_eq!(first.number, 0);
    assert!(
        first.text.len() <= MAX_ROW_BYTES + 16,
        "{}",
        first.text.len()
    );
    assert!(first.text.contains('x'));
}

#[test]
fn a_body_on_disk_reads_its_last_rows_and_then_ends() {
    // Eighty rows of about 4 KiB each, with a RAM limit of 1 KiB, so the body is on disk.
    let mut text = String::new();
    for row in 0..80 {
        text.push_str(&format!("row {row:03} {}\n", "y".repeat(4000)));
    }
    let on_disk = body(text.as_bytes(), 1024);
    assert!(on_disk.is_on_disk());
    let loaded = load(job(on_disk, BodyMode::Raw, 77)).unwrap();
    assert_eq!(loaded.first, 77);
    assert_eq!(loaded.window.len(), 3, "rows 77 to 79 are left");
    assert!(loaded.window_end);
    assert!(loaded.window[2].text.starts_with("row 079"));
}

#[test]
fn a_window_past_the_end_is_empty_and_marks_the_end() {
    let loaded = load(job(body(b"one\ntwo\n", 1024), BodyMode::Raw, 50)).unwrap();
    assert!(loaded.window.is_empty());
    assert!(loaded.window_end);
}

#[test]
fn a_json_body_gives_a_formatted_source_with_more_rows() {
    let loaded = load(job(
        body(br#"{"a":1,"b":[2,3]}"#, 1024),
        BodyMode::Formatted,
        0,
    ))
    .unwrap();
    assert_eq!(loaded.mode, BodyMode::Formatted);
    let formatted: &Source = loaded.formatted.as_ref().expect("the formatted source");
    assert!(formatted.stored.len() > 17);
    assert!(loaded.window.len() > 1, "{:?}", loaded.window);
}

#[test]
fn a_formatted_view_of_a_text_that_is_not_json_falls_back_to_the_raw_view() {
    let loaded = load(job(body(b"plain words", 1024), BodyMode::Formatted, 0)).unwrap();
    assert_eq!(loaded.mode, BodyMode::Raw);
    assert_eq!(loaded.window[0].text, "plain words");
}

#[test]
fn search_is_case_insensitive_and_gives_every_offset() {
    let stored = body(b"alpha beta\ngamma alpha\nalpha", 1024);
    let cancel = AtomicBool::new(false);
    let found = search(&stored, "ALPHA", &redactor(), &cancel, |_| {})
        .unwrap()
        .expect("the search is not cancelled");
    assert_eq!(found.positions, vec![0, 17, 23]);
    assert_eq!(found.total, 3);
}

#[test]
fn a_window_starting_in_the_middle_reads_that_row() {
    let stored = body(b"aa\nbb\ncc\n", 1024);
    let mut index = RowIndex::default();
    let window = read_window(&stored, &mut index, &redactor(), 2, 5).unwrap();
    assert_eq!(window.len(), 1);
    assert_eq!(window[0].number, 2);
    assert_eq!(window[0].text, "cc");
}

/// A body of some MiB in a file, with rows of 100 bytes.
fn on_disk(mib: usize) -> (tempfile::TempDir, ResponseBody) {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = ResponseBodyWriter::new(1024, Some(dir.path()));
    let mut row = vec![b'x'; 99];
    row.push(b'\n');
    let chunk = row.repeat(10_486);
    for _ in 0..mib {
        writer.write_chunk(&chunk).unwrap();
    }
    writer.write_chunk(b"the last row").unwrap();
    (dir, writer.finish().unwrap())
}

/// Loads the last rows, as the key End does.
fn load_end(stored: &Arc<ResponseBody>) -> Loaded {
    load(LoadJob {
        stored: Arc::clone(stored),
        seek: Some(Seek::End(20)),
        ..job(body(b"", 1), BodyMode::Raw, 0)
    })
    .unwrap()
}

#[test]
fn the_ram_of_the_viewer_does_not_grow_with_the_body() {
    let peak = |mib| {
        let (_dir, stored) = on_disk(mib);
        let stored = Arc::new(stored);
        let measured = allocation_counter::measure(|| {
            let loaded = load_end(&stored);
            assert_eq!(loaded.window.last().unwrap().text, "the last row");
            let cancel = AtomicBool::new(false);
            let found = search(&stored, "the last", &redactor(), &cancel, |_| {});
            assert_eq!(found.unwrap().unwrap().total, 1);
        });
        measured.bytes_max
    };
    let (small, large) = (peak(20), peak(200));
    assert!(large < small + 10 * 1024 * 1024, "{small} and {large}");
}

#[test]
#[ignore = "timing test: run with --release and --ignored on a quiet machine"]
fn one_scroll_step_in_a_large_body_is_fast() {
    let (_dir, stored) = on_disk(200);
    let stored = Arc::new(stored);
    let loaded = load_end(&stored);
    let limit = std::time::Duration::from_millis(100);
    let last = loaded.top.unwrap();
    for first in [0, last / 2, last] {
        let started = std::time::Instant::now();
        load(LoadJob {
            raw_source: Some(loaded.raw.clone()),
            ..job(body(b"", 1), BodyMode::Raw, first)
        })
        .unwrap();
        assert!(
            started.elapsed() < limit,
            "{first}: {:?}",
            started.elapsed()
        );
    }
}

/// The number of files in a directory of a live test.
fn files(dir: &tempfile::TempDir) -> usize {
    std::fs::read_dir(dir.path()).unwrap().count()
}

#[test]
fn the_keys_scroll_search_and_change_the_view_and_no_file_stays() {
    let (_dir, mut state) = requests(&[("a.yml", "size-300"), ("b.yml", "json")]);
    let tmp = tempfile::tempdir().unwrap();
    state.options.temp_dir = Some(tmp.path().to_path_buf());
    state.options.ram_limit = 1024;
    state.preferences.ram_limit = 1024;
    let mut screen = Screen::new(100, 30, state);
    screen.live(async |user| {
        user.key(KeyCode::Enter);
        user.sees("╔ Fake").await;
        user.key(KeyCode::F(5));
        user.sees("xxxxxxxx").await;
        assert_eq!(files(&tmp), 1);
        user.key(KeyCode::Tab);
        user.key(KeyCode::End);
        user.settle().await;
        user.key(KeyCode::Up);
        user.key(KeyCode::Home);
        user.typed("/xxx");
        user.key(KeyCode::Enter);
        user.sees("1 of").await;
        user.typed("n");
        user.sees("2 of").await;
        user.typed("N");
        user.sees("1 of").await;

        // The next run deletes the file of the first one.
        user.key(KeyCode::Tab);
        user.key(KeyCode::Down);
        user.key(KeyCode::Enter);
        user.settle().await;
        user.key(KeyCode::F(5));
        user.sees(r#"{"b":[2,3],"a":1}"#).await;
        assert_eq!(files(&tmp), 0);
        user.key(KeyCode::Tab);
        user.typed("v");
        user.sees(r#""a": 1"#).await;
        user.typed("v");
        user.sees(r#"{"b":[2,3],"a":1}"#).await;

        // The exit deletes the file too.
        user.key(KeyCode::Tab);
        user.key(KeyCode::Up);
        user.key(KeyCode::F(6));
        user.sees("The run passed.").await;
        user.ctrl('q');
    });
    screen.state.results = None;
    assert_eq!(files(&tmp), 0);
}

/// A row that is wider than the area: right and left move it, and a match is brought into view.
#[test]
fn a_wide_row_moves_and_a_match_far_to_the_right_is_shown() {
    let (_dir, mut state) = requests(&[("a.yml", "wide")]);
    state.view.response_width = 0;
    let mut screen = Screen::new(100, 30, state);
    screen.live(async |user| {
        user.key(KeyCode::Enter);
        user.sees("╔ Fake").await;
        user.key(KeyCode::F(5));
        user.sees("1 start").await;
        user.key(KeyCode::Tab);
        user.typed("/needle");
        user.key(KeyCode::Enter);
        user.sees("needle-at-the-end").await;
        user.loses("1 start").await;
        user.typed("g");
        user.sees("1 start").await;
        user.key(KeyCode::Right);
        user.loses("1 start").await;
        user.key(KeyCode::Left);
        user.sees("1 start").await;
        // The first tab has no wide text, so the keys change the tab again.
        user.typed("[");
        user.key(KeyCode::Right);
        user.sees("1 start").await;
        user.ctrl('q');
    });
}

#[cfg(unix)]
#[test]
fn a_directory_that_refuses_files_gives_a_translated_error() {
    let (_dir, mut state) = requests(&[("a.yml", "size-8")]);
    let tmp = tempfile::tempdir().unwrap();
    // The path of the directory is a file, so no body can be written in it.
    let refused = tmp.path().join("file");
    std::fs::write(&refused, "x").unwrap();
    state.options.temp_dir = Some(refused);
    state.options.ram_limit = 1024;
    state.preferences.ram_limit = 1024;
    let mut screen = Screen::new(120, 30, state);
    screen.live(async |user| {
        user.key(KeyCode::F(6));
        user.sees("Cannot access").await;
        user.sees("The run finished with failures.").await;
    });
}
