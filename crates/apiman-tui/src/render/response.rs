//! The response panel: the tabs, the status line, the list of results, the headers, the body
//! window, the assertions, and the search line. It draws only the prepared state (FR-021, FR-074).

use apiman_core::i18n::I18nCatalog;
use apiman_engine::report::StepStatus;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::layout::{HitTarget, LayoutCache};
use super::parts::{input_line, json_spans, size_text};
use super::theme::{Theme, Tone};
use crate::app::response_view::{BodyKind, BodyMode, ResponseTab, ResponseView};
use crate::app::responses::StoredResult;
use crate::app::{AppState, Focus};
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
        let empty = Paragraph::new(catalog.get("tui.response.empty").to_owned());
        frame.render_widget(empty.wrap(Wrap { trim: true }), area);
        return;
    };
    let stored = state
        .results
        .as_ref()
        .and_then(|results| results.entries().get(view.entry));
    let search_line = view.search.is_some() || view.search_input.is_some();
    let footer = u16::from(search_line);
    let [header, content, bottom] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(0),
        Constraint::Length(footer),
    ])
    .areas(area);

    draw_header(frame, header, view, stored, catalog, theme, cache);
    let body = !view.list && view.tab == ResponseTab::Body;
    let surface = if body { theme.canvas() } else { theme.paper() };
    frame.buffer_mut().set_style(content, surface);
    let focused = state.focus == Focus::Response;
    let lines = if view.list {
        list_lines(state, view, catalog, theme)
    } else {
        match (view.tab, stored) {
            (ResponseTab::Headers, Some(stored)) => headers_lines(stored, view, catalog, theme),
            (ResponseTab::Assertions, Some(stored)) => {
                assertion_lines(stored, view, catalog, theme)
            }
            (ResponseTab::Body, Some(_)) => body_lines(view, content, catalog, theme),
            _ => vec![Line::raw(
                catalog.get("tui.response.no_response").to_owned(),
            )],
        }
    };
    // The rows before the selected one: a list of results has a title row.
    let selected = match (view.list, view.tab, stored) {
        (true, _, _) => Some(view.list_cursor + 1),
        (_, ResponseTab::Headers, Some(stored)) if !stored.headers.is_empty() => {
            Some(view.selected)
        }
        (_, ResponseTab::Assertions, Some(stored)) if !stored.result.assertions.is_empty() => {
            Some(view.selected)
        }
        _ => None,
    };
    // A long list scrolls, so the selected row is always visible.
    let height = usize::from(content.height);
    let top = selected.map_or(0, |row| (row + 1).saturating_sub(height));
    if let Some(row) = selected
        && height > 0
    {
        let row = Rect {
            y: content.y + (row - top) as u16,
            height: 1,
            ..content
        };
        frame
            .buffer_mut()
            .set_style(row.intersection(content), theme.selection(focused));
    }
    let lines: Vec<Line<'static>> = lines.into_iter().skip(top).collect();
    frame.render_widget(Paragraph::new(lines), content);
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

fn list_lines(
    state: &AppState,
    view: &ResponseView,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let Some(results) = state.results.as_ref() else {
        return Vec::new();
    };
    let title = catalog.get("tui.response.list").to_owned();
    let mut lines = vec![Line::styled(
        title,
        theme.dim().add_modifier(Modifier::BOLD),
    )];
    for (index, stored) in results.entries().iter().enumerate() {
        let name = text::line(&stored.redactor, &stored.result.name, 60);
        let status = &stored.result.status;
        let parts = vec![
            (format!("{:>3}. ", index + 1), theme.dim()),
            (name, Style::new()),
            (
                format!(" — {}", status_label(status, catalog)),
                theme.tone(status_tone(status)),
            ),
        ];
        lines.push(row(index == view.list_cursor, parts));
    }
    lines
}

fn headers_lines(
    stored: &StoredResult,
    view: &ResponseView,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let headers = &stored.headers;
    if headers.is_empty() {
        return vec![Line::raw(catalog.get("tui.response.no_headers").to_owned())];
    }
    headers
        .iter()
        .enumerate()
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
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let assertions = &stored.result.assertions;
    if assertions.is_empty() {
        return vec![Line::raw(
            catalog.get("tui.response.no_assertions").to_owned(),
        )];
    }
    assertions
        .iter()
        .enumerate()
        .map(|(index, assertion)| {
            let (mark, key, tone) = if assertion.passed {
                ("✓", "tui.response.assert_passed", Tone::Good)
            } else {
                ("✗", "tui.response.assert_failed", Tone::Bad)
            };
            let expression = text::line(&stored.redactor, &assertion.expression, 80);
            let operator = text::sanitize(&assertion.operator.to_string());
            let parts = vec![
                (format!("{mark} {}  ", catalog.get(key)), theme.tone(tone)),
                (format!("{expression} "), Style::new()),
                (operator, theme.dim()),
            ];
            row(index == view.selected, parts)
        })
        .collect()
}

/// The rows of the content that the window holds, from the top. A content without a text view gets
/// its notice instead.
fn body_lines(
    view: &ResponseView,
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
    vec![Line::raw(catalog.get(key).to_owned())]
}

fn text_rows(view: &ResponseView, area: Rect, theme: &Theme) -> Vec<Line<'static>> {
    const NUMBER_WIDTH: usize = 7;
    let room = usize::from(area.width).saturating_sub(NUMBER_WIDTH);
    view.window
        .iter()
        .filter(|row| row.number >= view.top)
        .take(usize::from(area.height))
        .map(|row| {
            let number = format!("{:>6} ", row.number + 1);
            let mut spans = vec![Span::styled(number, theme.canvas_dim())];
            // Only the visible part is colored, so a very long row costs the same.
            let shown = text::fit(&row.text, room);
            match view.shown {
                BodyMode::Formatted => spans.extend(json_spans(&shown, theme)),
                BodyMode::Raw => spans.push(Span::raw(shown)),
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
