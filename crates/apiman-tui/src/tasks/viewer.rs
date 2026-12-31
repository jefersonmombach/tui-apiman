//! The response viewer's background work (R8). The rows, the formatted text, and the search read
//! the stored bytes on the blocking pool, and send the results back as actions.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use apiman_core::error::CoreError;
use apiman_core::redact::Redactor;
use apiman_core::response::{ResponseBody, ResponseBodyWriter};
use apiman_engine::report::Message;
use tokio::sync::mpsc::UnboundedSender;

use crate::app::response_view::{BodyKind, BodyMode, Source};
use crate::app::{Action, Slot, TaskEvent, TaskKind};
use crate::viewer::index::{RowIndex, next_row};
use crate::viewer::json;
use crate::viewer::search;
use crate::viewer::window::{PreparedRow, read_window};

/// The rows that one window holds.
pub const WINDOW_ROWS: usize = 120;
/// The largest body that is formatted. A larger one shows the raw view (R8).
pub const FORMAT_LIMIT: u64 = 8 * 1024 * 1024;
/// The bytes that decide whether a body is binary (FR-025).
const PROBE_BYTES: usize = 8 * 1024;

/// One window to load. `seek` moves the window to the row that holds the byte offset.
pub struct LoadJob {
    pub generation: u64,
    pub stored: Arc<ResponseBody>,
    pub redactor: Arc<Redactor>,
    pub mode: BodyMode,
    pub raw_source: Option<Source>,
    pub formatted_source: Option<Source>,
    pub formatted_tried: bool,
    pub first: u64,
    pub seek: Option<u64>,
}

/// The result of a load. It keeps the sources, so the next window needs no new scan.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub raw: Source,
    pub formatted: Option<Source>,
    pub formatted_tried: bool,
    pub mode: BodyMode,
    pub kind: BodyKind,
    pub window: Vec<PreparedRow>,
    pub first: u64,
    pub window_end: bool,
    /// The row that a seek found.
    pub top: Option<u64>,
}

/// One search to run over the displayed bytes.
pub struct SearchJob {
    pub generation: u64,
    pub stored: Arc<ResponseBody>,
    pub redactor: Arc<Redactor>,
    pub needle: String,
    pub cancel: Arc<AtomicBool>,
}

/// Runs a load on the blocking pool. The answer is an `Action::Task`.
pub fn spawn_load(jobs: &UnboundedSender<Action>, slot: Slot<LoadJob>) {
    let Some(job) = slot.take() else {
        return;
    };
    let generation = job.generation;
    let answers = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let event = match load(job) {
            Ok(loaded) => TaskEvent::Loaded(Box::new(loaded)),
            Err(error) => TaskEvent::Failed {
                operation: "view",
                message: Message::new(error.key(), Vec::new()),
            },
        };
        let _ = answers.send(Action::Task {
            kind: TaskKind::RowIndex,
            generation,
            event,
        });
    });
}

/// Runs a search on the blocking pool. Its progress and its end are `Action::Task` values.
pub fn spawn_search(jobs: &UnboundedSender<Action>, slot: Slot<SearchJob>) {
    let Some(job) = slot.take() else {
        return;
    };
    let generation = job.generation;
    let progress_to = jobs.clone();
    let answers = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let result = search::search(
            &job.stored,
            &job.needle,
            &job.redactor,
            &job.cancel,
            |done| {
                let _ = progress_to.send(Action::Task {
                    kind: TaskKind::Search,
                    generation,
                    event: TaskEvent::SearchProgress(done),
                });
            },
        );
        let event = match result {
            Ok(found) => TaskEvent::SearchFinished(found),
            Err(error) => TaskEvent::Failed {
                operation: "search",
                message: Message::new(error.key(), Vec::new()),
            },
        };
        let _ = answers.send(Action::Task {
            kind: TaskKind::Search,
            generation,
            event,
        });
    });
}

/// Loads the window that the job asks for.
pub fn load(job: LoadJob) -> Result<Loaded, CoreError> {
    let LoadJob {
        stored,
        redactor,
        mode,
        raw_source,
        mut formatted_source,
        mut formatted_tried,
        first,
        seek,
        ..
    } = job;
    let mut raw = raw_source.unwrap_or_else(|| Source {
        stored: Arc::clone(&stored),
        index: RowIndex::new(),
    });
    let kind = detect(&raw.stored)?;
    if mode == BodyMode::Formatted
        && kind == BodyKind::Text
        && formatted_source.is_none()
        && !formatted_tried
    {
        formatted_tried = true;
        formatted_source = format_source(&raw.stored)?;
    }
    let use_formatted =
        mode == BodyMode::Formatted && kind == BodyKind::Text && formatted_source.is_some();
    let mode = if use_formatted {
        BodyMode::Formatted
    } else {
        BodyMode::Raw
    };
    let source: &mut Source = match (use_formatted, formatted_source.as_mut()) {
        (true, Some(formatted)) => formatted,
        _ => &mut raw,
    };
    let mut first = first;
    let mut top = None;
    if let (Some(offset), BodyKind::Text) = (seek, kind) {
        let row = row_of(&source.stored, offset)?;
        first = row;
        top = Some(row);
    }
    let (window, window_end) = if kind == BodyKind::Text {
        let rows = read_window(
            &source.stored,
            &mut source.index,
            &redactor,
            first,
            WINDOW_ROWS,
        )?;
        let end = rows.len() < WINDOW_ROWS;
        (rows, end)
    } else {
        (Vec::new(), true)
    };
    Ok(Loaded {
        raw,
        formatted: formatted_source,
        formatted_tried,
        mode,
        kind,
        window,
        first,
        window_end,
        top,
    })
}

/// Decides what the body is from its first bytes: empty, binary (a NUL byte or invalid UTF-8), or
/// text.
fn detect(stored: &ResponseBody) -> Result<BodyKind, CoreError> {
    if stored.is_empty() {
        return Ok(BodyKind::Empty);
    }
    let mut probe = vec![0u8; PROBE_BYTES.min(stored.len() as usize)];
    let read = stored.read_at(0, &mut probe)?;
    let probe = &probe[..read];
    if probe.contains(&0) {
        return Ok(BodyKind::Binary);
    }
    match std::str::from_utf8(probe) {
        Ok(_) => Ok(BodyKind::Text),
        // A character cut by the probe is not invalid.
        Err(error) if error.error_len().is_none() => Ok(BodyKind::Text),
        Err(_) => Ok(BodyKind::Binary),
    }
}

/// The formatted text of a JSON body, in RAM. It gives `None` for a body that is too large or
/// that is not JSON.
fn format_source(stored: &Arc<ResponseBody>) -> Result<Option<Source>, CoreError> {
    if stored.len() > FORMAT_LIMIT {
        return Ok(None);
    }
    let mut bytes = vec![0u8; stored.len() as usize];
    let read = stored.read_at(0, &mut bytes)?;
    bytes.truncate(read);
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(None);
    };
    let Some(formatted) = json::format(&text) else {
        return Ok(None);
    };
    let mut writer = ResponseBodyWriter::new(formatted.len() as u64, None);
    writer.write_chunk(formatted.as_bytes())?;
    Ok(Some(Source {
        stored: Arc::new(writer.finish()?),
        index: RowIndex::new(),
    }))
}

/// The row that holds the byte offset.
fn row_of(stored: &ResponseBody, offset: u64) -> Result<u64, CoreError> {
    let mut row = 0;
    let mut start = 0;
    while start < stored.len() {
        let (_, next) = next_row(stored, start)?;
        if offset < next {
            return Ok(row);
        }
        start = next;
        row += 1;
    }
    Ok(row)
}
