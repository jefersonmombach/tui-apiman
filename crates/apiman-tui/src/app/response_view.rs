//! The response panel: the result on show, its tab, the visible rows, and the search (R8, FR-021,
//! FR-024, FR-074 to FR-076). `update` changes this state and asks for loads; the rows are read on
//! the blocking pool (`tasks::viewer`), so `render` only draws what is already here.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use apiman_core::redact::Redactor;
use apiman_core::response::ResponseBody;

use apiman_engine::report::AssertionResult;

use unicode_width::UnicodeWidthStr;

use super::Slot;
use super::action::Effect;
use super::responses::BodyState;
use super::state::{AppState, Focus, TaskKind};
use super::update::Update;
use crate::input::text_input::TextInput;
use crate::tasks::viewer::{LoadJob, SearchJob, Seek};
use crate::viewer::index::RowIndex;
use crate::viewer::search::Found;
use crate::viewer::window::PreparedRow;

/// The rows that a window must show below the top before no new window is needed.
pub const VISIBLE_ROWS: u64 = 80;

/// The tabs of the panel, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseTab {
    Headers,
    Body,
    Assertions,
}

impl ResponseTab {
    /// The tab after this one, or before it for a negative step.
    pub fn step(self, delta: isize) -> Self {
        const ALL: [ResponseTab; 3] = [
            ResponseTab::Headers,
            ResponseTab::Body,
            ResponseTab::Assertions,
        ];
        let index = ALL.iter().position(|tab| *tab == self).unwrap_or(1) as isize;
        ALL[(index + delta).rem_euclid(ALL.len() as isize) as usize]
    }
}

/// The body as the user chose it: raw, or formatted when it is JSON (FR-075).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyMode {
    Raw,
    Formatted,
}

/// What the body is. `Unknown` until the first load reads its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Unknown,
    Text,
    Binary,
    Empty,
    Removed,
    NoResponse,
}

/// The bytes that the rows are read from, with the offsets of the rows already known.
#[derive(Clone, Debug)]
pub struct Source {
    pub stored: Arc<ResponseBody>,
    pub index: RowIndex,
}

/// A search over the displayed bytes. Its matches are byte offsets (FR-024).
#[derive(Debug)]
pub struct Search {
    pub needle: String,
    pub positions: Vec<u64>,
    pub total: u64,
    pub current: Option<usize>,
    pub running: bool,
    pub progress: u64,
    pub cancel: Arc<AtomicBool>,
}

impl Drop for Search {
    /// A search of a view that is gone must not read the rest of a large response.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The response panel for the result on show.
#[derive(Debug)]
pub struct ResponseView {
    /// The position of the result on show, in the store.
    pub entry: usize,
    /// True while the list of results has the keys.
    pub list: bool,
    pub list_cursor: usize,
    pub tab: ResponseTab,
    /// The mode the user chose.
    pub mode: BodyMode,
    /// The mode that the rows show. It differs when a formatted view is not possible.
    pub shown: BodyMode,
    pub kind: BodyKind,
    pub raw: Option<Source>,
    pub formatted: Option<Source>,
    pub formatted_tried: bool,
    pub window: Vec<PreparedRow>,
    pub window_first: u64,
    pub window_end: bool,
    pub loading: bool,
    /// The first visible row of the text.
    pub top: u64,
    /// The first visible column of the text.
    pub left: usize,
    /// The current match of the search: its row, its column, and its width.
    pub mark: Option<(u64, usize, usize)>,
    /// The selected header or assertion in its tab.
    pub selected: usize,
    /// True when the secrets are shown (F7).
    pub revealed: bool,
    pub search: Option<Search>,
    pub search_input: Option<TextInput>,
}

impl ResponseView {
    fn new(entry: usize, kind: BodyKind) -> Self {
        Self {
            entry,
            list: false,
            list_cursor: entry,
            tab: ResponseTab::Body,
            mode: BodyMode::Raw,
            shown: BodyMode::Raw,
            kind,
            raw: None,
            formatted: None,
            formatted_tried: false,
            window: Vec::new(),
            window_first: 0,
            window_end: false,
            loading: false,
            top: 0,
            left: 0,
            mark: None,
            selected: 0,
            revealed: false,
            search: None,
            search_input: None,
        }
    }

