//! The status bar: the collection, the environment, the message, and the TLS warning (FR-004,
//! FR-054).

use apiman_core::i18n::I18nCatalog;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::theme::Theme;
use crate::app::AppState;
use crate::text;

/// Draws the status bar in one row. Each part is sanitized and then fitted to the width.
pub fn draw(frame: &mut Frame, area: Rect, state: &AppState, catalog: &I18nCatalog, theme: &Theme) {
    let mut parts: Vec<String> = Vec::new();
    match &state.workspace {
        Some(workspace) => parts.push(text::sanitize(workspace.collection.name())),
        None => parts.push(catalog.get("tui.status.no_collection").to_owned()),
    }
    let environment = match state
        .workspace
        .as_ref()
        .and_then(|w| w.environment.as_deref())
    {
        Some(name) => catalog.format("tui.status.environment", &[("name", name)]),
        None => catalog.get("tui.status.no_environment").to_owned(),
    };
    parts.push(text::sanitize(&environment));
    if state.tls_check_off {
        parts.push(catalog.get("tui.warning.tls_off").to_owned());
    }
    if let Some(status) = &state.status {
        parts.push(status.message.translate(catalog));
    }
    let line = parts.join(" | ");
    let width = usize::from(area.width);
    let mut style = theme.status();
    if state.tls_check_off {
        style = style.patch(theme.warning());
    }
    // The secrets are masked first, then the text is sanitized and fitted (text.rs).
    let shown = text::line(&state.redactor, &line, width);
    frame.render_widget(Paragraph::new(Line::raw(shown)).style(style), area);
}
