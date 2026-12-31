//! The visible rows of a response body, masked (R8, FR-024, FR-044).
//!
//! The window reads the rows on the screen and a margin of the longest secret on both sides. So a
//! secret that crosses the edge of a row is masked in that row too.

use apiman_core::error::CoreError;
use apiman_core::redact::Redactor;
use apiman_core::response::ResponseBody;

use super::index::{Row, RowIndex, next_row};
use crate::text;

/// One visible row, masked and sanitized, with its number.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedRow {
    pub number: u64,
    /// The offset of the row in the stored bytes.
    pub start: u64,
    pub text: String,
    /// The real text, only for a copy of the row (FR-080).
    pub plain: String,
    /// The row has at least a part of a secret.
    pub secret: bool,
}

impl std::fmt::Debug for PreparedRow {
    /// Hides the real text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedRow")
            .field("number", &self.number)
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

/// Reads up to `count` rows from the row `first`. The index is extended when the rows are not
/// read yet. The result is shorter at the end of the stored bytes.
pub fn read_window(
    stored: &ResponseBody,
    index: &mut RowIndex,
    redactor: &Redactor,
    first: u64,
    count: usize,
) -> Result<Vec<PreparedRow>, CoreError> {
    let wanted = first.saturating_add(count as u64);
    index.scan(stored, wanted.saturating_sub(index.known_rows()))?;
    let Some((mut row_number, mut offset)) = index.anchor(first) else {
        return Ok(Vec::new());
    };
    let mut rows: Vec<Row> = Vec::new();
    while row_number < first && offset < stored.len() {
        offset = next_row(stored, offset)?.1;
        row_number += 1;
    }
    while rows.len() < count && offset < stored.len() {
        let (row, next) = next_row(stored, offset)?;
        rows.push(row);
        offset = next;
    }
    let (Some(first_row), Some(last_row)) = (rows.first(), rows.last()) else {
        return Ok(Vec::new());
    };
    let margin = redactor.longest_pattern() as u64;
    let from = first_row.start.saturating_sub(margin);
    let to = (last_row.end + margin).min(stored.len());
    let mut window = vec![0u8; (to - from) as usize];
    let read = stored.read_at(from, &mut window)?;
    window.truncate(read);
    let mut secrets = Vec::new();
    redactor.spans(&window, &mut secrets);
    let mut prepared = Vec::with_capacity(rows.len());
    for (position, row) in rows.iter().enumerate() {
        let local = (row.start - from) as usize..(row.end - from) as usize;
        prepared.push(PreparedRow {
            number: first + position as u64,
            start: row.start,
            plain: String::from_utf8_lossy(&window[local.clone()]).into_owned(),
            secret: secrets
                .iter()
                .any(|span| span.start < local.end && local.start < span.end),
            text: text::row(redactor, &window, local),
        });
    }
    Ok(prepared)
}

#[cfg(test)]
mod tests {
    use super::*;
    use apiman_core::response::{DEFAULT_RAM_LIMIT, ResponseBodyWriter};

    fn stored(bytes: &[u8]) -> ResponseBody {
        let mut writer = ResponseBodyWriter::new(DEFAULT_RAM_LIMIT, None);
        writer.write_chunk(bytes).unwrap();
        writer.finish().unwrap()
    }

    #[test]
    fn a_secret_that_crosses_the_row_edge_is_masked_in_both_rows() {
        // The row is cut at 16 KiB, so the secret is split between the two rows.
        let mut bytes = vec![b'x'; 16_384 - 4];
        bytes.extend(b"s3cretvalue");
        bytes.extend(b"zz\n");
        let body = stored(&bytes);
        let redactor = Redactor::new(Vec::<&str>::new(), ["s3cretvalue"], Vec::<&str>::new());
        let mut index = RowIndex::new();
        let rows = read_window(&body, &mut index, &redactor, 0, 2).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].text.contains("s3cr"), "{}", rows[0].text);
        assert!(!rows[1].text.contains("etvalue"), "{}", rows[1].text);
        assert_eq!(rows[1].number, 1);
    }

    #[test]
    fn the_window_reads_only_the_rows_asked_for_and_extends_the_index() {
        let mut text = String::new();
        for number in 0..1000 {
            text.push_str(&format!("line {number}\n"));
        }
        let body = stored(text.as_bytes());
        let redactor = Redactor::new(Vec::<&str>::new(), Vec::<&str>::new(), Vec::<&str>::new());
        let mut index = RowIndex::new();
        let rows = read_window(&body, &mut index, &redactor, 500, 3).unwrap();
        let texts: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts, vec!["line 500", "line 501", "line 502"]);
        assert_eq!(rows[0].number, 500);
        assert!(index.known_rows() >= 503);
    }

    #[test]
    fn a_window_past_the_end_is_shorter_and_an_empty_one_is_empty() {
        let body = stored(b"a\nb\n");
        let redactor = Redactor::new(Vec::<&str>::new(), Vec::<&str>::new(), Vec::<&str>::new());
        let mut index = RowIndex::new();
        assert_eq!(
            read_window(&body, &mut index, &redactor, 1, 10)
                .unwrap()
                .len(),
            1
        );
        assert!(
            read_window(&body, &mut index, &redactor, 9, 10)
                .unwrap()
                .is_empty()
        );
    }
}
