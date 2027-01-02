//! Draws the request editor in the request panel (FR-013, FR-022, FR-042, FR-059). It draws the
//! tabs, the visible fields, and the entries of a list. The rows that are not on the screen are
//! not copied, so a long list costs the same to draw as a short one.

use std::ops::Range;

use apiman_core::auth::is_secret_parameter;
use apiman_core::i18n::I18nCatalog;
use apiman_core::protocol::{FieldDescriptor, FieldKind, FieldStore};
use apiman_core::redact::Redactor;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::hints::key_of;
use super::layout::{HitTarget, LayoutCache};
use super::parts::{cursor_line, input_line, text_row, value_spans};
use super::theme::{Theme, Tone};
use super::token::{RowKind, push_targets, rows as token_rows};
use crate::app::{AppState, EntryPart, Focus, OpenRequest, secrets, token, window_start};
use crate::input::keys::Command;
use crate::input::text_input::{MASK, only_variables};
use crate::text;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// The width of the field labels. A longer label is cut.
pub(super) const LABEL_WIDTH: usize = 14;
/// The columns before a list entry.
const ENTRY_INDENT: usize = 2;

/// The rows below the label of a field. A long text shows a row for each of its lines while the
/// user types.
fn rows_below(open: &OpenRequest, field: &FieldDescriptor, focused: bool) -> usize {
    match &open.input {
        Some(input) if focused && !input.single_line() => input.display_lines().len(),
        _ => open.sub_rows(field),
    }
}

/// The row of the cursor, and the number of rows. Row 0 is the tab line.
fn selection_and_total(open: &OpenRequest, fields: &[&FieldDescriptor]) -> (usize, usize) {
    let mut row = 1;
    let mut selected = 0;
    for (index, field) in fields.iter().enumerate() {
        let focused = index == open.field;
        let below = rows_below(open, field, focused);
        if focused {
            let line = match &open.input {
                Some(input) if !input.single_line() => Some(input.cursor().0),
                _ => open.list_entry,
            };
            selected = row + line.map_or(0, |line| line.min(below.saturating_sub(1)) + 1);
            // The first field shows the tabs above it.
            if selected == 1 {
                selected = 0;
            }
        }
        row += 1 + below;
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
    let Some(tabs) = open.document.tabs(&state.registry) else {
        return draw_notice(frame, area, catalog.get("tui.notice.no_descriptor"));
    };
    let fields = open.visible_fields(tabs);
    let height = usize::from(area.height);
    let width = usize::from(area.width);
    let (mut selected, mut total) = selection_and_total(open, &fields);
    let on_token = token::on_row(state);
    let token_rows = token::visible(state).map_or_else(Vec::new, |section| {
        token_rows(section, width, on_token, catalog, theme)
    });
    let first_token_row = total;
    total += token_rows.len();
    if on_token {
        // The buttons below the access token are also visible.
        selected = total - 1;
    }
    let start = window_start(selected, state.view.editor_top, total, height);
    let end = start + height;
    cache.view.editor = height;
    cache.view.editor_top = start;
    let context = Context {
        open,
        catalog,
        theme,
        width,
        // F7 shows the secrets of the request, so nothing of it is masked then.
        revealed: revealed(state, open),
        redactor: if revealed(state, open) {
            &secrets::redactor(&[])
        } else {
            &state.redactor
        },
        focused: state.focus == Focus::Editor,
    };

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(height);
    if start == 0 {
        push_tab_targets(cache, area, tabs, catalog);
        lines.push(tab_line(open, tabs, catalog, theme));
    }
    let mut row = 1;
    for (index, field) in fields.iter().enumerate() {
        if row >= end {
            break;
        }
        let selected = index == open.field;
        let below = rows_below(open, field, selected);
        let place = |row: usize| Rect::new(area.x, area.y + (row - start) as u16, area.width, 1);
        if row >= start {
            cache.push(place(row), HitTarget::Field(index));
            // The rows below have the text, so the label row of a list has no field.
            let focused = selected && open.list_entry.is_none() && !(below > 0 && editing(open));
            if focused || below == 0 {
                paint_row(frame, place(row), LABEL_WIDTH + 1, focused, &context);
            }
            lines.push(field_line(&context, field, focused, below));
        }
        row += 1;
        if field.kind == FieldKind::KeyValueList {
            for entry in start.saturating_sub(row)..below.min(end.saturating_sub(row)) {
                let focused = selected && open.list_entry == Some(entry);
                let line_area = place(row + entry);
                paint_row(frame, line_area, ENTRY_INDENT, focused, &context);
                let line = entry_line(&context, field, entry, focused);
                push_entry_targets(cache, line_area, index, entry, &line);
                lines.push(line);
            }
        } else if below > 0 {
            let shown = start.saturating_sub(row)..below.min(end.saturating_sub(row));
            let texts = text_lines(&context, field, selected, shown.clone());
            for (line, text) in shown.zip(texts) {
                let focused = selected
                    && match &open.input {
                        Some(input) => input.cursor().0 == line,
                        None => open.list_entry == Some(line),
                    };
                let line_area = place(row + line);
                paint_row(frame, line_area, ENTRY_INDENT, focused, &context);
                let target = HitTarget::ListEntry {
                    field: index,
                    entry: line,
                    part: EntryPart::Value,
                };
                cache.push(line_area, target);
                lines.push(text);
            }
        }
        row += below;
    }
    let skipped = start.saturating_sub(first_token_row);
    let rest = height.saturating_sub(lines.len());
    for token_row in token_rows.into_iter().skip(skipped).take(rest) {
        let place = Rect::new(area.x, area.y + lines.len() as u16, area.width, 1);
        if matches!(token_row.kind, RowKind::Access) {
            paint_row(frame, place, LABEL_WIDTH + 1, on_token, &context);
        }
        push_targets(cache, place, &token_row, fields.len());
        lines.push(token_row.line);
    }
    frame.render_widget(Paragraph::new(lines), area);
}

/// What each row of the editor needs.
struct Context<'a> {
    open: &'a OpenRequest,
    catalog: &'a I18nCatalog,
    theme: &'a Theme,
    width: usize,
    revealed: bool,
    redactor: &'a Redactor,
    /// True when the panel has the focus.
    focused: bool,
}

