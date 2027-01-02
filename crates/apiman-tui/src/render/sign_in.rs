//! Draws the sign-in dialog (workspace-ui.md, "Sign-in dialog").

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use super::hints::key_of;
use super::layout::{HitTarget, LayoutCache, centered};
use super::parts;
use super::theme::{Theme, Tone};
use crate::app::AppState;
use crate::app::sign_in::{Listening, SignInAttempt};
use crate::input::keys::Command;
use crate::text;

/// The largest width of the dialog.
const WIDTH: u16 = 76;
/// The rows of the dialog without the address: two texts, the label, the field, the error, the
/// buttons, and the empty rows between them.
const FIXED_ROWS: u16 = 10;

/// The buttons in the order of `HitTarget::Button`.
pub const BUTTONS: [(Command, &str); 3] = [
    (Command::SignInCopy, "tui.sign_in.copy"),
    (Command::SignInConfirm, "tui.sign_in.continue"),
    (Command::SignInCancel, "tui.sign_in.cancel"),
];

pub fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    attempt: &SignInAttempt,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    cache.push(area, HitTarget::DialogBackground);
    let width = WIDTH.min(area.width);
    let columns = usize::from(width.saturating_sub(2)).max(1);
    let address = wrapped(&text::sanitize(&attempt.shown), columns);
    let total = u16::try_from(address.len()).unwrap_or(u16::MAX);
    let height = total.saturating_add(FIXED_ROWS + 2).min(area.height);
    let inner = parts::popup(
        frame,
        centered(area, width, height),
        catalog.get("tui.sign_in.title"),
        theme,
    );
    let shown = usize::from(inner.height.saturating_sub(FIXED_ROWS).max(1));
    cache.view.sign_in = shown;
    cache.view.sign_in_total = address.len();
    let row = |offset: usize, height: u16| {
        let offset = u16::try_from(offset).unwrap_or(u16::MAX);
        let y = inner.y.saturating_add(offset);
        Rect { y, height, ..inner }.intersection(inner)
    };

    let line = |text: &str| Line::raw(text::line(&state.redactor, text, columns));
    let listening = match attempt.listening {
        Listening::Waiting => "tui.sign_in.waiting",
        Listening::External => "tui.sign_in.external",
        Listening::PortInUse => "tui.sign_in.port_in_use",
    };
    let listening = catalog.format(listening, &[("address", &attempt.callback)]);
    let head = vec![line(catalog.get("tui.sign_in.text")), line(&listening)];
    frame.render_widget(Paragraph::new(head), row(0, 2));
    let first = attempt.scroll.min(address.len().saturating_sub(shown));
    let rows = address.into_iter().skip(first).take(shown).map(Line::raw);
    let place = row(3, shown as u16);
    frame.render_widget(Paragraph::new(rows.collect::<Vec<_>>()), place);

    frame.render_widget(
        Paragraph::new(line(catalog.get("tui.sign_in.paste"))),
        row(shown + 4, 1),
    );
    let field = row(shown + 5, 1);
    frame.buffer_mut().set_style(field, theme.editing());
    let input = parts::input_line(&attempt.input, &state.redactor, columns, theme);
    frame.render_widget(Paragraph::new(input), field);
    if let Some(error) = &attempt.error {
        let message = text::line(&state.redactor, &error.translate(catalog), columns * 2);
        let error = Paragraph::new(Span::styled(message, theme.tone(Tone::Bad)));
        frame.render_widget(error.wrap(Wrap { trim: true }), row(shown + 6, 2));
    }
    draw_buttons(frame, row(shown + 9, 1), catalog, theme, cache);
}

fn draw_buttons(
    frame: &mut Frame,
    area: Rect,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    let mut spans = Vec::new();
    let mut column = area.x;
    for (index, (command, name)) in BUTTONS.into_iter().enumerate() {
        let key = format!(" {} ", key_of(command));
        let name = format!(" {} ", text::sanitize(catalog.get(name)));
        let width = u16::try_from(key.width() + name.width()).unwrap_or(u16::MAX);
        let place = Rect::new(column, area.y, width, 1).intersection(area);
        cache.push(place, HitTarget::Button(index));
        spans.push(Span::styled(key, theme.button_on()));
        spans.push(Span::styled(name, theme.button()));
        spans.push(Span::raw(" "));
        column = column.saturating_add(width).saturating_add(1);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// The rows of an address. It has no spaces, so it breaks at each column.
fn wrapped(address: &str, columns: usize) -> Vec<String> {
    let mut rows = vec![String::new()];
    let mut used = 0;
    for character in address.chars() {
        let width = character.to_string().width();
        if used + width > columns {
            rows.push(String::new());
            used = 0;
        }
        if let Some(row) = rows.last_mut() {
            row.push(character);
        }
        used += width;
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_uses_as_many_rows_as_it_needs() {
        assert_eq!(wrapped("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrapped("abc", 3), ["abc"]);
        assert_eq!(wrapped("", 3), [""]);
    }
}
