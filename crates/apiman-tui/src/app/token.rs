//! The token section of the authorization tab (FR-040 to FR-045). The section shows the source and
//! the state of the token of the open item, and its buttons start the token actions.
//!
//! The effective authorization needs the files of the environment, so a job finds it. This module
//! keeps the answer, and it prepares the texts of the section after each action.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use apiman_core::collection::Collection;
use apiman_core::redact::Redactor;
use apiman_engine::cancel::CancelToken;
use apiman_engine::oauth2::{TokenAction, TokenKey, TokenOutcome, TokenState};
use apiman_engine::options::RunOptions;
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::Message;
use apiman_engine::runner::{AuthItem, AuthView};
use apiman_engine::session::RunSession;

use super::Slot;
use super::action::Effect;
use super::document::OpenDocument;
use super::editor::OpenRequest;
use super::runs::id_of;
use super::state::{AppState, TaskKind, Work};
use super::update::Update;
use crate::log::Level;
use crate::text;

/// The start of the keys of all token warnings.
pub const WARNING_GROUP: &str = "warning.oauth2.";

/// The error of an action that the user cancelled.
const CANCELLED: &str = "error.oauth2.sign_in_cancelled";

/// The longest source name or scope on the screen. The draw cuts the text to the panel.
const TEXT_WIDTH: usize = 200;

/// The buttons of the token section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenButton {
    Get,
    Refresh,
    Clear,
    Reveal,
}

/// A copy of the open item for a job. The unsaved edits apply.
#[derive(Clone, Debug)]
pub struct ItemCopy {
    pub collection: Arc<Collection>,
    pub path: PathBuf,
    pub document: OpenDocument,
}

impl ItemCopy {
    /// The item for the engine. `None` means that the collection does not have it now.
    pub fn item(&self) -> Option<AuthItem<'_>> {
        let collection = &*self.collection;
        let id = || id_of(collection.items(), &self.path);
        Some(match &self.document {
            OpenDocument::Request(document) => AuthItem::Request {
                collection,
                id: id()?,
                document,
            },
            OpenDocument::Settings(document) if self.document.is_collection() => {
                AuthItem::Collection {
                    collection,
                    document,
                }
            }
            OpenDocument::Settings(document) => AuthItem::Folder {
                collection,
                id: id()?,
                document,
            },
        })
    }
}

/// A token action for the engine thread.
#[derive(Debug)]
pub struct TokenJob {
    pub generation: u64,
    pub action: TokenAction,
    pub registry: Arc<ExecutorRegistry>,
    pub item: ItemCopy,
    pub options: RunOptions,
    pub session: RunSession,
    pub cancel: CancelToken,
}

/// The end of a token action.
#[derive(Clone, Debug)]
pub struct TokenDone {
    pub action: TokenAction,
    pub result: Result<TokenOutcome, Message>,
    /// It knows the new token, so no screen shows the token before the next redactor.
    pub redactor: Redactor,
}

/// The token action in progress.
#[derive(Debug)]
pub struct ActiveToken {
    pub action: TokenAction,
    pub cancel: CancelToken,
}

impl Drop for ActiveToken {
    /// The engine thread must not outlive the state, for example after a panic.
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// What the workspace knows about the token of the open item.
#[derive(Debug, Default)]
pub struct TokenPanel {
    /// The effective authorization, with the path of its item.
    pub view: Option<(PathBuf, AuthView)>,
    /// True when the authorization can have changed. The loop then starts a job for a new view.
    pub stale: bool,
    /// True while the job runs.
    pub pending: bool,
    pub section: Option<TokenSection>,
    pub active: Option<ActiveToken>,
}

/// The access token on the screen.
#[derive(Clone, PartialEq, Eq)]
pub enum ShownToken {
    None,
    Masked,
    /// The user shows the secrets of the item.
    Plain(Arc<str>),
}

impl std::fmt::Debug for ShownToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::None => "None",
            Self::Masked => "Masked",
            Self::Plain(_) => "Plain",
        })
    }
}

/// The prepared texts of the section. A new frame is necessary only when one of them changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenSection {
    /// The name of the parent that has the configuration.
    pub source: Option<String>,
    /// `None` when the effective authorization has no token. Only the source is then visible.
    pub token: Option<TokenRows>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenRows {
    /// The state with the remaining time, or the problem of the configuration.
    pub state: Message,
    pub problem: bool,
    pub scope: Option<String>,
    pub has_refresh_token: bool,
    pub access: ShownToken,
}

fn open_of(state: &AppState) -> Option<&OpenRequest> {
    state.workspace.as_ref()?.open.as_ref()
}