    /// The source that the rows come from now.
    fn shown_source(&self) -> Option<&Source> {
        match self.shown {
            BodyMode::Raw => self.raw.as_ref(),
            BodyMode::Formatted => self.formatted.as_ref(),
        }
    }

    /// True when the window already shows the rows from the top, or the end of the body is in it.
    fn covers_top(&self) -> bool {
        let end = self.window_first + self.window.len() as u64;
        if self.top < self.window_first {
            return false;
        }
        if self.top >= end {
            return self.window_end;
        }
        end - self.top >= VISIBLE_ROWS || self.window_end
    }

    /// True when the view needs a load before it can show its rows.
    fn needs_load(&self) -> bool {
        if self.loading {
            return false;
        }
        match self.kind {
            BodyKind::Unknown => true,
            BodyKind::Text => {
                let format_missing = self.mode == BodyMode::Formatted
                    && self.formatted.is_none()
                    && !self.formatted_tried;
                format_missing || !self.covers_top()
            }
            _ => false,
        }
    }
}

/// The stored bytes of the entry, or `None` when it has none.
fn stored_of(state: &AppState, entry: usize) -> Option<Arc<ResponseBody>> {
    let stored = state.results.as_ref()?.entries().get(entry)?;
    match &stored.body {
        BodyState::Kept(bytes) => Some(Arc::clone(bytes)),
        BodyState::Removed | BodyState::None => None,
    }
}

/// The redactor of the entry. A revealed view (F7) reads its rows with the secrets shown.
fn redactor_of(state: &AppState, entry: usize, revealed: bool) -> Option<Arc<Redactor>> {
    let stored = state.results.as_ref()?.entries().get(entry)?;
    if revealed {
        return Some(Arc::new(Redactor::new(
            Vec::<&str>::new(),
            Vec::<&str>::new(),
            Vec::<&str>::new(),
        )));
    }
    Some(Arc::clone(&stored.redactor))
}

/// Shows or hides the secrets of the response (F7). The window is read again.
pub fn toggle_reveal(state: &mut AppState, result: &mut Update) {
    let Some(view) = state.response.as_mut() else {
        return;
    };
    view.revealed = !view.revealed;
    view.mark = None;
    view.window.clear();
    view.window_end = false;
    result.changed = true;
    request_load(state, result, None);
}

/// Opens the panel on a result. A body that is kept is loaded at once.
pub fn open(state: &mut AppState, entry: usize, result: &mut Update) {
    let kind = match state.results.as_ref().and_then(|r| r.entries().get(entry)) {
        None => return,
        Some(stored) => match &stored.body {
            BodyState::Kept(bytes) if bytes.is_empty() => BodyKind::Empty,
            BodyState::Kept(_) => BodyKind::Unknown,
            BodyState::Removed => BodyKind::Removed,
            BodyState::None => BodyKind::NoResponse,
        },
    };
    let view = ResponseView::new(entry, kind);
    state.response = Some(view);
    result.changed = true;
    if kind == BodyKind::Unknown {
        request_load(state, result, None);
    }
}

/// Loads the window of the view if it needs one, and no load is running.
pub fn ensure(state: &mut AppState, result: &mut Update) {
    let needed = state
        .response
        .as_ref()
        .is_some_and(ResponseView::needs_load);
    if needed {
        request_load(state, result, None);
    }
}

/// Asks the blocking pool for the window at the top, or at the row of `seek`.
fn request_load(state: &mut AppState, result: &mut Update, seek: Option<Seek>) {
    let Some(entry) = state.response.as_ref().map(|view| view.entry) else {
        return;
    };
    let revealed = state.response.as_ref().is_some_and(|view| view.revealed);
    let (Some(stored), Some(redactor)) =
        (stored_of(state, entry), redactor_of(state, entry, revealed))
    else {
        return;
    };
    let generation = state.begin_task(TaskKind::RowIndex);
    let Some(view) = state.response.as_mut() else {
        return;
    };
    view.loading = true;
    result.changed = true;
    let job = LoadJob {
        generation,
        stored,
        redactor,
        mode: view.mode,
        raw_source: view.raw.clone(),
        formatted_source: view.formatted.clone(),
        formatted_tried: view.formatted_tried,
        first: view.top,
        seek,
    };
    result.effects.push(Effect::Load(Slot::new(job)));
}

/// Puts a loaded window in the view.
pub fn apply_loaded(
    state: &mut AppState,
    result: &mut Update,
    loaded: crate::tasks::viewer::Loaded,
) {
    let room = state.view.response_width;
    let Some(view) = state.response.as_mut() else {
        return;
    };
    let requested_formatted = view.mode == BodyMode::Formatted;
    view.loading = false;
    view.raw = Some(loaded.raw);
    view.formatted = loaded.formatted;
    view.formatted_tried = loaded.formatted_tried;
    view.kind = loaded.kind;
    view.shown = loaded.mode;
    view.window = loaded.window;
    view.window_first = loaded.first;
    view.window_end = loaded.window_end;
    if let Some(top) = loaded.top {
        view.top = top;
    }
    if let (Some(column), Some(search)) = (loaded.column, view.search.as_ref()) {
        let needle = crate::text::sanitize(&search.needle).width();
        view.mark = Some((view.top, column, needle));
        // The match moves to the middle of the area when it is not visible.
        let seen = view.left..=(view.left + room).saturating_sub(needle + 1);
        if room > 0 && !seen.contains(&column) {
            view.left = if column + needle < room {
                0
            } else {
                column.saturating_sub(room / 2)
            };
        }
    }
    let fell_back =
        requested_formatted && loaded.mode == BodyMode::Raw && view.kind == BodyKind::Text;
    result.changed = true;
    if fell_back {
        state.set_status(
            crate::log::Level::Info,
            apiman_engine::report::Message::new("tui.notice.not_formatted", Vec::new()),
        );
    }
    ensure(state, result);
}

/// Moves the tab by a step.
pub fn tab(state: &mut AppState, result: &mut Update, delta: isize) {
    if let Some(view) = state.response.as_mut() {
        view.tab = view.tab.step(delta);
        view.selected = 0;
        view.list = false;
        result.changed = true;
    }
    ensure(state, result);
}

/// Left and right: they move a text that is wider than the area. A text that fits changes the tab.
pub fn side(state: &mut AppState, result: &mut Update, delta: isize) {
    let room = state.view.response_width;
    let height = state.view.response;
    let moved = state.response.as_mut().is_some_and(|view| {
        if view.tab != ResponseTab::Body || view.list || view.kind != BodyKind::Text {
            return false;
        }
        let widest = view
            .window
            .iter()
            .filter(|row| row.number >= view.top)
            .take(height)
            .map(|row| row.text.width())
            .max()
            .unwrap_or(0);
        let last = widest.saturating_sub(room).max(view.left);
        if last == 0 {
            return false;
        }
        let step = (room / 2).max(1) as isize;
        view.left = view.left.saturating_add_signed(delta * step).min(last);
        true
    });
    if moved {
        result.changed = true;
    } else {
        tab(state, result, delta);
    }
}

/// The rows of the headers or of the assertions of the result on show.
fn tab_rows(state: &AppState, view: &ResponseView) -> usize {
    state
        .results
        .as_ref()
        .and_then(|results| results.entries().get(view.entry))
        .map_or(0, |stored| match view.tab {
            ResponseTab::Headers => stored.headers.len(),
            ResponseTab::Assertions => stored.result.assertions.len(),
            ResponseTab::Body => 0,
        })
}

/// Moves the list cursor, the selected row of the headers or assertions, or the top of the text.
pub fn move_by(state: &mut AppState, result: &mut Update, delta: isize) {
    let Some(view) = state.response.as_ref() else {
        return;
    };
    let count = state.results.as_ref().map_or(0, |r| r.entries().len());
    let rows = tab_rows(state, view);
    let height = state.view.response;
    let Some(view) = state.response.as_mut() else {
        return;
    };
    result.changed = true;
    if view.list {
        view.list_cursor = clamp_index(view.list_cursor, delta, count);
        return;
    }
    match view.tab {
        ResponseTab::Body => scroll_body(view, delta, height as u64),
        _ => view.selected = clamp_index(view.selected, delta, rows),
    }
    ensure(state, result);
}

/// Moves to the first row.
pub fn home(state: &mut AppState, result: &mut Update) {
    if let Some(view) = state.response.as_mut() {
        view.left = 0;
    }
    move_by(state, result, isize::MIN);
}

/// Moves to the last row. A task finds the last row of a long text.
pub fn end(state: &mut AppState, result: &mut Update) {
    let Some(view) = state.response.as_ref() else {
        return;
    };
    if view.tab != ResponseTab::Body || view.list {
        move_by(state, result, isize::MAX);
    } else if view.kind == BodyKind::Text {
        let height = state.view.response as u64;
        request_load(state, result, Some(Seek::End(height)));
    }
}

/// Selects a row as a click does. A result of the list opens.
pub fn select_row(state: &mut AppState, result: &mut Update, index: usize) {
    let count = state.results.as_ref().map_or(0, |r| r.entries().len());
    let Some(rows) = state.response.as_ref().map(|view| tab_rows(state, view)) else {
        return;
    };
    let Some(view) = state.response.as_mut() else {
        return;
    };
    result.changed = true;
    if view.list {
        view.list_cursor = clamp_index(index, 0, count);
        open_list_entry(state, result);
    } else {
        view.selected = clamp_index(index, 0, rows);
    }
}

/// The text of one assertion: what it compares, and the value that the response had.
pub fn assertion_text(assertion: &AssertionResult) -> String {
    let mut text = format!("{} {}", assertion.expression, assertion.operator);
    if let Some(expected) = &assertion.expected {
        text.push(' ');
        text.push_str(expected);
    }
    text
}

fn clamp_index(index: usize, delta: isize, count: usize) -> usize {
    index
        .saturating_add_signed(delta)
        .min(count.saturating_sub(1))
}

/// Moves the top by some rows. It stops when the last row is at the end of the area. The last row
/// is known when it is in the window.
fn scroll_body(view: &mut ResponseView, delta: isize, height: u64) {
    view.top = view.top.saturating_add_signed(delta as i64);
    if view.window_end && !view.window.is_empty() {
        let total = view.window_first + view.window.len() as u64;
        view.top = view.top.min(total.saturating_sub(height.max(1)));
    }
}

/// Chooses the tab at a position. A click on a tab does this.
pub fn tab_at(state: &mut AppState, result: &mut Update, position: usize) {
    const TABS: [ResponseTab; 3] = [
        ResponseTab::Headers,
        ResponseTab::Body,
        ResponseTab::Assertions,
    ];
    let Some(tab) = TABS.get(position).copied() else {
        return;
    };
    state.focus = Focus::Response;
    if let Some(view) = state.response.as_mut() {
        view.tab = tab;
        view.selected = 0;
        view.list = false;
        result.changed = true;
    }
    ensure(state, result);
}

/// Shows or hides the list of results (`r`).
pub fn toggle_list(state: &mut AppState, result: &mut Update) {
    if let Some(view) = state.response.as_mut() {
        view.list = !view.list;
        view.list_cursor = view.entry;
        result.changed = true;
    }
}

/// Opens the result under the list cursor.
pub fn open_list_entry(state: &mut AppState, result: &mut Update) {
    let Some(cursor) = state
        .response
        .as_ref()
        .filter(|view| view.list)
        .map(|view| view.list_cursor)
    else {
        return;
    };
    open(state, cursor, result);
}

/// Switches between the raw and the formatted view (FR-075).
pub fn toggle_mode(state: &mut AppState, result: &mut Update) {
    let Some(view) = state.response.as_mut() else {
        return;
    };
    view.mode = match view.mode {
        BodyMode::Raw => BodyMode::Formatted,
        BodyMode::Formatted => BodyMode::Raw,
    };
    view.top = 0;
    view.left = 0;
    view.mark = None;
    // A new mode needs its own rows: the formatted text is built, or the raw rows are read again.
    view.window.clear();
    view.window_first = 0;
    view.window_end = false;
    result.changed = true;
    request_load(state, result, None);
}

/// Opens the search box over the displayed bytes (FR-024).
pub fn search_open(state: &mut AppState, result: &mut Update) {
    result.changed = true;
    let loaded = state
        .response
        .as_ref()
        .is_some_and(|view| view.shown_source().is_some() && view.kind == BodyKind::Text);
    if !loaded {
        state.set_status(
            crate::log::Level::Info,
            apiman_engine::report::Message::new("tui.notice.search_wait", Vec::new()),
        );
        return;
    }
    if let Some(view) = state.response.as_mut() {
        view.search_input = Some(TextInput::new(true, false));
    }
}

/// Starts the search with the text of the search box. An empty text starts nothing.
pub fn search_confirm(state: &mut AppState, result: &mut Update) {
    result.changed = true;
    let text = state
        .response
        .as_mut()
        .and_then(|view| view.search_input.take())
        .map(|input| input.text())
        .unwrap_or_default();
    if text.is_empty() {
        return;
    }
    let Some(view) = state.response.as_ref() else {
        return;
    };
    let entry = view.entry;
    let Some(source) = view.shown_source() else {
        return;
    };
    let stored = Arc::clone(&source.stored);
    let revealed = state.response.as_ref().is_some_and(|view| view.revealed);
    let Some(redactor) = redactor_of(state, entry, revealed) else {
        return;
    };
    let generation = state.begin_task(TaskKind::Search);
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(view) = state.response.as_mut() {
        view.mark = None;
        view.search = Some(Search {
            needle: text.clone(),
            positions: Vec::new(),
            total: 0,
            current: None,
            running: true,
            progress: 0,
            cancel: Arc::clone(&cancel),
        });
    }
    result.effects.push(Effect::Search(Slot::new(SearchJob {
        generation,
        stored,
        redactor,
        needle: text,
        cancel,
    })));
}

/// Ends the search box without a search.
pub fn search_close_input(state: &mut AppState, result: &mut Update) {
    if let Some(view) = state.response.as_mut()
        && view.search_input.take().is_some()
    {
        result.changed = true;
    }
}

/// Cancels the running search. True when there was one.
pub fn cancel_search(state: &mut AppState, result: &mut Update) -> bool {
    let running = state
        .response
        .as_ref()
        .and_then(|view| view.search.as_ref())
        .is_some_and(|search| search.running);
    if running {
        if let Some(search) = state
            .response
            .as_ref()
            .and_then(|view| view.search.as_ref())
        {
            search.cancel.store(true, Ordering::Relaxed);
        }
        result.changed = true;
    }
    running
}

/// Records the bytes that the search has passed.
pub fn search_progress(state: &mut AppState, result: &mut Update, done: u64) {
    if let Some(search) = state
        .response
        .as_mut()
        .and_then(|view| view.search.as_mut())
    {
        search.progress = done;
        result.changed = true;
    }
}

/// The end of a search. The first match is shown at once.
pub fn search_finished(state: &mut AppState, result: &mut Update, found: Option<Found>) {
    result.changed = true;
    let Some(view) = state.response.as_mut() else {
        return;
    };
    let Some(search) = view.search.as_mut() else {
        return;
    };
    search.running = false;
    let Some(found) = found else {
        state.set_status(
            crate::log::Level::Info,
            apiman_engine::report::Message::new("tui.notice.search_cancelled", Vec::new()),
        );
        return;
    };
    search.total = found.total;
    search.positions = found.positions;
    if search.positions.is_empty() {
        search.current = None;
        state.set_status(
            crate::log::Level::Info,
            apiman_engine::report::Message::new("tui.notice.search_none", Vec::new()),
        );
        return;
    }
    search.current = Some(0);
    let first = search.positions[0];
    seek_to_match(state, result, first);
}

/// Moves to the next or the previous match, and wraps around.
pub fn search_match(state: &mut AppState, result: &mut Update, delta: isize) {
    let Some(search) = state
        .response
        .as_mut()
        .and_then(|view| view.search.as_mut())
    else {
        return;
    };
    let count = search.positions.len();
    if count == 0 {
        return;
    }
    let current = search.current.unwrap_or(0) as isize;
    let next = (current + delta).rem_euclid(count as isize) as usize;
    search.current = Some(next);
    let offset = search.positions[next];
    seek_to_match(state, result, offset);
}

fn seek_to_match(state: &mut AppState, result: &mut Update, offset: u64) {
    request_load(state, result, Some(Seek::Byte(offset)));
}
