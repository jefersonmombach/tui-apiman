//! Search in a response body (R8, FR-024, FR-076).
//!
//! The body is read in chunks. Each chunk reads a margin on both sides, so a match on the edge of a
//! chunk is found once, and a secret next to the match is seen whole. The search ignores the case of
//! ASCII letters. A match inside masked text is not counted. The search checks the cancel flag after
//! each chunk, and it reports the progress after each chunk.

use std::sync::atomic::{AtomicBool, Ordering};

use apiman_core::error::CoreError;
use apiman_core::redact::Redactor;
use apiman_core::response::ResponseBody;

/// The most match positions that are kept. Other matches are only counted.
pub const MAX_POSITIONS: usize = 10_000;
/// The bytes of one chunk, without the margins.
pub const CHUNK_BYTES: usize = 256 * 1024;

/// The matches of one search.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Found {
    /// The byte offsets of the first matches, in order, at most `MAX_POSITIONS`.
    pub positions: Vec<u64>,
    /// The number of matches, kept or not.
    pub total: u64,
}

/// Searches the stored bytes. It gives `None` when the cancel flag is set, and it calls `progress` with the
/// number of bytes searched after each chunk.
pub fn search(
    stored: &ResponseBody,
    needle: &str,
    redactor: &Redactor,
    cancel: &AtomicBool,
    progress: impl FnMut(u64),
) -> Result<Option<Found>, CoreError> {
    search_in_chunks(stored, needle, redactor, CHUNK_BYTES, cancel, progress)
}

/// The same search with a chunk size of the caller's choice.
pub fn search_in_chunks(
    stored: &ResponseBody,
    needle: &str,
    redactor: &Redactor,
    chunk: usize,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<Option<Found>, CoreError> {
    let mut found = Found::default();
    let needle = needle.as_bytes().to_ascii_lowercase();
    let chunk = chunk.max(1) as u64;
    let len = stored.len();
    if needle.is_empty() {
        return Ok(Some(found));
    }
    // The margin holds the longest match and the longest secret, so both are seen whole.
    let margin = (redactor.longest_pattern().max(needle.len())) as u64;
    let mut owned = 0u64;
    while owned < len {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let owned_end = (owned + chunk).min(len);
        let read_from = owned.saturating_sub(margin);
        let read_to = (owned_end + margin).min(len);
        let mut window = vec![0u8; (read_to - read_from) as usize];
        let read = stored.read_at(read_from, &mut window)?;
        window.truncate(read);
        let mut spans = Vec::new();
        redactor.spans(&window, &mut spans);
        let lowered = window.to_ascii_lowercase();
        // Only the matches that start in this chunk are counted here.
        let first = (owned - read_from) as usize;
        let last = ((owned_end - read_from) as usize).min(lowered.len());
        for (offset, byte) in lowered[first..last].iter().enumerate() {
            if *byte != needle[0] {
                continue;
            }
            let start = first + offset;
            let end = start + needle.len();
            if end > lowered.len() {
                break;
            }
            if lowered[start..end] == needle[..] && !masked(&spans, start, end) {
                found.total += 1;
                if found.positions.len() < MAX_POSITIONS {
                    found.positions.push(read_from + start as u64);
                }
            }
        }
        progress(owned_end);
        owned = owned_end;
    }
    Ok(Some(found))
}

fn masked(spans: &[std::ops::Range<usize>], start: usize, end: usize) -> bool {
    spans
        .iter()
        .any(|span| span.start < end && start < span.end)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use apiman_core::response::{DEFAULT_RAM_LIMIT, ResponseBodyWriter};

    use super::*;

    fn stored(bytes: &[u8]) -> ResponseBody {
        let mut writer = ResponseBodyWriter::new(DEFAULT_RAM_LIMIT, None);
        writer.write_chunk(bytes).unwrap();
        writer.finish().unwrap()
    }

    fn plain() -> Redactor {
        Redactor::new(Vec::<&str>::new(), Vec::<&str>::new(), Vec::<&str>::new())
    }

    fn run(stored: &ResponseBody, needle: &str, redactor: &Redactor, chunk: usize) -> Found {
        let cancel = AtomicBool::new(false);
        search_in_chunks(stored, needle, redactor, chunk, &cancel, |_| {})
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_match_on_a_chunk_edge_is_found_once() {
        let body = stored(b"abcdefghij");
        // With a chunk of 4 bytes, the match "ef" starts on the edge between two chunks.
        let found = run(&body, "ef", &plain(), 4);
        assert_eq!(found.positions, vec![4]);
        assert_eq!(found.total, 1);
        // Every chunk size gives the same result.
        for chunk in 1..12 {
            assert_eq!(
                run(&body, "cde", &plain(), chunk).positions,
                vec![2],
                "chunk {chunk}"
            );
        }
    }

    #[test]
    fn the_case_of_ascii_letters_is_ignored_but_not_the_other_bytes() {
        let body = stored("Hello HELLO hello é É".as_bytes());
        let found = run(&body, "hello", &plain(), 5);
        assert_eq!(found.positions, vec![0, 6, 12]);
        assert_eq!(run(&body, "é", &plain(), 5).total, 1);
    }

    #[test]
    fn a_match_inside_masked_text_is_not_counted() {
        let body = stored(b"a s3cretvalue b s3cretvalue");
        let redactor = Redactor::new(Vec::<&str>::new(), ["s3cretvalue"], Vec::<&str>::new());
        // Without the mask, the part "cretvalue" is found twice.
        assert_eq!(run(&body, "cretvalue", &plain(), 8).total, 2);
        let found = run(&body, "cretvalue", &redactor, 8);
        assert_eq!(found.total, 0);
        assert!(found.positions.is_empty());
    }

    #[test]
    fn positions_are_capped_and_the_total_is_kept() {
        let body = stored("ab".repeat(MAX_POSITIONS + 500).as_bytes());
        let found = run(&body, "ab", &plain(), CHUNK_BYTES);
        assert_eq!(found.total, (MAX_POSITIONS + 500) as u64);
        assert_eq!(found.positions.len(), MAX_POSITIONS);
        assert_eq!(found.positions[1], 2);
    }

    #[test]
    fn an_empty_needle_finds_nothing() {
        assert_eq!(run(&stored(b"abc"), "", &plain(), 2), Found::default());
    }

    #[test]
    fn a_cancel_gives_no_result_and_stops_before_the_next_chunk() {
        let body = stored(&[b'a'; 100]);
        let cancel = AtomicBool::new(false);
        let chunks = Cell::new(0);
        let result = search_in_chunks(&body, "a", &plain(), 10, &cancel, |_| {
            chunks.set(chunks.get() + 1);
            cancel.store(true, Ordering::Relaxed);
        })
        .unwrap();
        assert_eq!(result, None);
        assert_eq!(chunks.get(), 1);
    }

    #[test]
    fn progress_reports_every_chunk_up_to_the_end() {
        let body = stored(&[b'a'; 25]);
        let cancel = AtomicBool::new(false);
        let mut reports = Vec::new();
        search_in_chunks(&body, "a", &plain(), 10, &cancel, |done| reports.push(done)).unwrap();
        assert_eq!(reports, vec![10, 20, 25]);
    }
}