/// True when the editor shows the authorization tab.
pub fn on_tab(state: &AppState) -> bool {
    open_of(state).is_some_and(|open| {
        let tabs = open.document.tabs(&state.registry).unwrap_or_default();
        tabs.get(open.tab).is_some_and(|tab| tab.authorization)
    })
}

/// True when the editor shows the row of the access token.
pub fn has_row(state: &AppState) -> bool {
    let section = state.token.section.as_ref();
    section.is_some_and(|section| section.token.is_some()) && on_tab(state)
}

/// The section on the screen: only on the authorization tab.
pub fn visible(state: &AppState) -> Option<&TokenSection> {
    state.token.section.as_ref().filter(|_| on_tab(state))
}

/// True when the cursor is on the row of the access token.
pub fn on_row(state: &AppState) -> bool {
    has_row(state)
        && open_of(state).is_some_and(|open| {
            let tabs = open.document.tabs(&state.registry).unwrap_or_default();
            open.field == open.visible_fields(tabs).len()
        })
}

/// The view of the open item, if it is known.
fn view(state: &AppState) -> Option<&AuthView> {
    let open = open_of(state)?;
    let (path, view) = state.token.view.as_ref()?;
    (*path == open.path).then_some(view)
}

/// The access token of the open item. It is a secret.
pub fn access_token(state: &AppState) -> Option<Arc<str>> {
    let key = view(state)?.key.as_ref()?;
    state.session.tokens().access_token(key)
}

/// Prepares the texts again. It returns `true` when the screen shows something different.
pub fn sync(state: &mut AppState) -> bool {
    let section = section(state);
    if section.is_none() && state.token.section.is_none() {
        return false;
    }
    let changed = section != state.token.section;
    state.token.section = section;
    let on_tab = on_tab(state);
    if on_tab && !has_row(state) {
        keep_cursor(state);
    }
    changed && on_tab
}

/// The row of the access token can go away while the cursor is on it.
fn keep_cursor(state: &mut AppState) {
    let registry = Arc::clone(&state.registry);
    if let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut()) {
        let tabs = open.document.tabs(&registry).unwrap_or_default();
        let last = open.visible_fields(tabs).len().saturating_sub(1);
        open.field = open.field.min(last);
    }
}

fn section(state: &AppState) -> Option<TokenSection> {
    let view = view(state)?;
    let safe = |text: &str| text::line(&state.redactor, text, TEXT_WIDTH);
    let source = view.inherited_from.as_deref().map(safe);
    let token = match (&view.key, &view.problem) {
        (_, Some(problem)) => Some(TokenRows {
            state: problem.clone(),
            problem: true,
            scope: None,
            has_refresh_token: false,
            access: ShownToken::None,
        }),
        (Some(key), None) => Some(rows(state, key)),
        (None, None) => None,
    };
    (source.is_some() || token.is_some()).then_some(TokenSection { source, token })
}

fn rows(state: &AppState, key: &TokenKey) -> TokenRows {
    let tokens = state.session.tokens();
    let snapshot = tokens.state(key);
    let revealed = open_of(state).is_some_and(|open| state.revealed.as_ref() == Some(&open.path));
    let access = match tokens.access_token(key) {
        None => ShownToken::None,
        Some(token) if revealed => ShownToken::Plain(token),
        Some(_) => ShownToken::Masked,
    };
    TokenRows {
        state: if state.token.active.is_some() {
            Message::new("tui.token.working", Vec::new())
        } else {
            state_text(snapshot.state)
        },
        problem: false,
        scope: snapshot
            .scope
            .map(|scope| text::line(&state.redactor, &scope, TEXT_WIDTH)),
        has_refresh_token: snapshot.has_refresh_token,
        access,
    }
}

/// The state with the remaining time in full minutes.
fn state_text(state: TokenState) -> Message {
    let (key, args) = match state {
        TokenState::None => ("tui.token.none", Vec::new()),
        TokenState::Active { remaining: None } => ("tui.token.active", Vec::new()),
        TokenState::Active {
            remaining: Some(remaining),
        } => match remaining.as_secs() / 60 {
            0 => ("tui.token.active_short", Vec::new()),
            minutes => (
                "tui.token.active_minutes",
                vec![("minutes", minutes.to_string())],
            ),
        },
        TokenState::Expired { .. } => ("tui.token.expired", Vec::new()),
    };
    Message::new(key, args)
}

/// Does the action of a key or a button. On a different tab, it has no effect.
pub fn act(state: &mut AppState, result: &mut Update, button: TokenButton) {
    if !on_tab(state) || state.overlay.is_some() {
        return;
    }
    if !super::edits::commit_running_edit(state, result) {
        return;
    }
    match button {
        TokenButton::Get => start(state, result, TokenAction::Get),
        TokenButton::Refresh => start(state, result, TokenAction::Refresh),
        TokenButton::Clear => clear(state, result),
        // `update` shows the secrets of the full item.
        TokenButton::Reveal => {}
    }
}

