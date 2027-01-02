//! The response panel: the tabs, the status line, the list of results, the headers, the body
//! window, the assertions, and the search line. It draws only the prepared state (FR-021, FR-074).

use std::ops::Range;

use apiman_core::i18n::I18nCatalog;
use apiman_engine::report::{Message, StepResult, StepStatus};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::hints::key_of;
use super::layout::{HitTarget, LayoutCache};
use super::parts::{input_line, json_spans, size_text};
use super::theme::{Theme, Tone};
use crate::app::response_view::{BodyKind, BodyMode, ResponseTab, ResponseView, assertion_text};
use crate::app::responses::{BodyState, StoredResult};
use crate::app::runs::RunState;
use crate::app::{AppState, Focus, TokenButton, token, window_start};
use crate::input::keys::Command;
use crate::text;
use unicode_width::UnicodeWidthStr;

/// Draws the response panel in `area`, the inside of its frame.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    let Some(view) = state.response.as_ref() else {
        match &state.run {
            Some(run) => draw_steps(frame, area, state, run, catalog, theme),
            None => {
                let empty = Paragraph::new(catalog.get("tui.response.empty").to_owned());
                frame.render_widget(empty.wrap(Wrap { trim: true }), area);
            }
        }
        return;
    };
    let stored = state
        .results
        .as_ref()
        .and_then(|results| results.entries().get(view.entry));
    let search_line = view.search.is_some() || view.search_input.is_some();
    // A step can fail after its response came, for example in a capture.
    let problem = stored.filter(|stored| stored.result.response.is_some() && !view.list);
    let problem = problem.and_then(|stored| Some((stored, problem_of(&stored.result)?)));
    let token_notes = stored
        .filter(|_| !view.list)
        .map_or_else(Vec::new, |stored| token_notes(state, stored, catalog));
    let title = u16::from(view.list);
    let [header, note, token_area, title, content, bottom] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(u16::from(problem.is_some())),
        Constraint::Length(u16::try_from(token_notes.len()).unwrap_or(u16::MAX)),
        Constraint::Length(title),
        Constraint::Min(0),
        Constraint::Length(u16::from(search_line)),
    ])
    .areas(area);

    draw_header(frame, header, view, stored, catalog, theme, cache);
    if let Some((stored, message)) = problem {
        let text = text::line(
            &stored.redactor,
            &message.translate(catalog),
            usize::from(note.width.saturating_sub(2)),
        );
        let line = Line::styled(format!(" {text} "), theme.chip(Tone::Bad));
        frame.render_widget(Paragraph::new(line), note);
    }
    let room = usize::from(token_area.width.saturating_sub(2));
    let notes: Vec<_> = token_notes
        .iter()
        .map(|note| {
            let note = text::line(&state.redactor, note, room);
            Line::styled(format!(" {note} "), theme.chip(Tone::Warn))
        })
        .collect();
    frame.render_widget(Paragraph::new(notes), token_area);
    let body = !view.list && view.tab == ResponseTab::Body;
    let surface = if body { theme.canvas() } else { theme.paper() };
    frame.buffer_mut().set_style(title.union(content), surface);
    let height = usize::from(content.height);
    cache.view.response = height;
    cache.view.response_width = usize::from(content.width).saturating_sub(NUMBER_WIDTH);

    let total = match (view.list, view.tab, stored) {
        (true, ..) => state.results.as_ref().map_or(0, |r| r.entries().len()),
        (_, ResponseTab::Headers, Some(stored)) => stored.headers.len(),
        (_, ResponseTab::Assertions, Some(stored)) => stored.result.assertions.len(),
        _ => 0,
    };
    if view.list {
        let text = catalog.get("tui.response.list").to_owned();
        let style = theme.dim().add_modifier(Modifier::BOLD);
        frame.render_widget(Paragraph::new(Line::styled(text, style)), title);
    }
    let lines = if total > 0 {
        let selected = if view.list {
            view.list_cursor
        } else {
            view.selected
        };
        let top = window_start(selected, state.view.response_top, total, height);
        cache.view.response_top = top;
        let shown = top..total.min(top + height);
        for index in shown.clone() {
            let row = Rect::new(
                content.x,
                content.y + (index - top) as u16,
                content.width,
                1,
            );
            cache.push(row, HitTarget::ResultRow(index));
            if index == selected {
                let style = theme.selection(state.focus == Focus::Response);
                frame.buffer_mut().set_style(row, style);
            }
        }
        match (view.list, view.tab, stored) {
            (true, ..) => list_lines(state, view, shown, catalog, theme),
            (_, ResponseTab::Headers, Some(stored)) => headers_lines(stored, view, shown, theme),
            (_, _, Some(stored)) => assertion_lines(stored, view, shown, catalog, theme),
            _ => Vec::new(),
        }
    } else {
        let notice = |key| vec![Line::raw(catalog.get(key).to_owned())];
        match (view.tab, stored) {
            (ResponseTab::Body, Some(stored)) => body_lines(view, stored, content, catalog, theme),
            (ResponseTab::Headers, Some(_)) => notice("tui.response.no_headers"),
            (ResponseTab::Assertions, Some(_)) => notice("tui.response.no_assertions"),
            _ => notice("tui.response.no_response"),
        }
    };
    let mut paragraph = Paragraph::new(lines);
    if view.kind == BodyKind::NoResponse {
        // The reason of a failure can need more than one row.
        paragraph = paragraph.wrap(Wrap { trim: true });
    }
    frame.render_widget(paragraph, content);
    if let Some(mark) = mark_area(view, content).filter(|_| body && view.kind == BodyKind::Text) {
        frame.buffer_mut().set_style(mark, theme.selection(true));
    }
    if search_line {
        let line = search_line_of(view, state, bottom, catalog, theme);
        let style = if view.search_input.is_some() {
            theme.editing()
        } else {
            theme.status()
        };
        frame.render_widget(Paragraph::new(line).style(style), bottom);
    }
}

