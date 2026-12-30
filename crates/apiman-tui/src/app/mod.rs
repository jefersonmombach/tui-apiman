//! Application state, actions, effects, and the update function (R3). `update` does no input,
//! no output, and no waiting. It returns the effects, and the runtime runs them.

mod action;
pub mod dialog;
mod state;
mod update;

pub use action::{Action, Effect, TaskEvent};
pub use dialog::{Choice, Dialog, DialogKind};
pub use state::{AppState, Focus, Overlay, Status, TaskKind, Workspace};
pub use update::{Update, update};
