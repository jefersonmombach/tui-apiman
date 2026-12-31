//! Draws the request editor in the request panel (FR-013, FR-022, FR-042, FR-059). It draws the
//! tabs, the visible fields, and the entries of a list. The rows that are not on the screen are
//! not copied, so a long list costs the same to draw as a short one.

use apiman_core::i18n::I18nCatalog;
use apiman_core::protocol::{FieldDescriptor, FieldKind};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::hints::key_of;
use super::layout::{HitTarget, LayoutCache};
use super::parts::{input_line, value_spans};
use super::theme::{Theme, Tone};
use crate::app::{AppState, Focus, OpenRequest};
use crate::input::keys::Command;
use crate::input::text_input::MASK;
use crate::text;
use unicode_width::UnicodeWidthStr;

/// The width of the field labels. A longer label is cut.
const LABEL_WIDTH: usize = 14;
/// The columns before a list entry.
const ENTRY_INDENT: usize = 2;

/// The first row of the window. It keeps the selected row inside the window, as the tree does.
fn window_start(selected: usize, offset: usize, total: usize, height: usize) -> usize {
    let start = if selected < offset {
        selected
    } else if selected >= offset + height {
        selected + 1 - height
    } else {
        offset
    };
    start.min(total.saturating_sub(height))
}

/// The row of the selected field or entry, and the number of rows. Row 0 is the tab line.
fn selection_and_total(open: &OpenRequest, fields: &[&FieldDescriptor]) -> (usize, usize) {
    let mut row = 1;
    let mut selected = 0;
    for (index, field) in fields.iter().enumerate() {
        if index == open.field && open.list_entry.is_none() {
            selected = row;
        }
        row += 1;
        if field.kind == FieldKind::KeyValueList {
            let count = open.entry_count(field);
            if index == open.field
                && let Some(entry) = open.list_entry
            {
                selected = row + entry.min(count.saturating_sub(1));
            }
            row += count;
        }
    }
    (selected, row)
}

/// Draws the editor of the open request. Without an open request, it draws a notice. Without a
/// descriptor, it draws the notice of FR-011.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let Some(open) = state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
    else {
        return draw_notice(frame, area, catalog.get("tui.notice.no_request"));
    };
    let Some(descriptor) = state.registry.descriptor(&open.document.model().protocol) else {
        return draw_notice(frame, area, catalog.get("tui.notice.no_descriptor"));
    };
    let tabs = descriptor.tabs();
    let fields = open.visible_fields(tabs);
    let height = usize::from(area.height);
    let width = usize::from(area.width);
    let (selected, total) = selection_and_total(open, &fields);
    let start = window_start(selected, open.offset, total, height);
    let end = start + height;

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(height);
    let mut row = 0;
    if row >= start && row < end {
        push_tab_targets(cache, area, tabs, catalog);
        lines.push(tab_line(open, tabs, catalog, width, theme));
    }
    row += 1;
    for (index, field) in fields.iter().enumerate() {
        if row >= end {
            break;
        }
        if row >= start {
            let line_area = Rect::new(area.x, area.y + (row - start) as u16, area.width, 1);
            cache.push(line_area, HitTarget::Field(index));
            let focused = index == open.field && open.list_entry.is_none();
            // The entries have their own rows, so the label row of a list has no field.
            let list = field.kind == FieldKind::KeyValueList && open.entry_count(field) > 0;
            if focused || !list {
                paint_row(
                    frame,
                    line_area,
                    LABEL_WIDTH + 1,
                    focused,
                    state,
                    open,
                    theme,
                );
            }
            lines.push(field_line(
                open, field, focused, state, catalog, width, theme,
            ));
        }
        row += 1;
        if field.kind == FieldKind::KeyValueList {
            let count = open.entry_count(field);
            for entry in 0..count {
                if row >= end {
                    break;
                }
                if row >= start {
                    let focused = index == open.field && open.list_entry == Some(entry);
                    let line_area = Rect::new(area.x, area.y + (row - start) as u16, area.width, 1);
                    paint_row(frame, line_area, ENTRY_INDENT, focused, state, open, theme);
                    lines.push(entry_line(
                        open, field, entry, focused, state, width, catalog, theme,
                    ));
                }
                row += 1;
            }
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

/// Paints one row: the value on paper after `indent` columns, the row under the cursor with the
/// selection, and the row of an edit with the color of an edit.
fn paint_row(
    frame: &mut Frame,
    row: Rect,
    indent: usize,
    focused: bool,
    state: &AppState,
    open: &OpenRequest,
    theme: &Theme,
) {
    let indent = u16::try_from(indent).unwrap_or(row.width).min(row.width);
    let value = Rect {
        x: row.x + indent,
        width: row.width - indent,
        ..row
    };
    let buffer = frame.buffer_mut();
    if !focused {
        buffer.set_style(value, theme.paper());
    } else if open.input.is_some() {
        buffer.set_style(row, theme.selected());
        // The value resets the selection first, because a style only adds to a cell.
        for position in value.positions() {
            buffer[position].set_style(ratatui::style::Style::reset());
        }
        buffer.set_style(value, theme.editing());
    } else {
        buffer.set_style(row, theme.selection(state.focus == Focus::Editor));
    }
}

/// A click target for each tab label on the tab line, which is the first row of the area.
fn push_tab_targets(
    cache: &mut LayoutCache,
    area: Rect,
    tabs: &[apiman_core::protocol::TabDescriptor],
    catalog: &I18nCatalog,
) {
    let mut column = 0u16;
    for (index, tab) in tabs.iter().enumerate() {
        let label = format!(" {} ", catalog.get(tab.label_key));
        let width = u16::try_from(label.width()).unwrap_or(u16::MAX);
        cache.push(
            Rect::new(area.x + column, area.y, width, 1),
            HitTarget::Tab(index),
        );
        column = column.saturating_add(width);
    }
}

/// Draws one notice in the area.
fn draw_notice(frame: &mut Frame, area: Rect, message: &str) {
    frame.render_widget(Paragraph::new(Line::raw(message.to_owned())), area);
}

/// The tab line. Each tab is a button, and the current one is filled.
fn tab_line(
    open: &OpenRequest,
    tabs: &[apiman_core::protocol::TabDescriptor],
    catalog: &I18nCatalog,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, tab) in tabs.iter().enumerate() {
        let label = format!(" {} ", catalog.get(tab.label_key));
        let style = if index == open.tab {
            theme.button_on()
        } else {
            theme.button()
        };
        spans.push(Span::styled(label, style));
    }
    let line = Line::from(spans);
    let _ = width;
    line
}

/// True when the secrets of this request are shown (F7).
fn revealed(state: &AppState, open: &OpenRequest) -> bool {
    state.revealed.as_deref() == Some(open.path.as_path())
}

/// One field: the label, and its value. A secret value is masked. The field under the cursor
/// shows the text of its edit, with the cursor reversed.
fn field_line(
    open: &OpenRequest,
    field: &FieldDescriptor,
    focused: bool,
    state: &AppState,
    catalog: &I18nCatalog,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let label = text::fit(catalog.get(field.label_key), LABEL_WIDTH);
    let room = width.saturating_sub(LABEL_WIDTH + 1);
    let mut spans = vec![Span::raw(format!("{label:<LABEL_WIDTH$} "))];
    if let (Some(input), true) = (&open.input, focused) {
        spans.extend(input_line(input, &state.redactor, room, theme));
        return Line::from(spans);
    }
    let raw = open.text_of(field);
    let secret = field.secret && !raw.is_empty() && !revealed(state, open);
    if field.kind == FieldKind::KeyValueList {
        if open.entry_count(field) == 0 {
            let key = key_of(Command::EditorAdd);
            let hint = catalog.format("tui.editor.empty_list", &[("key", key.as_str())]);
            spans.push(quiet(text::fit(&hint, room), focused, theme));
        }
    } else if secret {
        spans.push(Span::raw(MASK.repeat(raw.chars().count())));
    } else {
        // A choice has a mark, so it does not look like a text field.
        let choice = matches!(field.kind, FieldKind::Choice { .. });
        let shown = text::line(&state.redactor, &raw, room.saturating_sub(2));
        if choice {
            let style = if focused {
                ratatui::style::Style::new()
            } else {
                theme.tone(Tone::Info)
            };
            spans.push(Span::styled(shown, style.add_modifier(Modifier::BOLD)));
            spans.push(quiet(" ▾".to_owned(), focused, theme));
        } else {
            spans.extend(colored(&shown, focused, theme));
        }
    }
    Line::from(spans)
}

/// A secondary text. On the selection, it keeps the colors of the selection.
fn quiet(content: String, focused: bool, theme: &Theme) -> Span<'static> {
    if focused {
        Span::raw(content)
    } else {
        Span::styled(content, theme.dim())
    }
}

