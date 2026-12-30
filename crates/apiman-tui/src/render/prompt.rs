//! Draws the one-line prompt for a folder path (FR-072). The typed text is user input, so it
//! passes through `text::line`, the one place where untrusted text becomes screen text.

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::{Clear, Paragraph};

use super::layout::{HitTarget, LayoutCache, centered};
use super::theme::Theme;
use crate::input::text_input::TextInput;
use crate::text;

/// The width and the height of the prompt, before the screen cuts them.
const WIDTH: u16 = 64;
const HEIGHT: u16 = 5;

/// Draws the prompt in the middle of the screen. Its region is the whole screen, so a click
/// outside it has no effect.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    input: &TextInput,
    redactor: &apiman_core::redact::Redactor,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.push(area, HitTarget::DialogBackground);
    let box_area = centered(area, WIDTH, HEIGHT);
    frame.render_widget(Clear, box_area);
    let block = theme.panel(catalog.get("tui.prompt.collection.title"), true);
    let inner = block.inner(box_area);
    frame.render_widget(block, box_area);
    let width = usize::from(inner.width);
    let body = format!(
        "{}\n{}",
        text::fit(catalog.get("tui.prompt.collection.text"), width),
        text::line(redactor, &input.text(), width)
    );
    frame.render_widget(Paragraph::new(body), inner);
}