/// The warnings of the token of a step, and the hint for a token that the server rejected (FR-023,
/// FR-080).
fn token_notes(state: &AppState, stored: &StoredResult, catalog: &I18nCatalog) -> Vec<String> {
    let warnings = stored.result.warnings.iter();
    let mut notes: Vec<String> = warnings
        .filter(|warning| warning.key.starts_with(token::WARNING_GROUP))
        .map(|warning| warning.translate(catalog))
        .collect();
    let response = stored.result.response.as_ref();
    let rejected = response.is_some_and(|response| response.status_code == 401);
    let results = state.results.as_ref();
    if rejected && results.is_some_and(|results| results.used_token(stored)) {
        let refresh = key_of(Command::Token(TokenButton::Refresh));
        let clear = key_of(Command::Token(TokenButton::Clear));
        let keys = [("refresh", refresh.as_str()), ("clear", clear.as_str())];
        notes.push(catalog.format("tui.notice.token_rejected", &keys));
    }
    notes
}

/// Why a step has no complete result: the error of the step, or of a capture.
fn problem_of(step: &StepResult) -> Option<&Message> {
    let capture = || step.captures.iter().find_map(|c| c.error.as_ref());
    step.error.as_ref().or_else(capture)
}

/// The steps of a run in progress. Each one appears when it ends, and the newest one is always
/// visible (FR-019).
fn draw_steps(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    run: &RunState,
    catalog: &I18nCatalog,
    theme: &Theme,
) {
    frame.buffer_mut().set_style(area, theme.paper());
    let title = catalog.get("tui.response.list").to_owned();
    let mut lines = vec![Line::styled(
        title,
        theme.dim().add_modifier(Modifier::BOLD),
    )];
    let height = usize::from(area.height).saturating_sub(1);
    let first = run.steps.len().saturating_sub(height);
    for (index, (name, status)) in run.steps.iter().enumerate().skip(first) {
        let name = text::line(&state.redactor, name, 60);
        lines.push(step_row(false, index, name, status, catalog, theme));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_header(
    frame: &mut Frame,
    area: Rect,
    view: &ResponseView,
    stored: Option<&StoredResult>,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    let tabs = [
        (ResponseTab::Headers, "tui.response.tab_headers"),
        (ResponseTab::Body, "tui.response.tab_body"),
        (ResponseTab::Assertions, "tui.response.tab_assertions"),
    ];
    let mut spans = Vec::new();
    let mut column = 0u16;
    for (index, (tab, key)) in tabs.into_iter().enumerate() {
        let style = if tab == view.tab && !view.list {
            theme.button_on()
        } else {
            theme.button()
        };
        let label = format!(" {} ", catalog.get(key));
        let width = u16::try_from(label.width()).unwrap_or(u16::MAX);
        cache.push(
            Rect::new(area.x + column, area.y, width, 1),
            HitTarget::ResponseTab(index),
        );
        column = column.saturating_add(width);
        spans.push(Span::styled(label, style));
    }
    let mut lines = vec![Line::from(spans)];
    lines.push(meta_line(view, stored, catalog, theme));
    frame.render_widget(Paragraph::new(lines), area);
}

/// The status as a filled label, then the time, the size, the view mode, and the name.
fn meta_line(
    view: &ResponseView,
    stored: Option<&StoredResult>,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Line<'static> {
    let Some(stored) = stored else {
        return Line::raw(catalog.get("tui.response.no_response").to_owned());
    };
    let status = &stored.result.status;
    let name = text::line(&stored.redactor, &stored.result.name, 40);
    let Some(summary) = &stored.result.response else {
        let label = format!(" {} ", status_label(status, catalog));
        return Line::from(vec![
            Span::styled(label, theme.chip(status_tone(status))),
            Span::raw(format!(" {name}")),
        ]);
    };
    let tone = code_tone(summary.status_code).unwrap_or_else(|| status_tone(status));
    let time = format!(" {} ms", summary.duration_ms);
    let size = size_text(summary.byte_size);
    let mut spans = vec![
        Span::styled(format!(" {} ", summary.status_code), theme.chip(tone)),
        Span::raw(format!("{time} · {size}")),
    ];
    if view.kind == BodyKind::Text && view.tab == ResponseTab::Body && !view.list {
        let mode = match view.shown {
            BodyMode::Raw => catalog.get("tui.response.mode_raw"),
            BodyMode::Formatted => catalog.get("tui.response.mode_formatted"),
        };
        spans.push(Span::styled(format!(" · {mode}"), theme.dim()));
    }
    spans.push(Span::styled(
        format!(" · {name}"),
        theme.body().add_modifier(Modifier::BOLD),
    ));
    Line::from(spans)
}

/// The meaning of a status number, for the ranges that have one. A run without a test passes with
/// each status, so the color must not say that a 404 is good.
fn code_tone(code: u32) -> Option<Tone> {
    match code {
        200..=299 => Some(Tone::Good),
        300..=399 => Some(Tone::Info),
        400..=499 => Some(Tone::Warn),
        500..=599 => Some(Tone::Bad),
        _ => None,
    }
}

fn status_tone(status: &StepStatus) -> Tone {
    match status {
        StepStatus::Passed => Tone::Good,
        StepStatus::Failed | StepStatus::Cancelled => Tone::Warn,
        StepStatus::Error => Tone::Bad,
        StepStatus::Skipped => Tone::Info,
    }
}

fn status_label<'a>(status: &StepStatus, catalog: &'a I18nCatalog) -> &'a str {
    match status {
        StepStatus::Passed => catalog.get("tui.response.step_passed"),
        StepStatus::Failed => catalog.get("tui.response.step_failed"),
        StepStatus::Error => catalog.get("tui.response.step_error"),
        StepStatus::Cancelled => catalog.get("tui.response.step_cancelled"),
        StepStatus::Skipped => catalog.get("tui.response.step_skipped"),
    }
}