/// A value with colored variables. On the selection, it keeps the colors of the selection.
fn colored(value: &str, focused: bool, theme: &Theme) -> Vec<Span<'static>> {
    if focused {
        vec![Span::raw(value.to_owned())]
    } else {
        value_spans(value, theme)
    }
}

/// One entry of a list: its choice key, its name, and its value. A disabled entry says so, and a
/// sensitive value is masked (FR-059).
#[allow(clippy::too_many_arguments)]
fn entry_line(
    open: &OpenRequest,
    field: &FieldDescriptor,
    index: usize,
    focused: bool,
    state: &AppState,
    width: usize,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Line<'static> {
    let Some(parts) = open.entry_parts(field, index) else {
        return Line::raw(String::new());
    };
    let marker = if parts.disabled {
        format!("{} ", catalog.get("tui.editor.entry_off"))
    } else {
        String::new()
    };
    let choice = parts
        .choice
        .map(|choice| format!("{choice} "))
        .unwrap_or_default();
    let name = text::line(&state.redactor, &parts.name, width);
    let prefix = format!("  {marker}{choice}");
    let used = prefix.width() + name.width() + 2;
    let mut spans = if focused {
        vec![Span::raw(prefix), Span::raw(name), Span::raw(": ")]
    } else {
        vec![
            Span::styled(prefix, theme.dim()),
            Span::styled(name, theme.tone(Tone::Name)),
            Span::styled(": ", theme.dim()),
        ]
    };
    let room = width.saturating_sub(used);
    if let (Some(input), true) = (&open.input, focused) {
        spans.extend(input_line(input, &state.redactor, room, theme));
        return Line::from(spans);
    }
    let value = if field.secret && !revealed(state, open) {
        MASK.repeat(parts.value.chars().count())
    } else {
        state
            .redactor
            .header(&parts.name, &parts.value)
            .into_owned()
    };
    let value = text::line(&state.redactor, &value, room);
    if parts.disabled {
        spans.push(quiet(value, focused, theme));
    } else {
        spans.extend(colored(&value, focused, theme));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_keeps_the_selection_visible() {
        assert_eq!(window_start(30, 0, 100, 10), 21);
        assert_eq!(window_start(3, 20, 100, 10), 3);
        assert_eq!(window_start(50, 40, 100, 10), 41);
        assert_eq!(window_start(9, 0, 5, 10), 0);
    }
}
