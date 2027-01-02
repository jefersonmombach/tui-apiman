//! The state of the sign-in dialog (FR-044, FR-047, FR-050). The authorizer of the engine thread
//! opens it, and the answers of the user go back through a channel. The authorizer checks them.

use apiman_engine::report::Message;
use tokio::sync::mpsc::UnboundedSender;

use super::Slot;
use super::action::{Action, TextEdit};
use super::state::{AppState, Overlay, ViewRows};
use super::update::{Update, apply_edit};
use crate::input::text_input::TextInput;

/// How the callback can come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listening {
    /// The workspace waits for the browser.
    Waiting,
    /// The callback address is on a different computer, so the user must paste the callback.
    External,
    /// No listener could start, for example because a different program uses the port.
    PortInUse,
}

/// One sign-in. It exists only while the authorizer waits for the user.
pub struct SignInAttempt {
    /// The full address, for the clipboard. It can contain a secret.
    address: String,
    /// The address for the screen.
    pub shown: String,
    pub callback: String,
    pub listening: Listening,
    /// The pasted text. It can contain a code, so the field masks it.
    pub input: TextInput,
    /// Why the last callback or the last pasted text was not accepted.
    pub error: Option<Message>,
    /// The first visible row of a long address.
    pub scroll: usize,
    /// The pasted texts for the authorizer. The end of the channel cancels the sign-in.
    answers: Option<UnboundedSender<String>>,
    /// The window that the dialog covers.
    behind: Option<Overlay>,
}

impl SignInAttempt {
    pub fn new(
        address: String,
        shown: String,
        callback: String,
        listening: Listening,
        answers: UnboundedSender<String>,
    ) -> Self {
        Self {
            address,
            shown,
            callback,
            listening,
            input: TextInput::new(true, true),
            error: None,
            scroll: 0,
            answers: Some(answers),
            behind: None,
        }
    }
}

impl std::fmt::Debug for SignInAttempt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The address and the pasted text can contain a secret.
        f.debug_struct("SignInAttempt")
            .field("listening", &self.listening)
            .finish_non_exhaustive()
    }
}

/// A message of the authorizer.
#[derive(Clone, Debug)]
pub enum SignInEvent {
    Started(Slot<SignInAttempt>),
    /// A callback or a pasted text was not accepted. The sign-in continues.
    Rejected(Message),
    Ended,
}

pub fn on_event(state: &mut AppState, event: SignInEvent) {
    match event {
        SignInEvent::Started(slot) => {
            if let Some(mut attempt) = slot.take() {
                attempt.behind = state.overlay;
                state.sign_in = Some(attempt);
                state.overlay = Some(Overlay::SignIn);
            }
        }
        SignInEvent::Rejected(message) => {
            if let Some(attempt) = state.sign_in.as_mut() {
                attempt.error = Some(message);
            }
        }
        SignInEvent::Ended => {
            let attempt = state.sign_in.take();
            if state.overlay == Some(Overlay::SignIn) {
                state.overlay = attempt.and_then(|attempt| attempt.behind);
            }
        }
    }
}