fn editing(open: &OpenRequest) -> bool {
    open.input.is_some()
}

/// The click targets of an entry: the row, and its choice and name.
fn push_entry_targets(
    cache: &mut LayoutCache,
    row: Rect,
    field: usize,
    entry: usize,
    line: &Line<'_>,
) {
    let target = |part| HitTarget::ListEntry { field, entry, part };
    cache.push(row, target(EntryPart::Value));
    let mut column = row.x;
    for (span, part) in line.spans.iter().zip(ENTRY_PARTS) {
        let width = u16::try_from(span.width()).unwrap_or(u16::MAX);
        if let Some(part) = part {
            let area = Rect::new(column, row.y, width, 1).intersection(row);
            cache.push(area, target(part));
        }
        column = column.saturating_add(width);
    }
}

/// The parts of the first spans of an entry row: the mark, the choice, the name, and the colon.
const ENTRY_PARTS: [Option<EntryPart>; 4] =
    [None, Some(EntryPart::Choice), Some(EntryPart::Name), None];

/// The visible lines of a long text. The line of the cursor shows the cursor.
fn text_lines(
    context: &Context<'_>,
    field: &FieldDescriptor,
    selected: bool,
    shown: Range<usize>,
) -> Vec<Line<'static>> {
    let room = context.width.saturating_sub(ENTRY_INDENT);
    let indented = |mut line: Line<'static>| {
        line.spans.insert(0, Span::raw(" ".repeat(ENTRY_INDENT)));
        line
    };
    if let (Some(input), true) = (&context.open.input, selected) {
        let (line, column) = input.cursor();
        let texts = input.display_lines();
        return shown
            .map(|index| {
                let text = &texts[index];
                indented(if index == line {
                    let before: String = text.graphemes(true).take(column).collect();
                    cursor_line(text, &before, context.redactor, room, context.theme)
                } else {
                    Line::raw(text::line(context.redactor, text, room))
                })
            })
            .collect();
    }
    let text = context.open.text_ref(field);
    let mut start = 0;
    let mut lines = Vec::new();
    for (index, line) in text.split('\n').enumerate().take(shown.end) {
        if index >= shown.start {
            let shown = if field.secret && !context.revealed && !only_variables(line) {
                MASK.repeat(line.chars().count().min(room))
            } else {
                let end = start + line.strip_suffix('\r').unwrap_or(line).len();
                text_row(context.redactor, text, start..end, room)
            };
            let focused = selected && context.open.list_entry == Some(index);
            lines.push(indented(Line::from(colored(
                &shown,
                focused,
                context.theme,
            ))));
        }
        start += line.len() + 1;
    }
    lines
}

