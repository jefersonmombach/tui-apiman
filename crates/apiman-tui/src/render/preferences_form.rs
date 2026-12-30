//! Draws the preferences form (FR-056). The focused row uses reversed text.

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};

use super::layout::{HitTarget, LayoutCache, centered};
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
    frame.render_widget(Clear, box_area);
    let block = theme.panel(catalog.get("tui.panel.preferences"), true);
    let inner = block.inner(box_area);
    frame.render_widget(block, box_area);

    let width = usize::from(inner.width);
    let lines: Vec<Line<'static>> = ROW_KEYS
        .iter()
        .enumerate()
        .map(|(row, key)| {
            let label = catalog.get(key);
            let value = draft.value_text(row);
            let line = text::fit(&text::sanitize(&format!("{label:<24} {value}")), width);
            if row == focused_row {
                Line::styled(line, theme.selected())
            } else {
                Line::raw(line)
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}
