//! Rows of a response body and the row index (R8).
//!
//! A row ends at a line end, or after 16 KiB, cut at a UTF-8 boundary. The index stores the offset
//! of every 256th row, so a window can start near any row without reading the whole body again.

use apiman_core::error::CoreError;
use apiman_core::response::ResponseBody;

/// The most bytes in one row, before the cut.
pub const MAX_ROW_BYTES: usize = 16 * 1024;
/// The distance between two stored offsets, in rows.
pub const INDEX_EVERY: u64 = 256;

/// One row: the bytes `start..end` of the stored bytes. The line end is not part of the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub start: u64,
    pub end: u64,
}

/// Finds the row that begins at `start`. It returns the row and the offset of the next row. The
/// row is empty only when `start` is at the end of the stored bytes.
pub fn next_row(stored: &ResponseBody, start: u64) -> Result<(Row, u64), CoreError> {
    let mut buffer = vec![0u8; ROW_WINDOW];
    let read = stored.read_at(start, &mut buffer)?;
    Ok(row_in(&buffer[..read], start))
}

/// The bytes that decide where a row ends: the longest row, and a line end after it.
const ROW_WINDOW: usize = MAX_ROW_BYTES + 2;
/// The bytes that a scan reads at one time.
const SCAN_BYTES: usize = 256 * 1024;

/// The first row of the window, which has `ROW_WINDOW` bytes from `start`, or fewer at the end of
/// the stored bytes.
fn row_in(window: &[u8], start: u64) -> (Row, u64) {
    let limit = MAX_ROW_BYTES;
    let scan = &window[..window.len().min(limit + 1)];
    let row = |end: usize| Row {
        start,
        end: start + end as u64,
    };
    if let Some(index) = scan.iter().position(|&byte| byte == b'\n') {
        // A carriage return before the line end is part of the line end.
        let end = if index > 0 && window[index - 1] == b'\r' {
            index - 1
        } else {
            index
        };
        return (row(end), start + index as u64 + 1);
    }
    if window.len() <= limit {
        return (row(window.len()), start + window.len() as u64);
    }
    // Move the cut back while it would split a character. If no boundary is found, cut at the limit.
    let mut cut = limit;
    while cut > 0 && is_continuation(window[cut]) {
        cut -= 1;
    }
    if cut == 0 {
        cut = limit;
    }
    (row(cut), start + cut as u64)
}

fn is_continuation(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

/// The offsets of the rows, read one time. A scan stops after a number of rows, so the first rows
/// can be shown before the rest is read.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RowIndex {
    /// The offset of row `256 * n`, for each `n`.
    anchors: Vec<u64>,
    /// The number of rows read so far.
    rows: u64,
    /// The offset where the next row begins.
    next: u64,
    complete: bool,
}

