//! The copy actions (`y` and `Y`, workspace-ui.md, "Copy", FR-031, FR-080, FR-081). The clipboard
//! receives the real value. The status message tells when the text contains a secret, but it
//! never shows the value.

use std::sync::Arc;

use apiman_core::protocol::FieldKind;
use apiman_core::redact::Redactor;
use apiman_core::response::ResponseBody;
use apiman_engine::report::Message;

use super::Slot;
use super::action::Effect;
use super::editor::EntryPart;
use super::response_view::{BodyKind, ResponseTab};
use super::responses::BodyState;
use super::state::{AppState, Focus, TaskKind};
use super::update::Update;
use crate::clipboard::{self, Copy, Refusal};
use crate::log::Level;

/// A text to copy, and whether it contains a secret.
pub struct Copied {
    text: String,
    secret: bool,
}

/// A body on disk to read for a copy.
pub struct CopyJob {
    pub generation: u64,
    pub stored: Arc<ResponseBody>,
    pub redactor: Arc<Redactor>,
}

/// Copies the selected value of the editor, the selected header, or the full body of the response.
pub fn copy_selected(state: &mut AppState, result: &mut Update) {
    if state.focus == Focus::Response && read_from_disk(state, result) {
        return;
    }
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
    // Before the first frame, the height is not known, and the prepared rows count as visible.
    let height = match state.view.response {
        0 => usize::MAX,
        height => height,
    };
    let rows = state.response.as_ref().and_then(|view| {
        let shown = view.tab == ResponseTab::Body && !view.list && view.kind == BodyKind::Text;
        (shown && !view.window.is_empty()).then(|| {
            let rows = view
                .window
                .iter()
                .filter(|row| row.number >= view.top)
                .take(height);
            Copied {
                secret: rows.clone().any(|row| row.secret),
                text: rows
                    .map(|row| row.plain.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            }
        })
    });
    match rows {
        Some(copied) => send(state, result, copied),
        None => notice(state, result, "tui.notice.copy_nothing"),
    }
}

/// The text under the cursor of the open request: a field, or the name or the value of an entry.
fn editor_value(state: &AppState) -> Option<Copied> {
    let open = state.workspace.as_ref()?.open.as_ref()?;
    if super::token::on_row(state) {
        return Some(Copied {
            text: super::token::access_token(state)?.to_string(),
            secret: true,
        });
    }
    let field = open.current_field(open.document.tabs(&state.registry)?)?;
    if field.kind != FieldKind::KeyValueList {
        return Some(Copied {
            text: open.text_of(field),
            secret: field.secret,
        });
    }
    let parts = open.entry_parts(field, open.selected_entry(field)?)?;
    Some(match open.part {
        EntryPart::Name => Copied {
            text: parts.name,
            secret: false,
        },
        EntryPart::Choice => Copied {
            text: parts.choice?,
            secret: false,
        },
        EntryPart::Value => Copied {
            secret: super::save::is_secret_entry(field, &parts.name, &state.redactor),
            text: parts.value,
        },
    })
}

/// Starts to read a body that is on disk. The answer comes as `CopyReady`. A body that the
/// clipboard cannot take is refused before the read (FR-081). It returns `false` for another value.
fn read_from_disk(state: &mut AppState, result: &mut Update) -> bool {
    let Some(view) = state.response.as_ref() else {
        return false;
    };
    let entry = state
        .results
        .as_ref()
        .and_then(|results| results.entries().get(view.entry));
    let Some(entry) = entry.filter(|_| view.tab == ResponseTab::Body && !view.list) else {
        return false;
    };
    let BodyState::Kept(kept) = &entry.body else {
        return false;
    };
    if !kept.is_on_disk() {
        return false;
    }
    let (stored, redactor) = (Arc::clone(kept), Arc::clone(&entry.redactor));
    if view.kind == BodyKind::Binary {
        notice(state, result, "tui.notice.copy_binary");
        return true;
    }
    let method = clipboard::select(state.preferences.clipboard, state.clipboard_env);
    if let Err(refusal) = clipboard::check_length(method, stored.len()) {
        refuse(state, result, refusal);
        return true;
    }
    let generation = state.begin_task(TaskKind::Copy);
    result.effects.push(Effect::ReadCopy(Slot::new(CopyJob {
        generation,
        stored,
        redactor,
    })));
    true
}

/// Reads the full text of a body for a copy. The error is the key of a notice.
pub fn read(job: &CopyJob) -> Result<Copied, &'static str> {
    let length = usize::try_from(job.stored.len()).map_err(|_| "tui.notice.copy_too_large")?;
    let mut bytes = vec![0; length];
    let mut done = 0;
    while done < length {
        match job.stored.read_at(done as u64, &mut bytes[done..]) {
            Ok(0) => break,
            Ok(count) => done += count,
            Err(_) => return Err("tui.error.copy_read"),
        }
    }
    bytes.truncate(done);
    text_of(bytes, &job.redactor)
}

/// Copies the text that `read` gave, or shows why there is none.
pub fn finish(state: &mut AppState, result: &mut Update, slot: Slot<Result<Copied, &'static str>>) {
    match slot.take() {
        Some(Ok(copied)) => send(state, result, copied),
        Some(Err(key)) => notice(state, result, key),
        None => {}
    }
}

fn text_of(bytes: Vec<u8>, redactor: &Redactor) -> Result<Copied, &'static str> {
    let text = String::from_utf8(bytes).map_err(|_| "tui.notice.copy_binary")?;
    let mut spans = Vec::new();
    redactor.spans(text.as_bytes(), &mut spans);
    Ok(Copied {
        text,
        secret: !spans.is_empty(),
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
    if view.list {
        return Err("tui.notice.copy_nothing");
    }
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
            let bytes = kept.bytes().ok_or("tui.notice.copy_nothing")?;
            if bytes.is_empty() {
                return Err("tui.notice.copy_nothing");
            }
            text_of(bytes.to_vec(), &stored.redactor)
        }
        ResponseTab::Assertions => {
            let assertion = stored
                .result
                .assertions
                .get(view.selected)
                .ok_or("tui.notice.copy_nothing")?;
            // The report has no secrets, so the copy has the same text as the screen.
            Ok(Copied {
                text: crate::app::response_view::assertion_text(assertion),
                secret: false,
            })
        }
    }
}

/// Copies a prepared text with the clipboard mode of the user.
pub fn copy_text(state: &mut AppState, result: &mut Update, text: String, secret: bool) {
    send(state, result, Copied { text, secret });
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
        Err(refusal) => refuse(state, result, refusal),
    }
}

fn refuse(state: &mut AppState, result: &mut Update, refusal: Refusal) {
    let key = match refusal {
        Refusal::TooLarge => "tui.notice.copy_too_large",
        Refusal::Blocked => "tui.notice.clipboard_tmux",
    };
    notice(state, result, key);
}

fn notice(state: &mut AppState, result: &mut Update, key: &'static str) {
    state.set_status(Level::Info, Message::new(key, Vec::new()));
    result.changed = true;
}
