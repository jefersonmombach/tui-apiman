//! Actions (inputs of `update`) and effects (outputs that the runtime runs).

use apiman_engine::report::Message;

use super::state::TaskKind;

/// Something that the user or a background task did.
#[derive(Clone, Debug)]
pub enum Action {
    /// The user asks to leave the workspace.
    Quit,
    /// The focus moves to the next panel.
    NextPanel,
    /// The focus moves to the previous panel.
    PreviousPanel,
    /// The terminal changed its size, so the next frame is new.
    Resize,
    /// The open window closes.
    CloseOverlay,
    /// A message of a background task. Its generation number decides whether it applies.
    Task {
        kind: TaskKind,
        generation: u64,
        event: TaskEvent,
    },
}

/// A message of a background task.
#[derive(Clone, Debug)]
pub enum TaskEvent {
    /// The task ended. A message, if there is one, becomes the status.
    Completed(Option<Message>),
}

/// Work that `update` asks the runtime to do. `update` itself does none of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Leave the workspace and restore the terminal.
    Quit,
}
