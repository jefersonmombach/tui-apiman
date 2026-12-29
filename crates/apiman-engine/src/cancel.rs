//! Cancellation of a run.

use std::sync::Arc;

use tokio::sync::watch;

/// Cancels a run. All copies of a token share one state.
#[derive(Clone, Debug)]
pub struct CancelToken(Arc<watch::Sender<bool>>);

impl CancelToken {
    pub fn new() -> Self {
        Self(Arc::new(watch::Sender::new(false)))
    }

    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }

    /// Completes after a cancellation, also when the cancellation came first.
    pub(crate) async fn cancelled(&self) {
        // The sender lives in `self`, so the channel cannot close.
        let _ = self.0.subscribe().wait_for(|cancelled| *cancelled).await;
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn completes_for_an_earlier_and_a_later_cancel() {
        let token = CancelToken::new();
        let copy = token.clone();
        assert!(!copy.is_cancelled());
        tokio::join!(copy.cancelled(), async { token.cancel() });
        copy.cancelled().await;
        assert!(copy.is_cancelled());
    }
}
