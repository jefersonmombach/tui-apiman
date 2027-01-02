//! The help overlay: the keys of every context, grouped by the context, with their actions (F1,
//! `?`). It scrolls, and it draws only the rows that are on the screen (FR-028).

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::layout::{HitTarget, LayoutCache};
use super::parts;
use super::theme::{Theme, Tone};
use crate::app::Focus;
use crate::input::keys::{BINDINGS, Context, label};
use crate::text;
use unicode_width::UnicodeWidthStr;

/// The contexts in the order of the overlay, each with its title key.
const GROUPS: [(Context, &str); 13] = [
    (Context::Global, "tui.context.global"),
    (Context::Outside, "tui.context.outside"),
    (Context::Panel(Focus::Tree), "tui.context.tree"),
    (Context::Panel(Focus::Editor), "tui.context.editor"),
    (Context::Panel(Focus::Response), "tui.context.response"),
    (Context::Panel(Focus::Git), "tui.context.git"),
    (Context::Dialog, "tui.context.dialog"),
    (Context::SignIn, "tui.context.sign_in"),
    (Context::Form, "tui.context.form"),
    (Context::Name, "tui.context.name"),
    (Context::TextField, "tui.context.text"),
    (Context::LongText, "tui.context.long_text"),
    (Context::Help, "tui.context.help"),
];

/// Draws the help list over the whole screen, from the row `scroll`. Each group has a title, and
/// each key row has its key and its action.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    scroll: usize,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.push(area, HitTarget::DialogBackground);
    frame.render_widget(Clear, area);
    let inner = parts::window(frame, area, catalog.get("tui.panel.help"), true, theme);
    frame.buffer_mut().set_style(inner, theme.paper());
    let width = usize::from(inner.width);
    let rows = rows(catalog, theme, width);
    // The scroll stays inside the rows, so that the last row can always be read.
    let height = usize::from(inner.height);
    cache.view.help = height;
    cache.view.help_total = rows.len();
    let first = scroll.min(rows.len().saturating_sub(height));
    let visible: Vec<Line<'static>> = rows.into_iter().skip(first).take(height).collect();
    frame.render_widget(Paragraph::new(visible), inner);
}

/// Every row of the overlay: a title for each group, then the keys of the group.
fn rows(catalog: &I18nCatalog, theme: &Theme, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (context, title_key) in GROUPS {
        let keys: Vec<_> = BINDINGS
            .iter()
            .filter(|binding| binding.context == context)
            .collect();
        if keys.is_empty() {
            continue;
        }
        if !lines.is_empty() {
            lines.push(Line::raw(String::new()));
        }
        let title = text::fit(&text::sanitize(catalog.get(title_key)), width);
        lines.push(Line::styled(
            title,
            theme.tone(Tone::Folder).add_modifier(Modifier::BOLD),
        ));
        for binding in keys {
            let key = format!("{:<12} ", label(binding.code, binding.modifiers));
            let action = text::sanitize(catalog.get(binding.help_key));
            let action = text::fit(&action, width.saturating_sub(key.width()));
            lines.push(Line::from(vec![
                Span::styled(key, theme.tone(Tone::Name).add_modifier(Modifier::BOLD)),
                Span::raw(action),
            ]));
        }
    }
    lines
}