/// Shows the dialog again after a different window, for example the help, closed.
pub fn sync(state: &mut AppState) -> bool {
    match state.sign_in.as_mut() {
        Some(attempt) if state.overlay != Some(Overlay::SignIn) => {
            // The other window took the place of the covered one.
            attempt.behind = None;
            if state.overlay.is_none() {
                state.overlay = Some(Overlay::SignIn);
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Does the actions of the open dialog. It returns `false` for an action that is not for it.
pub fn apply(state: &mut AppState, result: &mut Update, action: &Action) -> bool {
    if state.overlay != Some(Overlay::SignIn) {
        return false;
    }
    let Some(attempt) = state.sign_in.as_mut() else {
        return false;
    };
    match action {
        Action::Text(edit) => apply_edit(&mut attempt.input, one_line(edit)),
        Action::SignInConfirm | Action::TextConfirm => confirm(attempt),
        // The authorizer ends the sign-in, and then the dialog closes.
        Action::SignInCancel | Action::CloseOverlay => attempt.answers = None,
        Action::SignInScroll(delta) => {
            let view = state.view;
            let last = ViewRows::last_top(view.sign_in_total, view.sign_in);
            attempt.scroll = attempt.scroll.saturating_add_signed(*delta).min(last);
        }
        Action::SignInCopy => {
            let address = attempt.address.clone();
            let secret = attempt.address != attempt.shown;
            super::copy::copy_text(state, result, address, secret);
        }
        _ => return false,
    }
    result.changed = true;
    true
}

/// A copied address can have a line end at its end.
fn one_line(edit: &TextEdit) -> TextEdit {
    match edit {
        TextEdit::Paste(text) => TextEdit::Paste(text.trim().to_owned()),
        other => other.clone(),
    }
}

fn confirm(attempt: &mut SignInAttempt) {
    let text = attempt.input.text();
    if text.trim().is_empty() {
        return;
    }
    attempt.error = None;
    attempt.input = TextInput::new(true, true);
    if let Some(answers) = &attempt.answers {
        // After the end of the sign-in, nobody reads the text.
        let _ = answers.send(text);
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    use super::*;
    use crate::app::update;
    use crate::preferences::Preferences;

    fn started() -> (AppState, UnboundedReceiver<String>) {
        let (answers, received) = unbounded_channel();
        let attempt = SignInAttempt::new(
            "https://id.example/authorize?p=secret".into(),
            "https://id.example/authorize?p=[REDACTED]".into(),
            "https://app.example/callback".into(),
            Listening::Waiting,
            answers,
        );
        let mut state = AppState::new(Preferences::default());
        on_event(&mut state, SignInEvent::Started(Slot::new(attempt)));
        (state, received)
    }

    #[test]
    fn a_pasted_text_goes_to_the_authorizer_one_time() {
        let (mut state, mut received) = started();
        assert_eq!(state.overlay, Some(Overlay::SignIn));
        update(&mut state, Action::SignInConfirm);
        assert!(received.try_recv().is_err(), "an empty text is no answer");
        let paste = TextEdit::Paste("https://app.example/?code=a\n".into());
        update(&mut state, Action::Text(paste));
        update(&mut state, Action::SignInConfirm);
        assert_eq!(received.try_recv().unwrap(), "https://app.example/?code=a");
        let message = Message::new("error.oauth2.state_mismatch", Vec::new());
        on_event(&mut state, SignInEvent::Rejected(message.clone()));
        let attempt = state.sign_in.as_ref().unwrap();
        assert_eq!(attempt.error, Some(message));
        assert_eq!(attempt.input.text(), "");
        assert!(!format!("{attempt:?}").contains("secret"));
    }

    #[test]
    fn escape_ends_the_channel_and_the_end_closes_the_dialog() {
        use tokio::sync::mpsc::error::TryRecvError;
        let (mut state, mut received) = started();
        update(&mut state, Action::SignInCancel);
        assert_eq!(received.try_recv(), Err(TryRecvError::Disconnected));
        assert_eq!(state.overlay, Some(Overlay::SignIn));
        on_event(&mut state, SignInEvent::Ended);
        assert_eq!(state.overlay, None);
        assert!(state.sign_in.is_none());
    }

    #[test]
    fn the_dialog_comes_back_after_a_different_window() {
        let (mut state, _received) = started();
        update(&mut state, Action::OpenOverlay(Overlay::Help));
        assert_eq!(state.overlay, Some(Overlay::Help));
        update(&mut state, Action::CloseOverlay);
        assert_eq!(state.overlay, Some(Overlay::SignIn));
        update(&mut state, Action::OpenOverlay(Overlay::Help));
        on_event(&mut state, SignInEvent::Ended);
        assert_eq!(state.overlay, Some(Overlay::Help));
    }

    #[test]
    fn the_copy_has_the_real_address() {
        let (mut state, _received) = started();
        let effects = update(&mut state, Action::SignInCopy).effects;
        let [crate::app::Effect::Clipboard(copy)] = effects.as_slice() else {
            panic!("{effects:?}");
        };
        assert_eq!(&*copy.text, "https://id.example/authorize?p=secret");
    }
}
