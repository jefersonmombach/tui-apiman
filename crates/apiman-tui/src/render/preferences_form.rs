//! Draws the preferences form (FR-056): the label on the form, and the value on paper.

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::layout::{HitTarget, LayoutCache, centered};
use super::parts;
use super::theme::Theme;
use crate::preferences::{FORM_ROWS, Preferences};
use crate::text;

/// The name keys of the rows, in their order.
const ROW_KEYS: [&str; FORM_ROWS] = [
    "tui.pref.language",
    "tui.pref.clipboard",
    "tui.pref.color",
    "tui.pref.mouse",
    "tui.pref.ram_limit",
    "tui.pref.run_size_limit",
];

/// Draws the form in the middle of the screen. Its region is the whole screen.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    draft: &Preferences,
    focused_row: usize,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.push(area, HitTarget::DialogBackground);
    let box_area = centered(area, 64, 12);
    let inner = parts::popup(frame, box_area, catalog.get("tui.panel.preferences"), theme);

    let width = usize::from(inner.width);
    let lines: Vec<Line<'static>> = ROW_KEYS
        .iter()
        .enumerate()
        .map(|(row, key)| {
            let label = catalog.get(key);
            let value = draft.value_text(row, catalog);
            let line = text::fit(&text::sanitize(&format!("{label:<24} {value}")), width);
            let area = Rect::new(inner.x, inner.y + row as u16, inner.width, 1);
            let area = area.intersection(inner);
            cache.push(area, HitTarget::Button(row));
            if row == focused_row {
                frame.buffer_mut().set_style(area, theme.selected());
            } else {
                let value = Rect {
                    x: area.x + 25,
                    width: area.width.saturating_sub(25),
                    ..area
                };
                frame.buffer_mut().set_style(value, theme.paper());
            }
            Line::raw(line)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}
