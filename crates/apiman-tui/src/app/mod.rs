//! Application state, actions, effects, and the update function (R3). `update` does no input,
//! no output, and no waiting. It returns the effects, and the runtime runs them.

mod action;
mod collection;
pub mod dialog;
pub mod editor;
pub mod manage;
pub mod responses;
pub mod runs;
mod save;
mod state;
pub mod tree;
mod update;

pub use action::{Action, Effect, SaveFailure, TaskEvent, TextEdit};
pub use dialog::{Choice, Dialog, DialogKind};
pub use editor::OpenRequest;
pub use state::{AppState, Focus, Overlay, Status, TaskKind, Workspace};
pub use update::{Update, update};
