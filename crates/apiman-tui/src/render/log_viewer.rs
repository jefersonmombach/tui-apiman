//! Draws the log viewer. It draws only the visible entries, and each line is sanitized (FR-046,
//! FR-088).

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};

use super::parts;
use super::theme::{Theme, Tone};
use crate::log::{Level, Logger};
use crate::text;

/// Draws the entries that fit in the area. `scroll` is the number of newer entries below them. It
/// returns the height of the list.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    logger: &Logger,
    scroll: usize,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> usize {
    frame.render_widget(Clear, area);
    let inner = parts::window(frame, area, catalog.get("tui.panel.log"), true, theme);
    frame.buffer_mut().set_style(inner, theme.canvas());

    let rows = usize::from(inner.height);
    let width = usize::from(inner.width);
    let total = logger.entries().len();
    let first = total.saturating_sub(rows).saturating_sub(scroll);
    let lines: Vec<Line<'static>> = logger
        .entries()
        .skip(first)
        .take(rows)
        .map(|entry| {
            let style = match entry.level {
                Level::Error => theme.canvas_tone(Tone::Bad),
                Level::Warning => theme.canvas_tone(Tone::Warn),
                Level::Info => theme.canvas(),
            };
            Line::styled(text::fit(&text::sanitize(&entry.line()), width), style)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
    rows
}
