//! Helpers for the unit tests of this crate.

use std::future::Future;
use std::task::Poll;

/// Polls two futures until both are done. The `macros` feature of tokio is not enabled.
pub async fn join2<A: Future, B: Future>(first: A, second: B) -> (A::Output, B::Output) {
    let mut first = std::pin::pin!(first);
    let mut second = std::pin::pin!(second);
    let mut first_done = None;
    let mut second_done = None;
    std::future::poll_fn(|cx| {
        if first_done.is_none()
            && let Poll::Ready(value) = first.as_mut().poll(cx)
        {
            first_done = Some(value);
        }
        if second_done.is_none()
            && let Poll::Ready(value) = second.as_mut().poll(cx)
        {
            second_done = Some(value);
        }
        match (first_done.take(), second_done.take()) {
            (Some(a), Some(b)) => Poll::Ready((a, b)),
            (a, b) => {
                first_done = a;
                second_done = b;
                Poll::Pending
            }
        }
    })
    .await
}

/// Runs a future on a single-threaded runtime.
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}
