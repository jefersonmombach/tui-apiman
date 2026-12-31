//! Draws the list of the values of a choice, next to its field (FR-119).

use std::borrow::Cow;

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use super::editor::LABEL_WIDTH;
use super::layout::{HitTarget, LayoutCache, centered};
use super::parts;
use super::preferences_form::VALUE_COLUMN;
use super::theme::Theme;
use crate::app::choices::{ChoiceList, Source};
use crate::app::{AppState, EntryPart, window_start};
use crate::text;

/// The columns of a row before its value: the pointer, the mark, and a space.
const MARKS: usize = 3;

/// Draws the list below its field, or above it when the space below is too small.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    list: &ChoiceList,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    let name = |option: &Option<Cow<'static, str>>| match option {
        Some(value) => value.clone().into_owned(),
        None => catalog.get("tui.choice.none").to_owned(),
    };
    let title = catalog.get(list.label_key);
    let widest = list.options.iter().map(|option| name(option).width()).max();
    // The border has two columns, and the title has a space on both sides.
    let width = (widest.unwrap_or(0) + MARKS + 3).max(title.width() + 4);
    let width = u16::try_from(width).unwrap_or(u16::MAX).min(area.width);
    let rows = u16::try_from(list.options.len()).unwrap_or(u16::MAX);
    let height = rows.saturating_add(2).min(area.height);
    let place = match anchor(state, list, cache) {
        Some(field) => {
            let below = field.y + 1;
            let y = if below + height <= area.bottom() {
                below
            } else if field.y >= area.y + height {
                field.y - height
            } else {
                area.bottom() - height
            };
            let x = field.x.min(area.right().saturating_sub(width));
            Rect::new(x, y, width, height)
        }
        // The field is not on the screen.
        None => centered(area, width, height),
    };
    cache.push(area, HitTarget::DialogBackground);
    cache.push(place, HitTarget::ScrollArea);
    let title = text::fit(title, usize::from(width.saturating_sub(4)));
    let inner = parts::popup(frame, place, &title, theme);
    frame.buffer_mut().set_style(inner, theme.paper());
    let height = usize::from(inner.height);
    let first = window_start(list.cursor, 0, list.options.len(), height);
    let shown = list.options.iter().enumerate().skip(first).take(height);
    for (y, (index, option)) in (inner.y..).zip(shown) {
        let row = Rect::new(inner.x, y, inner.width, 1);
        let pointer = if index == list.cursor { ">" } else { " " };
        let mark = if list.current == Some(index) {
            "*"
        } else {
            " "
        };
        if index == list.cursor {
            frame.buffer_mut().set_style(row, theme.selected());
        }
        let line = format!("{pointer}{mark} {}", name(option));
        let line = Line::raw(text::fit(&line, usize::from(row.width)));
        frame.render_widget(Paragraph::new(line), row);
        cache.push(row, HitTarget::Button(index));
    }
}

/// The place of the value on the screen. The editor or the form is drawn before, so its regions are
/// known.
fn anchor(state: &AppState, list: &ChoiceList, cache: &LayoutCache) -> Option<Rect> {
    if let Source::Preference(row) = list.source {
        return find(cache, HitTarget::Button(row), VALUE_COLUMN);
    }
    let open = state.workspace.as_ref()?.open.as_ref()?;
    let (target, indent) = match open.list_entry {
        Some(entry) => {
            let part = EntryPart::Choice;
            let field = open.field;
            (HitTarget::ListEntry { field, entry, part }, 0)
        }
        None => (HitTarget::Field(open.field), LABEL_WIDTH as u16 + 1),
    };
    find(cache, target, indent)
}

fn find(cache: &LayoutCache, target: HitTarget, indent: u16) -> Option<Rect> {
    let (row, _) = cache.regions.iter().rev().find(|(_, t)| *t == target)?;
    Some(Rect {
        x: row.x + indent,
        ..*row
    })
}
