//! The state that a run session keeps between runs: captured values and known secrets.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use apiman_core::redact::Redactor;
use apiman_core::response::ResponseModel;

use crate::oauth2::TokenStore;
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
    /// The OAuth 2.0 tokens.
    pub(crate) tokens: TokenStore,
}

impl RunSession {
    /// The OAuth 2.0 tokens of the session. A copy of the handle stays connected until `clear`.
    pub fn tokens(&self) -> &TokenStore {
        &self.tokens
    }

    /// Deletes the captured values, the known secrets, and all tokens. An earlier copy of the
    /// token handle is then also empty (FR-039).
    pub fn clear(&mut self) {
        self.tokens.clear_all();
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

    /// Called before the send of a step that uses an OAuth 2.0 token.
    fn token_attached(&mut self, _index: usize) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_also_empties_an_earlier_copy_of_the_token_handle() {
        let mut session = RunSession::default();
        let copy = session.tokens().clone();
        let key = crate::oauth2::TokenKey::new(None, crate::oauth2::test_config());
        copy.entry(&key)
            .set(Some(crate::oauth2::test_token("tk-123456")));
        assert!(session.tokens().access_token(&key).is_some());
        session.clear();
        assert!(copy.access_token(&key).is_none());
        assert!(session.tokens().access_token(&key).is_none());
    }
}