/// Paints one row: the value on paper after `indent` columns, the row under the cursor with the
/// selection, and the row of an edit with the color of an edit.
fn paint_row(frame: &mut Frame, row: Rect, indent: usize, focused: bool, context: &Context<'_>) {
    let theme = context.theme;
    let indent = u16::try_from(indent).unwrap_or(row.width).min(row.width);
    let value = Rect {
        x: row.x + indent,
        width: row.width - indent,
        ..row
    };
    let buffer = frame.buffer_mut();
    if !focused {
        buffer.set_style(value, theme.paper());
    } else if editing(context.open) {
        buffer.set_style(row, theme.selected());
        // The value resets the selection first, because a style only adds to a cell.
        for position in value.positions() {
            buffer[position].set_style(ratatui::style::Style::reset());
        }
        buffer.set_style(value, theme.editing());
    } else {
        buffer.set_style(row, theme.selection(context.focused));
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
    Line::from(spans)
}

/// True when the secrets of this request are shown (F7).
fn revealed(state: &AppState, open: &OpenRequest) -> bool {
    state.revealed.as_deref() == Some(open.path.as_path())
}

/// One field: the label, and its value. A secret value is masked. The field under the cursor
/// shows the text of its edit, with the cursor reversed. A list and a long text have their
/// content in the `below` rows after this one.
fn field_line(
    context: &Context<'_>,
    field: &FieldDescriptor,
    focused: bool,
    below: usize,
) -> Line<'static> {
    let Context {
        open,
        catalog,
        theme,
        ..
    } = context;
    let label = text::fit(catalog.get(field.label_key), LABEL_WIDTH);
    let room = context.width.saturating_sub(LABEL_WIDTH + 1);
    let pad = " ".repeat((LABEL_WIDTH + 1).saturating_sub(label.width()));
    let mut spans = vec![Span::raw(label + &pad)];
    if below > 0 {
        return Line::from(spans);
    }
    if let (Some(input), true) = (&open.input, focused) {
        spans.extend(input_line(input, context.redactor, room, theme));
        return Line::from(spans);
    }
    if field.kind == FieldKind::KeyValueList {
        let key = key_of(Command::EditorAdd);
        let hint = catalog.format("tui.editor.empty_list", &[("key", key.as_str())]);
        spans.push(quiet(text::fit(&hint, room), focused, theme));
        return Line::from(spans);
    }
    if let Some(default) = open.default_of(field) {
        let mark = catalog.get("tui.editor.default");
        let shown = text::fit(&format!("{default} {mark}"), room);
        spans.push(quiet(shown, focused, theme));
        return Line::from(spans);
    }
    let prefix = field.store == FieldStore::TokenPrefix;
    if prefix && open.excluded(field) {
        return Line::from(spans);
    }
    let raw = open.text_ref(field);
    if prefix && raw.is_empty() {
        let none = text::fit(catalog.get("tui.editor.empty_prefix"), room);
        spans.push(quiet(none, focused, theme));
        return Line::from(spans);
    }
    if field.secret && !context.revealed && !only_variables(raw) {
        spans.push(Span::raw(MASK.repeat(raw.chars().count().min(room))));
        return Line::from(spans);
    }
    let shown = text_row(context.redactor, raw, 0..raw.len(), room.saturating_sub(2));
    // A choice has a mark, so it does not look like a text field.
    if let FieldKind::Choice { .. } = field.kind {
        let style = if focused {
            Style::new()
        } else {
            theme.tone(Tone::Info)
        };
        spans.push(Span::styled(shown, style.add_modifier(Modifier::BOLD)));
        spans.push(quiet(" ▾".to_owned(), focused, theme));
    } else {
        spans.extend(colored(&shown, focused, theme));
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
/// sensitive value is masked (FR-059). The part that an edit changes is underlined. The first
/// spans have the order of `ENTRY_PARTS`.
fn entry_line(
    context: &Context<'_>,
    field: &FieldDescriptor,
    index: usize,
    focused: bool,
) -> Line<'static> {
    let Context {
        open,
        catalog,
        theme,
        redactor,
        width,
        ..
    } = context;
    let Some(parts) = open.entry_parts(field, index) else {
        return Line::raw(String::new());
    };
    let marker = if parts.disabled {
        format!("  {} ", catalog.get("tui.editor.entry_off"))
    } else {
        "  ".to_owned()
    };
    let choice = parts.choice.map_or(String::new(), |choice| {
        text::line(redactor, &format!("{choice} "), *width)
    });
    let style = |part, plain: Style| match focused {
        // An empty value has no text to underline.
        true if part == open.part => Style::new().add_modifier(Modifier::UNDERLINED),
        true => Style::new(),
        false => plain,
    };
    let used = marker.width() + choice.width();
    let mut spans = vec![
        Span::styled(marker, if focused { Style::new() } else { theme.dim() }),
        Span::styled(choice, style(EntryPart::Choice, theme.dim())),
    ];
    let input = open.input.as_ref().filter(|_| focused);
    if let (Some(input), EntryPart::Name) = (input, open.part) {
        let room = width.saturating_sub(used);
        spans.extend(input_line(input, redactor, room, theme));
        return Line::from(spans);
    }
    let name = text::line(redactor, &parts.name, width.saturating_sub(used + 2));
    let room = width.saturating_sub(used + name.width() + 2);
    spans.push(Span::styled(
        name,
        style(EntryPart::Name, theme.tone(Tone::Name)),
    ));
    let colon = if focused { Style::new() } else { theme.dim() };
    spans.push(Span::styled(": ", colon));
    if let Some(input) = input {
        spans.extend(input_line(input, redactor, room, theme));
        return Line::from(spans);
    }
    let value = if context.revealed || only_variables(&parts.value) {
        text::line(redactor, &parts.value, room)
    } else if field.secret || (field.credential_names && is_secret_parameter(&parts.name)) {
        MASK.repeat(parts.value.chars().count().min(room))
    } else {
        text::line(redactor, &redactor.header(&parts.name, &parts.value), room)
    };
    if focused {
        spans.push(Span::styled(value, style(EntryPart::Value, Style::new())));
    } else if parts.disabled {
        spans.push(quiet(value, false, theme));
    } else {
        spans.extend(colored(&value, false, theme));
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