/// One row of a list. The selected row keeps the colors of the selection for all its parts.
fn row(selected: bool, parts: Vec<(String, Style)>) -> Line<'static> {
    let marker = if selected { "> " } else { "  " };
    let mut spans = vec![Span::raw(marker)];
    for (content, style) in parts {
        let style = if selected { Style::new() } else { style };
        spans.push(Span::styled(content, style));
    }
    Line::from(spans)
}

/// One result: its number, its name, and its status.
fn step_row(
    selected: bool,
    index: usize,
    name: String,
    status: &StepStatus,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Line<'static> {
    let parts = vec![
        (format!("{:>3}. ", index + 1), theme.dim()),
        (name, Style::new()),
        (
            format!(" — {}", status_label(status, catalog)),
            theme.tone(status_tone(status)),
        ),
    ];
    row(selected, parts)
}

fn list_lines(
    state: &AppState,
    view: &ResponseView,
    shown: Range<usize>,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let Some(results) = state.results.as_ref() else {
        return Vec::new();
    };
    shown
        .map(|index| {
            let stored = &results.entries()[index];
            let name = text::line(&stored.redactor, &stored.result.name, 60);
            let selected = index == view.list_cursor;
            step_row(selected, index, name, &stored.result.status, catalog, theme)
        })
        .collect()
}

fn headers_lines(
    stored: &StoredResult,
    view: &ResponseView,
    shown: Range<usize>,
    theme: &Theme,
) -> Vec<Line<'static>> {
    shown
        .map(|index| (index, &stored.headers[index]))
        .map(|(index, (name, value))| {
            let shown = if view.revealed {
                text::sanitize(value)
            } else {
                text::line(&stored.redactor, &stored.redactor.header(name, value), 200)
            };
            let parts = vec![
                (text::sanitize(name), theme.tone(Tone::Name)),
                (": ".to_owned(), theme.dim()),
                (shown, Style::new()),
            ];
            row(index == view.selected, parts)
        })
        .collect()
}

