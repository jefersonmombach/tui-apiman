//! Draws the log viewer. It draws only the visible entries, and each line is sanitized (FR-046,
//! FR-088).

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};

use super::theme::Theme;
use crate::log::Logger;
use crate::text;

/// Draws the newest entries that fit in the area.
pub fn draw(frame: &mut Frame, area: Rect, logger: &Logger, catalog: &I18nCatalog, theme: &Theme) {
    frame.render_widget(Clear, area);
    let block = theme.panel(catalog.get("tui.panel.log"), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = usize::from(inner.height);
    let width = usize::from(inner.width);
    let entries: Vec<&crate::log::LogEntry> = logger.entries().collect();
    let first = entries.len().saturating_sub(rows);
    let lines: Vec<Line<'static>> = entries[first..]
        .iter()
        .map(|entry| Line::raw(text::fit(&text::sanitize(&entry.line()), width)))
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}