impl RowIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads up to `max_rows` more rows. The index is complete at the end of the stored bytes.
    pub fn scan(&mut self, stored: &ResponseBody, max_rows: u64) -> Result<(), CoreError> {
        let max_rows = self.rows.saturating_add(max_rows);
        self.scan_while(stored, |index| index.rows < max_rows)
    }

    /// Reads rows while the condition is true. One read supplies many rows, so a large body with
    /// short rows needs few reads.
    fn scan_while(
        &mut self,
        stored: &ResponseBody,
        wanted: impl Fn(&Self) -> bool,
    ) -> Result<(), CoreError> {
        let mut chunk = Vec::new();
        let mut chunk_start = self.next;
        while !self.complete && wanted(self) {
            if self.next >= stored.len() {
                self.complete = true;
                break;
            }
            let mut at = (self.next - chunk_start) as usize;
            let chunk_end = chunk_start + chunk.len() as u64;
            if chunk.len() < at + ROW_WINDOW && chunk_end < stored.len() {
                chunk.resize(SCAN_BYTES, 0);
                chunk_start = self.next;
                let read = stored.read_at(chunk_start, &mut chunk)?;
                chunk.truncate(read);
                at = 0;
            }
            if self.rows.is_multiple_of(INDEX_EVERY) {
                self.anchors.push(self.next);
            }
            let window = &chunk[at..chunk.len().min(at + ROW_WINDOW)];
            self.next = row_in(window, self.next).1;
            self.rows += 1;
        }
        Ok(())
    }

    /// The row that holds a byte. It reads the rows up to that byte if they are not read yet.
    pub fn row_at(&mut self, stored: &ResponseBody, offset: u64) -> Result<u64, CoreError> {
        let offset = offset.min(stored.len().saturating_sub(1));
        self.scan_while(stored, |index| index.next <= offset)?;
        let slot = self
            .anchors
            .partition_point(|anchor| *anchor <= offset)
            .saturating_sub(1);
        let mut row = slot as u64 * INDEX_EVERY;
        let mut start = self.anchors.get(slot).copied().unwrap_or(0);
        while start < stored.len() {
            let (_, next) = next_row(stored, start)?;
            if offset < next {
                break;
            }
            start = next;
            row += 1;
        }
        Ok(row)
    }

    /// The number of rows read so far.
    pub fn known_rows(&self) -> u64 {
        self.rows
    }

    /// True when every row is read.
    pub fn complete(&self) -> bool {
        self.complete
    }

    /// The number of rows. It is known only when the index is complete.
    pub fn count(&self) -> Option<u64> {
        self.complete.then_some(self.rows)
    }

    /// The nearest stored row at or before `row`, and its offset. It gives `None` when that row is
    /// not read yet.
    pub fn anchor(&self, row: u64) -> Option<(u64, u64)> {
        let slot = row / INDEX_EVERY;
        let offset = self.anchors.get(usize::try_from(slot).ok()?)?;
        Some((slot * INDEX_EVERY, *offset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apiman_core::response::{DEFAULT_RAM_LIMIT, ResponseBodyWriter};

    fn body(bytes: &[u8]) -> ResponseBody {
        let mut writer = ResponseBodyWriter::new(DEFAULT_RAM_LIMIT, None);
        writer.write_chunk(bytes).unwrap();
        writer.finish().unwrap()
    }

    fn rows_of(stored: &ResponseBody) -> Vec<(u64, u64)> {
        let mut index = RowIndex::new();
        index.scan(stored, u64::MAX).unwrap();
        assert!(index.complete());
        let mut rows = Vec::new();
        let mut start = 0;
        while start < stored.len() {
            let (row, next) = next_row(stored, start).unwrap();
            rows.push((row.start, row.end));
            start = next;
        }
        assert_eq!(index.count(), Some(rows.len() as u64));
        rows
    }

    fn text_of(stored: &ResponseBody, row: (u64, u64)) -> String {
        let mut buffer = vec![0u8; (row.1 - row.0) as usize];
        stored.read_at(row.0, &mut buffer).unwrap();
        String::from_utf8(buffer).unwrap()
    }

    #[test]
    fn lines_end_at_a_line_end_and_a_carriage_return_is_not_part_of_them() {
        let stored = body(b"one\r\ntwo\nthree");
        let rows = rows_of(&stored);
        assert_eq!(rows.len(), 3);
        assert_eq!(text_of(&stored, rows[0]), "one");
        assert_eq!(text_of(&stored, rows[1]), "two");
        assert_eq!(text_of(&stored, rows[2]), "three");
    }

    #[test]
    fn a_body_without_a_last_line_end_keeps_its_last_row() {
        let stored = body(b"alpha\nbeta");
        let rows = rows_of(&stored);
        assert_eq!(rows, vec![(0, 5), (6, 10)]);
    }

    #[test]
    fn an_empty_body_has_no_rows_and_a_line_end_alone_is_one_empty_row() {
        let empty = body(b"");
        let mut index = RowIndex::new();
        index.scan(&empty, 10).unwrap();
        assert_eq!(index.count(), Some(0));
        assert_eq!(rows_of(&body(b"\n")), vec![(0, 0)]);
    }

    #[test]
    fn a_line_above_the_limit_is_cut_every_16_kib() {
        let mut bytes = vec![b'a'; 40_000];
        bytes.push(b'\n');
        let stored = body(&bytes);
        let rows = rows_of(&stored);
        let lengths: Vec<u64> = rows.iter().map(|(start, end)| end - start).collect();
        assert_eq!(lengths, vec![16_384, 16_384, 7_232]);
    }

    #[test]
    fn a_cut_never_splits_a_utf8_character() {
        // The two-byte character starts at 16383, so the cut moves back one byte.
        let mut bytes = vec![b'a'; MAX_ROW_BYTES - 1];
        bytes.extend("é".as_bytes());
        bytes.extend(vec![b'b'; 10]);
        let stored = body(&bytes);
        let rows = rows_of(&stored);
        assert_eq!(rows[0], (0, (MAX_ROW_BYTES - 1) as u64));
        assert_eq!(text_of(&stored, rows[1]), format!("é{}", "b".repeat(10)));
    }

    #[test]
    fn a_run_of_continuation_bytes_still_makes_progress() {
        let stored = body(&vec![0x80u8; 2 * MAX_ROW_BYTES]);
        let rows = rows_of(&stored);
        assert!(rows.len() >= 2);
        assert_eq!(rows[0], (0, MAX_ROW_BYTES as u64));
    }

    #[test]
    fn a_body_on_disk_gives_the_same_rows() {
        let directory = tempfile::tempdir().unwrap();
        let mut writer = ResponseBodyWriter::new(0, Some(directory.path()));
        writer.write_chunk(b"one\ntwo\nthree").unwrap();
        let stored = writer.finish().unwrap();
        assert!(stored.is_on_disk());
        assert_eq!(rows_of(&stored), vec![(0, 3), (4, 7), (8, 13)]);
    }

    #[test]
    fn the_index_stores_an_offset_every_256_rows() {
        let mut bytes = Vec::new();
        for number in 0..600 {
            bytes.extend(format!("row {number}\n").as_bytes());
        }
        let stored = body(&bytes);
        let mut index = RowIndex::new();
        index.scan(&stored, 300).unwrap();
        assert_eq!(index.known_rows(), 300);
        assert!(!index.complete());
        assert_eq!(index.count(), None);
        // Row 300 belongs to the stored row 256, which is already read.
        let (anchor_row, offset) = index.anchor(300).unwrap();
        assert_eq!(anchor_row, 256);
        assert_eq!(&bytes[offset as usize..offset as usize + 7], b"row 256");
        index.scan(&stored, u64::MAX).unwrap();
        assert_eq!(index.count(), Some(600));
        assert_eq!(index.anchor(512).unwrap().0, 512);
        assert_eq!(index.anchor(10_000), None);
    }
}
