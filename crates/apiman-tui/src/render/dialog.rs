//! Draws a confirmation dialog in the middle of the screen (workspace-ui.md, "Dialogs").

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};

use super::layout::{HitTarget, LayoutCache, centered};
use super::theme::Theme;
use crate::app::Dialog;
use crate::text;
use unicode_width::UnicodeWidthStr;

/// The width and the height of a dialog, before the screen cuts them.
const WIDTH: u16 = 52;
const HEIGHT: u16 = 8;

/// Draws the dialog. Its region is the whole screen, so a click outside it has no effect.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    dialog: &Dialog,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.push(area, HitTarget::DialogBackground);
    let box_area = centered(area, WIDTH, HEIGHT);
    frame.render_widget(Clear, box_area);
    let block = theme.panel(catalog.get(dialog.kind.title_key()), true);
    let inner = block.inner(box_area);
    frame.render_widget(block, box_area);

    let [text_area, choice_area] = ratatui::layout::Layout::vertical([
        ratatui::layout::Constraint::Min(0),
        ratatui::layout::Constraint::Length(1),
    ])
    .areas(inner);
    let mut content = text::sanitize(catalog.get(dialog.kind.text_key()));
    for message in &dialog.detail {
        content.push('\n');
        content.push_str(&text::sanitize(&message.translate(catalog)));
    }
    frame.render_widget(Paragraph::new(content).wrap(Wrap { trim: true }), text_area);

    let mut spans = Vec::new();
    let mut column = 0u16;
    for (index, choice) in dialog.kind.choices().iter().enumerate() {
        let label = format!(" {} ", catalog.get(choice.key()));
        let width = u16::try_from(label.width()).unwrap_or(u16::MAX);
        // Each button is a click target, so a click on it chooses it, as the key does.
        cache.push(
            Rect::new(choice_area.x + column, choice_area.y, width, 1),
            HitTarget::Button(index),
        );
        column = column.saturating_add(width).saturating_add(1);
        let style = if index == dialog.selected {
            theme.selected()
        } else {
            ratatui::style::Style::new()
        };
        spans.push(Span::styled(label, style));
        spans.push(Span::raw(" "));
    }
    let line = Line::from(spans);
    frame.render_widget(Paragraph::new(line), choice_area);
}
