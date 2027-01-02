//! Application state, actions, effects, and the update function (R3). `update` does no input,
//! no output, and no waiting. It returns the effects, and the runtime runs them.

mod action;
pub mod choices;
mod collection;
pub mod copy;
pub mod dialog;
mod document;
pub mod editor;
pub mod environment;
pub mod environment_editor;
mod edits;
pub mod git;
pub mod manage;
pub mod response_view;
pub mod responses;
pub mod runs;
pub mod save;
pub mod secrets;
pub mod sign_in;
mod slot;
mod state;
pub mod token;
pub mod tree;
mod update;

pub use action::{Action, Effect, SaveFailure, TaskEvent, TextEdit};
pub use dialog::{Choice, Dialog, DialogKind};
pub use document::OpenDocument;
pub use editor::EntryPart;
pub use editor::OpenRequest;
pub use edits::commit_running_edit;
pub use slot::Slot;
pub use state::{
    AppState, CommentLoss, Focus, Overlay, Status, TaskKind, ViewRows, Work, Workspace,
    window_start,
};
pub use token::TokenButton;
pub use update::{Update, update};
