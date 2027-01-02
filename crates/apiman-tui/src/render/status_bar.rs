//! The status bar: the collection, the environment, the TLS warning, and the message (FR-004,
//! FR-054). Each part has its own color, and a warning or an error has a filled label (FR-112).

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use super::layout::{HitTarget, LayoutCache};
use super::theme::{Theme, Tone};
use crate::app::AppState;
use crate::log::Level;
use crate::text;

/// The largest width of the collection name and of the environment name.
const NAME_WIDTH: usize = 24;

/// Draws the status bar in one row. The secrets are masked first, then each part is sanitized and
/// fitted (text.rs). The names are cut before the warning and the message.
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
) {
    let workspace = state.workspace.as_ref();
    let name = workspace.map_or(catalog.get("tui.status.no_collection"), |workspace| {
        workspace.collection.name()
    });
    let environment = match workspace.and_then(|w| w.environment.as_deref()) {
        Some(name) => catalog.format("tui.status.environment", &[("name", name)]),
        None => catalog.get("tui.status.no_environment").to_owned(),
    };
    let short = |part: &str| text::line(&state.redactor, part, NAME_WIDTH);

    let mut bar = Bar::new(area, theme);
    bar.push(&short(name), theme.chip(Tone::Name));
    let column = bar.column;
    bar.push(&short(&environment), theme.chip(Tone::Info));
    if workspace.is_some() {
        let width = bar.column - column;
        cache.push(
            Rect::new(area.x + column, area.y, width, 1).intersection(area),
            HitTarget::EnvironmentSelector,
        );
    }
    if state.tls_check_off {
        let warning = text::sanitize(catalog.get("tui.warning.tls_off"));
        bar.push(&warning, theme.chip(Tone::Bad));
    }
    // The names and the warning come first, then the indicator, and then the message (R18).
    let free = area.width.saturating_sub(bar.column);
    let indicator = indicator(state, theme, free);
    let reserved = indicator.map_or(0, |text| indicator_width(text, theme));
    if let Some(status) = &state.status {
        let style = match status.level {
            Level::Error => theme.chip(Tone::Bad),
            Level::Warning => theme.chip(Tone::Warn),
            Level::Info => theme.status(),
        };
        let room = usize::from(area.width.saturating_sub(bar.column + reserved + 3));
        let message = text::line(&state.redactor, &status.message.translate(catalog), room);
        bar.push(&message, style);
    }
    let line = Line::from(bar.spans);
    frame.render_widget(Paragraph::new(line).style(theme.status()), area);
    if let Some(text) = indicator {
        draw_indicator(frame, area, text, theme);
    }
}

/// Draws only the memory indicator, for a window below the smallest size (FR-081).
pub fn draw_small(frame: &mut Frame, area: Rect, state: &AppState, theme: &Theme) {
    if let Some(text) = indicator(state, theme, area.width) {
        draw_indicator(frame, area, text, theme);
    }
}

/// The longest text of the indicator that fits the columns (FR-076).
fn indicator<'a>(state: &'a AppState, theme: &Theme, columns: u16) -> Option<&'a str> {
    let fits = |text: &&str| indicator_width(text, theme) <= columns;
    state.memory.texts()?.into_iter().find(fits)
}

/// The columns of the indicator: one space on each side, and the separator without color.
fn indicator_width(text: &str, theme: &Theme) -> u16 {
    let separator = if theme.color { 0 } else { 1 };
    u16::try_from(text.width() + 2 + separator).unwrap_or(u16::MAX)
}

/// Writes the indicator at the right end of the row. The text is borrowed, and its characters go
/// directly into the cells, so a draw allocates no memory (FR-077).
fn draw_indicator(frame: &mut Frame, area: Rect, text: &str, theme: &Theme) {
    let width = indicator_width(text, theme).min(area.width);
    let place = Rect {
        x: area.right() - width,
        width,
        ..area
    };
    let buffer = frame.buffer_mut();
    buffer.set_style(place, theme.status());
    let mut column = place.x;
    if !theme.color {
        buffer.set_string(column, area.y, "|", theme.status());
        column += 1;
    }
    buffer.set_string(column + 1, area.y, text, theme.status());
}

/// The parts of the row, from left to right.
struct Bar {
    spans: Vec<Span<'static>>,
    column: u16,
    separator: &'static str,
}

impl Bar {
    fn new(area: Rect, theme: &Theme) -> Self {
        Self {
            spans: Vec::with_capacity(usize::from(area.width).min(16)),
            column: 0,
            // Without color, a line divides the parts.
            separator: if theme.color { "" } else { "|" },
        }
    }

    fn push(&mut self, part: &str, style: Style) {
        if part.is_empty() {
            return;
        }
        if !self.spans.is_empty() && !self.separator.is_empty() {
            let style = Style::new().add_modifier(Modifier::REVERSED);
            self.spans.push(Span::styled(self.separator, style));
            self.column = self.column.saturating_add(1);
        }
        let part = format!(" {part} ");
        let width = u16::try_from(part.width()).unwrap_or(u16::MAX);
        self.column = self.column.saturating_add(width);
        self.spans.push(Span::styled(part, style));
    }
}
