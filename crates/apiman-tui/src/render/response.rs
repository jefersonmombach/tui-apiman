//! The response panel: the tabs, the status line, the list of results, the headers, the body
//! window, the assertions, and the search line. It draws only the prepared state (FR-021, FR-074).

use apiman_core::i18n::I18nCatalog;
use apiman_engine::report::StepStatus;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::layout::{HitTarget, LayoutCache};
use super::theme::Theme;
use crate::app::AppState;
use crate::app::response_view::{BodyKind, BodyMode, ResponseTab, ResponseView};
use crate::app::responses::StoredResult;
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
        frame.render_widget(empty, area);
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
    let lines = if view.list {
        list_lines(state, view, catalog, theme)
    } else {
        match (view.tab, stored) {
            (ResponseTab::Headers, Some(stored)) => headers_lines(stored, view, catalog, theme),
            (ResponseTab::Assertions, Some(stored)) => {
                assertion_lines(stored, view, catalog, theme)
            }
            (ResponseTab::Body, Some(_)) => body_lines(view, content.height, catalog, theme),
            _ => vec![Line::raw(
                catalog.get("tui.response.no_response").to_owned(),
            )],
        }
    };
    frame.render_widget(Paragraph::new(lines), content);
    if search_line {
        frame.render_widget(Paragraph::new(search_text(view, catalog)), bottom);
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
            theme.selected().add_modifier(Modifier::BOLD)
        } else {
            theme.status()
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
    let meta = match stored.and_then(|stored| stored.result.response.as_ref().map(|r| (stored, r)))
    {
        Some((stored, summary)) => {
            let code = summary.status_code.to_string();
            let time = summary.duration_ms.to_string();
            let size = summary.byte_size.to_string();
            let name = text::line(&stored.redactor, &stored.result.name, 40);
            let status = format!("{}: {code} · {time} ms · {size} B", name);
            text::sanitize(&status)
        }
        None => match stored.map(|stored| &stored.result.status) {
            Some(status) => status_label(status, catalog).to_owned(),
            None => catalog.get("tui.response.no_response").to_owned(),
        },
    };
    lines.push(Line::styled(meta, theme.status()));
    frame.render_widget(Paragraph::new(lines), area);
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

fn list_lines(
    state: &AppState,
    view: &ResponseView,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let Some(results) = state.results.as_ref() else {
        return Vec::new();
    };
    let mut lines = vec![Line::styled(
        catalog.get("tui.response.list").to_owned(),
        theme.status(),
    )];
    for (index, stored) in results.entries().iter().enumerate() {
        let marker = if index == view.list_cursor {
            "> "
        } else {
            "  "
        };
        let name = text::line(&stored.redactor, &stored.result.name, 60);
        let label = format!(
            "{marker}{:>3}. {name} — {}",
            index + 1,
            status_label(&stored.result.status, catalog)
        );
        let style = if index == view.list_cursor {
            theme.selected()
        } else {
            theme.status()
        };
        lines.push(Line::styled(text::sanitize(&label), style));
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
            let marker = if index == view.selected { "> " } else { "  " };
            let style = if index == view.selected {
                theme.selected()
            } else {
                theme.status()
            };
            Line::styled(text::sanitize(&format!("{marker}{name}: {shown}")), style)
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
            let verdict = if assertion.passed {
                catalog.get("tui.response.assert_passed")
            } else {
                catalog.get("tui.response.assert_failed")
            };
            let marker = if index == view.selected { "> " } else { "  " };
            let expression = text::line(&stored.redactor, &assertion.expression, 80);
            let label = format!("{marker}{verdict}  {expression} {}", assertion.operator);
            let style = if index == view.selected {
                theme.selected()
            } else {
                theme.status()
            };
            Line::styled(text::sanitize(&label), style)
        })
        .collect()
}

/// The rows of the body that the window holds, from the top. A body that has no text view gets
/// its notice instead.
fn body_lines(
    view: &ResponseView,
    height: u16,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let key = match view.kind {
        BodyKind::Unknown => "tui.response.loading",
        BodyKind::Empty => "tui.response.empty_body",
        BodyKind::Removed => "tui.response.removed",
        BodyKind::NoResponse => "tui.response.no_response",
        BodyKind::Binary => "tui.response.binary",
        BodyKind::Text => {
            return text_rows(view, height, catalog, theme);
        }
    };
    vec![Line::raw(catalog.get(key).to_owned())]
}

fn text_rows(
    view: &ResponseView,
    height: u16,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mode = match view.shown {
        BodyMode::Raw => catalog.get("tui.response.mode_raw"),
        BodyMode::Formatted => catalog.get("tui.response.mode_formatted"),
    };
    let mut lines = vec![Line::styled(mode.to_owned(), theme.status())];
    let rows = view.window.iter().filter(|row| row.number >= view.top);
    for row in rows.take(usize::from(height).saturating_sub(lines.len())) {
        lines.push(Line::raw(format!("{:>6} {}", row.number + 1, row.text)));
    }
    if view.window.is_empty() {
        lines.push(Line::raw(catalog.get("tui.response.loading").to_owned()));
    }
    lines
}

fn search_text(view: &ResponseView, catalog: &I18nCatalog) -> String {
    if let Some(input) = view.search_input.as_ref() {
        let typed = text::sanitize(&input.text());
        return catalog.format("tui.response.search_prompt", &[("text", typed.as_str())]);
    }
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
