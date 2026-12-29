//! Progress events. All text is redacted and sanitized.

use crate::report::{RunStatus, StepResult, Summary};

/// The progress of a run. The index of a step starts at 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunEvent {
    RunStarted {
        total_steps: usize,
    },
    StepStarted {
        index: usize,
        name: String,
        path: String,
    },
    /// A skipped step has this event only.
    StepFinished {
        index: usize,
        result: Box<StepResult>,
    },
    RunFinished {
        status: RunStatus,
        summary: Summary,
    },
}
