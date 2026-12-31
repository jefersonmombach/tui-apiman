//! The state that a run session keeps between runs: captured values and known secrets.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use apiman_core::redact::Redactor;
use apiman_core::response::ResponseModel;

use crate::report::StepStatus;

/// The values that the runs of one session share. It exists only in RAM.
#[derive(Clone, Default)]
pub struct RunSession {
    /// The values that the steps captured, by variable name.
    pub(crate) captured: BTreeMap<String, String>,
    /// The known secret values. They grow until `clear`.
    pub(crate) secrets: BTreeSet<String>,
    /// The known values that are masked when they are at least 6 characters long.
    pub(crate) limited: BTreeSet<String>,
}

impl RunSession {
    /// Deletes the captured values and the known secrets.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl fmt::Debug for RunSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The values are secrets, so the output names no value.
        f.debug_struct("RunSession").finish_non_exhaustive()
    }
}

/// Receives the responses of a run.
///
/// The functions run on the engine task and must not block.
pub trait StepObserver: Send {
    /// The RAM limit of the next response body. It replaces `RunOptions::ram_limit` for
    /// that step.
    fn ram_limit(&mut self) -> u64;

    /// Called once for each step that started, before its `StepFinished` event. The
    /// response is not redacted. The redactor knows all secrets of the session.
    fn finished(
        &mut self,
        index: usize,
        status: StepStatus,
        response: Option<ResponseModel>,
        redactor: &Redactor,
    );
}
