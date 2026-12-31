//! The copy actions (`y` and `Y`, workspace-ui.md, "Copy", FR-031, FR-080, FR-081). The clipboard
//! receives the real value. The status message tells when the text contains a secret, but it
//! never shows the value.

use std::sync::Arc;

use apiman_engine::report::Message;

use super::action::Effect;
use super::response_view::{BodyKind, ResponseTab};
use super::responses::BodyState;
use super::state::{AppState, Focus};
use super::update::Update;
use crate::clipboard::{self, Copy, Refusal};
use crate::log::Level;

/// A text to copy, and whether it contains a secret.
struct Copied {
    text: String,
    secret: bool,
}

/// Copies the selected value of the editor, the selected header, or the full body of the response.
pub fn copy_selected(state: &mut AppState, result: &mut Update) {
    let copied = match state.focus {
        Focus::Editor => editor_value(state).ok_or("tui.notice.copy_nothing"),
        Focus::Response => response_value(state),
        _ => Err("tui.notice.copy_nothing"),
    };
    match copied {
        Ok(copied) => send(state, result, copied),
        Err(key) => notice(state, result, key),
    }
}

/// Copies the rows of the response body that are on the screen, without the line numbers.
pub fn copy_rows(state: &mut AppState, result: &mut Update) {
    let rows = state.response.as_ref().and_then(|view| {
        (view.tab == ResponseTab::Body && view.kind == BodyKind::Text && !view.window.is_empty())
            .then(|| {
                view.window
                    .iter()
                    .filter(|row| row.number >= view.top)
                    .map(|row| row.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
    });
    match rows {
        // The rows are the masked text of the screen, so no secret is copied from them.
        Some(text) => send(
            state,
            result,
            Copied {
                text,
                secret: false,
            },
        ),
        None => notice(state, result, "tui.notice.copy_nothing"),
    }
}

/// The text of the selected field of the open request.
fn editor_value(state: &AppState) -> Option<Copied> {
    let open = state.workspace.as_ref()?.open.as_ref()?;
    let descriptor = state.registry.descriptor(&open.document.model().protocol)?;
    let fields = open.visible_fields(descriptor.tabs());
    let field = fields.get(open.field)?;
    Some(Copied {
        text: open.text_of(field),
        secret: field.secret,
    })
}

/// The selected header, as `name: value`, or the body of the response.
fn response_value(state: &AppState) -> Result<Copied, &'static str> {
    let view = state.response.as_ref().ok_or("tui.notice.copy_nothing")?;
    let stored = state
        .results
        .as_ref()
        .and_then(|results| results.entries().get(view.entry))
        .ok_or("tui.notice.copy_nothing")?;
    match view.tab {
        ResponseTab::Headers => {
            let (name, value) = stored
                .headers
                .get(view.selected)
                .ok_or("tui.notice.copy_nothing")?;
            // A sensitive header is masked on the screen, so its value is a secret.
            let secret = stored.redactor.header(name, value).as_ref() != value.as_str();
            Ok(Copied {
                text: format!("{name}: {value}"),
                secret,
            })
        }
        ResponseTab::Body => {
            let BodyState::Kept(kept) = &stored.body else {
                return Err("tui.notice.copy_nothing");
            };
            let bytes = kept.bytes().ok_or("tui.notice.copy_on_disk")?;
            let text = std::str::from_utf8(bytes).map_err(|_| "tui.notice.copy_binary")?;
            let mut spans = Vec::new();
            stored.redactor.spans(bytes, &mut spans);
            Ok(Copied {
                text: text.to_owned(),
                secret: !spans.is_empty(),
            })
        }
        ResponseTab::Assertions => Err("tui.notice.copy_nothing"),
    }
}

/// Refuses the copy when the method cannot take the text, or queues the write and says so.
fn send(state: &mut AppState, result: &mut Update, copied: Copied) {
    let method = clipboard::select(state.preferences.clipboard, state.clipboard_env);
    match clipboard::check(method, &copied.text) {
        Ok(()) => {
            let key = if copied.secret {
                "tui.notice.copied_secret"
            } else {
                "tui.notice.copied"
            };
            result.effects.push(Effect::Clipboard(Copy {
                text: Arc::from(copied.text.as_str()),
                method,
            }));
            notice(state, result, key);
        }
        Err(Refusal::TooLarge) => notice(state, result, "tui.notice.copy_too_large"),
        Err(Refusal::Blocked) => notice(state, result, "tui.notice.clipboard_tmux"),
    }
}

fn notice(state: &mut AppState, result: &mut Update, key: &'static str) {
    state.set_status(Level::Info, Message::new(key, Vec::new()));
    result.changed = true;
}
