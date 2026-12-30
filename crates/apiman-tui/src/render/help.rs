//! The help overlay: the keys of the global and outside contexts, with their actions (F1).

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};

use super::layout::{HitTarget, LayoutCache};
use super::theme::Theme;
use crate::input::keys::{BINDINGS, Context, label};
use crate::text;

/// Draws the help list over the whole screen. Each row has the key and its action.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.push(area, HitTarget::DialogBackground);
    frame.render_widget(Clear, area);
    let block = theme.panel(catalog.get("tui.panel.help"), true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = usize::from(inner.width);
    let lines: Vec<Line<'static>> = BINDINGS
        .iter()
        .filter(|binding| matches!(binding.context, Context::Global | Context::Outside))
        .map(|binding| {
            let row = format!(
                "{:<12} {}",
                label(binding.code, binding.modifiers),
                catalog.get(binding.help_key)
            );
            Line::raw(text::fit(&text::sanitize(&row), width))
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}