fn assertion_lines(
    stored: &StoredResult,
    view: &ResponseView,
    shown: Range<usize>,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    shown
        .map(|index| {
            let assertion = &stored.result.assertions[index];
            let (mark, key, tone) = if assertion.passed {
                ("✓", "tui.response.assert_passed", Tone::Good)
            } else {
                ("✗", "tui.response.assert_failed", Tone::Bad)
            };
            let line = |content: &str| text::line(&stored.redactor, content, 200);
            let mut parts = vec![
                (format!("{mark} {}  ", catalog.get(key)), theme.tone(tone)),
                (line(&assertion_text(assertion)), Style::new()),
            ];
            // A failed assertion tells why: its error, or the value that the response had.
            if let Some(error) = &assertion.error {
                parts.push((
                    format!("  {}", line(&error.translate(catalog))),
                    theme.dim(),
                ));
            } else if let (false, Some(actual)) = (assertion.passed, &assertion.actual) {
                let actual =
                    catalog.format("tui.response.assert_actual", &[("value", &line(actual))]);
                parts.push((format!("  {actual}"), theme.dim()));
            }
            row(index == view.selected, parts)
        })
        .collect()
}

/// The rows of the content that the window holds, from the top. A content without a text view gets
/// its notice instead.
fn body_lines(
    view: &ResponseView,
    stored: &StoredResult,
    area: Rect,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let key = match view.kind {
        BodyKind::Text if !view.window.is_empty() => return text_rows(view, area, theme),
        BodyKind::Text | BodyKind::Unknown => "tui.response.loading",
        BodyKind::Empty => "tui.response.empty_body",
        BodyKind::Removed => "tui.response.removed",
        BodyKind::NoResponse => "tui.response.no_response",
        BodyKind::Binary => "tui.response.binary",
    };
    let mut lines = vec![Line::raw(catalog.get(key).to_owned())];
    if view.kind == BodyKind::NoResponse
        && let Some(message) = problem_of(&stored.result)
    {
        let text = text::line(&stored.redactor, &message.translate(catalog), usize::MAX);
        lines.push(Line::styled(text, theme.canvas_tone(Tone::Bad)));
    }
    if let (BodyKind::Binary, BodyState::Kept(kept)) = (view.kind, &stored.body) {
        let kind = stored
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .map_or("-", |(_, value)| value.as_str());
        let kind = text::line(&stored.redactor, kind, 80);
        let size = size_text(kept.len());
        let values = [("size", size.as_str()), ("type", kind.as_str())];
        lines.push(Line::raw(
            catalog.format("tui.response.binary_info", &values),
        ));
    }
    lines
}

/// The columns of the row number before the text.
const NUMBER_WIDTH: usize = 7;

/// The current match of the search, if the area shows it.
fn mark_area(view: &ResponseView, area: Rect) -> Option<Rect> {
    let (row, column, width) = view.mark?;
    let y = row
        .checked_sub(view.top)
        .filter(|y| *y < u64::from(area.height))?;
    let room = usize::from(area.width).saturating_sub(NUMBER_WIDTH);
    let x = column.checked_sub(view.left).filter(|x| *x < room)?;
    Some(Rect::new(
        area.x + (NUMBER_WIDTH + x) as u16,
        area.y + y as u16,
        width.min(room - x) as u16,
        1,
    ))
}

fn text_rows(view: &ResponseView, area: Rect, theme: &Theme) -> Vec<Line<'static>> {
    let room = usize::from(area.width).saturating_sub(NUMBER_WIDTH);
    view.window
        .iter()
        .filter(|row| row.number >= view.top)
        .take(usize::from(area.height))
        .map(|row| {
            let number = format!("{:>6} ", row.number + 1);
            let mut spans = vec![Span::styled(number, theme.canvas_dim())];
            // Only the visible part is colored, so a very long row costs the same.
            let shown = text::fit(text::skip(&row.text, view.left), room);
            match view.shown {
                // A row without its start can begin inside a text, so it has no JSON colors.
                BodyMode::Formatted if view.left == 0 => spans.extend(json_spans(&shown, theme)),
                _ => spans.push(Span::raw(shown)),
            }
            Line::from(spans)
        })
        .collect()
}

/// The search row: the typed text with its cursor, or the state of the search.
fn search_line_of(
    view: &ResponseView,
    state: &AppState,
    area: Rect,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Line<'static> {
    let Some(input) = view.search_input.as_ref() else {
        return Line::raw(search_text(view, catalog));
    };
    let label = catalog.format("tui.response.search_prompt", &[("text", "")]);
    let room = usize::from(area.width).saturating_sub(label.width());
    let mut line = input_line(input, &state.redactor, room, theme);
    line.spans.insert(0, Span::raw(label));
    line
}

fn search_text(view: &ResponseView, catalog: &I18nCatalog) -> String {
    let Some(search) = view.search.as_ref() else {
        return String::new();
    };
    if search.running {
        let bytes = search.progress.to_string();
        return catalog.format("tui.response.search_running", &[("bytes", bytes.as_str())]);
    }
    if search.total == 0 {
        return catalog.get("tui.notice.search_none").to_owned();
    }
    let current = search.current.map_or(0, |index| index + 1).to_string();
    let total = search.total.to_string();
    catalog.format(
        "tui.response.search_status",
        &[("current", current.as_str()), ("total", total.as_str())],
    )
}
