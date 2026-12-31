//! The response viewer on bodies of several shapes (US3, FR-024, FR-025, FR-075). The bodies are
//! written in RAM or to a file the way the store writes them.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use apiman_core::redact::Redactor;
use apiman_core::response::{ResponseBody, ResponseBodyWriter};
use apiman_tui::app::response_view::{BodyKind, BodyMode, Source};
use apiman_tui::tasks::viewer::{LoadJob, load};
use apiman_tui::viewer::index::{MAX_ROW_BYTES, RowIndex};
use apiman_tui::viewer::search::search;
use apiman_tui::viewer::window::read_window;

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