fn start(state: &mut AppState, result: &mut Update, action: TokenAction) {
    // A different kind of authorization has no token. Without a view, the action tells the reason.
    let other = |view: &AuthView| view.key.is_none() && view.problem.is_none();
    let known = !state.token.stale && !state.token.pending;
    if known && view(state).is_some_and(other) {
        return;
    }
    result.changed = true;
    if let Some(refusal) = state.refusal(Work::Token) {
        state.set_status(Level::Warning, refusal);
        return;
    }
    let Some(item) = item(state) else {
        return;
    };
    let generation = state.begin_task(TaskKind::Token);
    let cancel = CancelToken::new();
    state.token.active = Some(ActiveToken {
        action,
        cancel: cancel.clone(),
    });
    state.set_status(Level::Info, Message::new("tui.token.working", Vec::new()));
    result.effects.push(Effect::Token(Slot::new(TokenJob {
        generation,
        action,
        registry: Arc::clone(&state.registry),
        item,
        options: state.run_options(),
        session: state.session.clone(),
        cancel,
    })));
}

/// A copy of the open item, if there is one.
pub fn item(state: &AppState) -> Option<ItemCopy> {
    let workspace = state.workspace.as_ref()?;
    let open = workspace.open.as_ref()?;
    Some(ItemCopy {
        collection: Arc::clone(&workspace.collection),
        path: open.path.clone(),
        document: open.document.clone(),
    })
}

/// Deletes the access token and the refresh token. It is also possible during a run.
fn clear(state: &mut AppState, result: &mut Update) {
    let Some(key) = view(state).and_then(|view| view.key.clone()) else {
        return;
    };
    state.session.tokens().clear(&key);
    state.set_status(Level::Info, Message::new("tui.token.cleared", Vec::new()));
    result.changed = true;
}

/// Cancels the token action. It returns `false` when none is active.
pub fn cancel(state: &mut AppState, result: &mut Update) -> bool {
    let Some(active) = &state.token.active else {
        return false;
    };
    active.cancel.cancel();
    state.set_status(
        Level::Info,
        Message::new("tui.token.cancelling", Vec::new()),
    );
    result.changed = true;
    true
}

/// The end of a token action. An error has priority over a warning.
pub fn on_finished(state: &mut AppState, done: TokenDone) {
    state.token.active = None;
    state.redactor = done.redactor;
    state.redactor_stale = true;
    let (level, message) = match done.result {
        Err(message) if message.key == CANCELLED => (Level::Warning, message),
        Err(message) => (Level::Error, message),
        Ok(outcome) => match outcome.warnings.into_iter().next() {
            Some(warning) => (Level::Warning, warning),
            None => {
                let key = match done.action {
                    TokenAction::Get => "tui.token.received",
                    TokenAction::Refresh => "tui.token.refreshed",
                };
                (Level::Info, Message::new(key, Vec::new()))
            }
        },
    };
    state.set_status(level, message);
}

/// Keeps the effective authorization of an item that a job found.
pub fn on_view(state: &mut AppState, path: &Path, view: Result<AuthView, Message>) {
    state.token.pending = false;
    // Without an answer, the section shows the reason, for example an environment without a file.
    let view = view.unwrap_or_else(|problem| AuthView {
        problem: Some(problem),
        ..AuthView::default()
    });
    state.token.view = Some((path.to_path_buf(), view));
}

/// The log entry of the end of an action. It has only the action and the error key (FR-070).
pub fn log_entry(done: &TokenDone) -> (&'static str, Vec<(&'static str, String)>) {
    let action = match done.action {
        TokenAction::Get => "get",
        TokenAction::Refresh => "refresh",
    };
    let mut values = vec![("action", action.to_owned())];
    match &done.result {
        Ok(_) => ("token_finished", values),
        Err(message) => {
            values.push(("error", message.key.to_owned()));
            ("token_failed", values)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_remaining_time_has_full_minutes() {
        let text = |seconds| {
            let remaining = Some(Duration::from_secs(seconds));
            let message = state_text(TokenState::Active { remaining });
            (message.key, message.args)
        };
        assert_eq!(text(59), ("tui.token.active_short", vec![]));
        let minutes = |count: &str| ("tui.token.active_minutes", vec![("minutes", count.into())]);
        assert_eq!(text(60), minutes("1"));
        assert_eq!(text(3599), minutes("59"));
        let endless = state_text(TokenState::Active { remaining: None });
        assert_eq!(endless.key, "tui.token.active");
    }

    #[test]
    fn the_debug_output_has_no_token() {
        let shown = ShownToken::Plain(Arc::from("tk-1"));
        assert_eq!(format!("{shown:?}"), "Plain");
    }
}
