//! Draws the one-line prompt for a folder path (FR-072). The typed text is user input, so it
//! passes through `text::line`, the one place where untrusted text becomes screen text.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::layout::{HitTarget, LayoutCache, centered};
use super::parts;
use super::theme::Theme;
use crate::input::text_input::TextInput;
use crate::text;

/// The width and the height of the prompt, before the screen cuts them.
const WIDTH: u16 = 64;
const HEIGHT: u16 = 5;

/// Draws the prompt in the middle of the screen. Its region is the whole screen, so a click
/// outside it has no effect. The title and the hint are catalog texts; the typed text is not.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    hint: &str,
    input: &TextInput,
    redactor: &apiman_core::redact::Redactor,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.push(area, HitTarget::DialogBackground);
    let box_area = centered(area, WIDTH, HEIGHT);
    let inner = parts::popup(frame, box_area, title, theme);
    let width = usize::from(inner.width);
    let field = Rect {
        y: inner.y.saturating_add(1),
        height: 1,
        ..inner
    };
    frame
        .buffer_mut()
        .set_style(field.intersection(inner), theme.editing());
    let lines = vec![
        Line::raw(text::fit(hint, width)),
        parts::input_line(input, redactor, width, theme),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}
