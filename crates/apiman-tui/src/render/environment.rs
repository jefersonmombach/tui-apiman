//! Draws the environment selector: a list of the environments, the one in use marked (FR-015).
//! The names are user text, so they pass through `text::line`.

use apiman_core::i18n::I18nCatalog;
use apiman_core::redact::Redactor;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::layout::{HitTarget, LayoutCache, centered};
use super::parts;
use super::theme::Theme;
use crate::app::window_start;
use crate::text;

/// The width of the selector, before the screen cuts it.
const WIDTH: u16 = 56;

/// Draws the selector in the middle of the screen. The first choice is no environment.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    choices: &[Option<String>],
    cursor: usize,
    current: Option<&str>,
    redactor: &Redactor,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.push(area, HitTarget::DialogBackground);
    let height = (choices.len() as u16 + 4).min(area.height);
    let box_area = centered(area, WIDTH, height);
    let inner = parts::popup(
        frame,
        box_area,
        catalog.get("tui.prompt.environment.title"),
        theme,
    );
    let width = usize::from(inner.width);
    let mut lines = vec![Line::raw(text::fit(
        catalog.get("tui.prompt.environment.text"),
        width,
    ))];
    let list = Rect {
        y: inner.y.saturating_add(1),
        height: inner.height.saturating_sub(1),
        ..inner
    };
    frame.buffer_mut().set_style(list, theme.paper());
    // A long list scrolls with the selection.
    let height = usize::from(list.height);
    let first = window_start(cursor, 0, choices.len(), height);
    for (index, choice) in choices.iter().enumerate().skip(first).take(height) {
        let name = match choice {
            Some(name) => text::line(redactor, name, width.saturating_sub(4)),
            None => text::fit(
                catalog.get("tui.status.no_environment"),
                width.saturating_sub(4),
            ),
        };
        let mark = if current == choice.as_deref() {
            "*"
        } else {
            " "
        };
        let pointer = if index == cursor { ">" } else { " " };
        let line = Line::raw(format!("{pointer}{mark} {name}"));
        lines.push(line);
        let row = Rect {
            y: list.y.saturating_add((index - first) as u16),
            height: 1,
            ..list
        };
        cache.push(row, HitTarget::Button(index));
        if index == cursor {
            frame.buffer_mut().set_style(row, theme.selected());
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}
