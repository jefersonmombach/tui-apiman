//! Draws the token section below the fields of the authorization tab (workspace-ui.md,
//! "Authorization tab"). The texts are prepared in `app/token.rs`.

use apiman_core::i18n::I18nCatalog;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use super::editor::LABEL_WIDTH;
use super::hints::key_of;
use super::layout::{HitTarget, LayoutCache};
use super::theme::{Theme, Tone};
use crate::app::TokenButton;
use crate::app::secrets;
use crate::app::token::{ShownToken, TokenSection};
use crate::input::keys::Command;
use crate::text;

/// The buttons in their order, with their keys and their names.
const BUTTONS: [(TokenButton, Command, &str); 4] = [
    (
        TokenButton::Get,
        Command::Token(TokenButton::Get),
        "tui.token.button_get",
    ),
    (
        TokenButton::Refresh,
        Command::Token(TokenButton::Refresh),
        "tui.token.button_refresh",
    ),
    (
        TokenButton::Clear,
        Command::Token(TokenButton::Clear),
        "tui.token.button_clear",
    ),
    (
        TokenButton::Reveal,
        Command::Reveal,
        "tui.token.button_show",
    ),
];

/// One row of the section.
pub(super) struct TokenRow {
    pub line: Line<'static>,
    pub kind: RowKind,
}

pub(super) enum RowKind {
    /// A text that the user cannot select.
    Text,
    /// The access token. The cursor can be on it.
    Access,
    /// The buttons, with the column and the width of each one.
    Buttons(Vec<(TokenButton, u16, u16)>),
}

/// The rows of the section. `focused` is true while the cursor is on the access token.
pub(super) fn rows(
    section: &TokenSection,
    width: usize,
    focused: bool,
    catalog: &I18nCatalog,
    theme: &Theme,
) -> Vec<TokenRow> {
    let room = width.saturating_sub(LABEL_WIDTH + 1);
    let label = |key: &str| {
        let label = text::fit(catalog.get(key), LABEL_WIDTH);
        let pad = " ".repeat((LABEL_WIDTH + 1).saturating_sub(label.width()));
        Span::raw(label + &pad)
    };
    let row = |key: &str, value: Span<'static>| TokenRow {
        line: Line::from(vec![label(key), value]),
        kind: RowKind::Text,
    };
    let plain = |value: &str| Span::raw(text::fit(value, room));
    let mut rows = Vec::new();
    if let Some(source) = &section.source {
        rows.push(row("tui.token.source", plain(source)));
    }
    let Some(token) = &section.token else {
        return rows;
    };
    let tone = if token.problem { Tone::Bad } else { Tone::Info };
    let state = text::fit(&text::sanitize(&token.state.translate(catalog)), room);
    let style = theme.tone(tone).add_modifier(Modifier::BOLD);
    rows.push(row("tui.token.state", Span::styled(state, style)));
    if let Some(scope) = &token.scope {
        rows.push(row("tui.token.scope", plain(scope)));
    }
    if token.access != ShownToken::None {
        let answer = match token.has_refresh_token {
            true => "tui.token.yes",
            false => "tui.token.no",
        };
        rows.push(row("tui.token.refresh_token", plain(catalog.get(answer))));
    }
    let access = match &token.access {
        ShownToken::None => plain("-"),
        ShownToken::Masked => plain(apiman_core::redact::REDACTED),
        ShownToken::Plain(token) => Span::raw(text::line(&secrets::redactor(&[]), token, room)),
    };
    let mut access = row("tui.token.access_token", access);
    access.kind = RowKind::Access;
    if focused {
        // The selection has its own colors.
        access.line = access.line.style(ratatui::style::Style::new());
    }
    rows.push(access);
    rows.extend(button_rows(width, catalog, theme));
    rows
}

/// The buttons. A button that does not fit goes to the next row.
fn button_rows(width: usize, catalog: &I18nCatalog, theme: &Theme) -> Vec<TokenRow> {
    let mut rows = Vec::new();
    let (mut spans, mut places, mut column) = (Vec::new(), Vec::new(), 0);
    for (button, command, name) in BUTTONS {
        let key = format!(" {} ", key_of(command));
        let name = format!(" {} ", text::sanitize(catalog.get(name)));
        let size = key.width() + name.width();
        if column > 0 && column + size > width {
            rows.push((std::mem::take(&mut spans), std::mem::take(&mut places)));
            column = 0;
        }
        let cells = |count: usize| u16::try_from(count).unwrap_or(u16::MAX);
        places.push((button, cells(column), cells(size)));
        spans.push(Span::styled(key, theme.button_on()));
        spans.push(Span::styled(name, theme.button()));
        spans.push(Span::raw(" "));
        column += size + 1;
    }
    rows.push((spans, places));
    let row = |(spans, places)| TokenRow {
        line: Line::from(spans),
        kind: RowKind::Buttons(places),
    };
    rows.into_iter().map(row).collect()
}

/// The click targets of one row.
pub(super) fn push_targets(cache: &mut LayoutCache, area: Rect, row: &TokenRow, field: usize) {
    match &row.kind {
        RowKind::Text => {}
        RowKind::Access => cache.push(area, HitTarget::Field(field)),
        RowKind::Buttons(places) => {
            for (button, column, width) in places {
                let place = Rect::new(area.x.saturating_add(*column), area.y, *width, 1);
                cache.push(place.intersection(area), HitTarget::TokenButton(*button));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use apiman_engine::report::Message;

    use super::*;
    use crate::app::token::TokenRows;

    fn section() -> TokenSection {
        TokenSection {
            source: Some("Sample".into()),
            token: Some(TokenRows {
                state: Message::new("tui.token.active", Vec::new()),
                problem: false,
                scope: Some("read write".into()),
                has_refresh_token: true,
                access: ShownToken::Masked,
            }),
        }
    }

    fn texts(section: &TokenSection, width: usize) -> Vec<String> {
        let catalog = I18nCatalog::english();
        let theme = Theme::new(false, true);
        rows(section, width, false, &catalog, &theme)
            .iter()
            .map(|row| row.line.to_string().trim_end().to_owned())
            .collect()
    }

    #[test]
    fn the_rows_have_the_order_of_the_contract() {
        assert_eq!(
            texts(&section(), 80),
            [
                "Inherited from Sample",
                "Token          Active",
                "Scope          read write",
                "Refresh token  Yes",
                "Access token   [REDACTED]",
                " t  Get token   r  Refresh   x  Clear   F7  Show",
            ]
        );
    }

    #[test]
    fn only_the_source_is_visible_without_a_token() {
        let section = TokenSection {
            token: None,
            ..section()
        };
        assert_eq!(texts(&section, 80), ["Inherited from Sample"]);
    }

    #[test]
    fn the_buttons_stay_in_a_narrow_panel() {
        let catalog = I18nCatalog::english();
        let rows = button_rows(32, &catalog, &Theme::new(false, true));
        let mut buttons = Vec::new();
        for row in &rows {
            assert!(row.line.to_string().trim_end().width() <= 32);
            if let RowKind::Buttons(places) = &row.kind {
                buttons.extend(places.iter().map(|(button, ..)| *button));
            }
        }
        assert_eq!(buttons, BUTTONS.map(|(button, ..)| button));
    }
}
