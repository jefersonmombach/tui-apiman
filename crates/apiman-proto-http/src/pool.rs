//! Idle connections and the connection driver.
//!
//! The caller's future drives each `hyper` connection. No task is spawned (R2). A dropped
//! future therefore closes its socket at once.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use hyper::client::conn::http1::{Connection, SendRequest};
use hyper_util::rt::TokioIo;

use crate::body::UploadBody;
use crate::tls::SettingsKey;

/// The most idle connections that the pool keeps.
pub const MAX_IDLE: usize = 16;

/// An idle connection that is older than this is closed at the next request.
pub const IDLE_LIMIT: Duration = Duration::from_secs(60);

/// The target and the route of one connection. Only equal routes share a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The scheme, host, and port of the target.
    pub origin: (String, String, u16),
    /// The proxy host and port, or `None` for a direct connection.
    pub proxy: Option<(String, u16)>,
    /// The TLS settings of an HTTPS route, or `None` for HTTP.
    pub settings: Option<SettingsKey>,
}

/// A byte stream that `hyper` can drive: plain TCP now, TLS streams later.
pub trait Transport: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static {}

impl<T> Transport for T where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static
{
}

/// The connection driver. It must run while a request or a response body is in progress.
pub type Driver<I> = Pin<Box<Connection<TokioIo<I>, UploadBody>>>;

/// One open connection that can take another request.
pub struct IdleConnection<I: Transport> {
    pub route: Route,
    pub sender: SendRequest<UploadBody>,
    pub driver: Driver<I>,
    pub last_used: Instant,
}

impl<I: Transport> IdleConnection<I> {
    /// True when the connection can take a request. The driver is polled one time.
    fn is_alive(&mut self) -> bool {
        if self.sender.is_closed() {
            return false;
        }
        // A waker that does nothing is enough. The next request polls the driver again with
        // its own waker, before it waits for I/O.
        let mut context = Context::from_waker(Waker::noop());
        matches!(self.driver.as_mut().poll(&mut context), Poll::Pending)
    }
}

/// The idle connections of one executor.
pub struct Pool<I: Transport> {
    idle: VecDeque<IdleConnection<I>>,
}

impl<I: Transport> Default for Pool<I> {
    fn default() -> Self {
        Self {
            idle: VecDeque::new(),
        }
    }
}

impl<I: Transport> Pool<I> {
    /// Removes the closed and expired connections. It runs only at a request.
    fn prune(&mut self, now: Instant) {
        self.idle.retain_mut(|connection| {
            now.saturating_duration_since(connection.last_used) < IDLE_LIMIT
                && connection.is_alive()
        });
    }

    /// Takes the most recent idle connection of an equal route, if one is alive.
    pub fn take(&mut self, route: &Route, now: Instant) -> Option<IdleConnection<I>> {
        self.prune(now);
        let index = self
            .idle
            .iter()
            .rposition(|connection| connection.route == *route)?;
        self.idle.remove(index)
    }

    /// Stores a connection after its response and its upload are complete. The oldest
    /// connection goes first when the pool is full.
    pub fn put(&mut self, mut connection: IdleConnection<I>, now: Instant) {
        self.prune(now);
        while self.idle.len() >= MAX_IDLE {
            self.idle.pop_front();
        }
        connection.last_used = now;
        self.idle.push_back(connection);
    }

    /// Drops every idle connection.
    pub fn clear(&mut self) {
        self.idle.clear();
    }

    /// The number of idle connections.
    #[cfg_attr(not(test), expect(dead_code, reason = "used by the tests"))]
    pub fn len(&self) -> usize {
        self.idle.len()
    }

    /// True when no connection is idle.
    #[cfg_attr(not(test), expect(dead_code, reason = "used by the tests"))]
    pub fn is_empty(&self) -> bool {
        self.idle.is_empty()
    }
}

/// Why the driver stopped before the awaited work was done.
#[derive(Debug)]
pub enum DriveFailure {
    /// The connection failed.
    Connection(hyper::Error),
    /// The connection ended while the work was still open.
    Ended,
}

/// Runs `future` while the connection `driver` makes progress.
///
/// The driver must be polled, because `hyper` writes the upload and reads the response
/// through it. When the driver ends first, the work cannot finish, and this returns an error.
pub async fn drive<I, T, F>(driver: &mut Driver<I>, future: F) -> Result<T, DriveFailure>
where
    I: Transport,
    F: Future<Output = T>,
{
    let mut future = std::pin::pin!(future);
    let mut ended: Option<Result<(), hyper::Error>> = None;
    std::future::poll_fn(|cx| {
        if ended.is_none()
            && let Poll::Ready(result) = driver.as_mut().poll(cx)
        {
            ended = Some(result);
        }
        if let Poll::Ready(value) = future.as_mut().poll(cx) {
            return Poll::Ready(Ok(value));
        }
        match ended.take() {
            None => Poll::Pending,
            Some(Ok(())) => Poll::Ready(Err(DriveFailure::Ended)),
            Some(Err(error)) => Poll::Ready(Err(DriveFailure::Connection(error))),
        }
    })
    .await
}

/// Opens a `hyper` HTTP/1 connection over `io`. The returned driver must be polled.
pub async fn open<I>(io: I) -> Result<(SendRequest<UploadBody>, Driver<I>), hyper::Error>
where
    I: Transport,
{
    let (sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(io)).await?;
    Ok((sender, Box::pin(connection)))
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use tokio::io::DuplexStream;

    use super::*;

    fn run<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .unwrap()
            .block_on(future)
    }

    fn route(proxy: Option<(&str, u16)>) -> Route {
        Route {
            origin: ("http".to_owned(), "example.test".to_owned(), 80),
            proxy: proxy.map(|(host, port)| (host.to_owned(), port)),
            settings: None,
        }
    }

    /// Opens a connection over an in-memory pipe. The peer keeps the other end.
    async fn connection(
        now: Instant,
        route: Route,
    ) -> (IdleConnection<DuplexStream>, DuplexStream) {
        let (client, peer) = tokio::io::duplex(1024);
        let (sender, driver) = open(client).await.unwrap();
        (
            IdleConnection {
                route,
                sender,
                driver,
                last_used: now,
            },
            peer,
        )
    }

    #[test]
    fn a_live_connection_is_taken_once_for_an_equal_route() {
        run(async {
            let now = Instant::now();
            let mut pool = Pool::default();
            let (conn, _peer) = connection(now, route(None)).await;
            pool.put(conn, now);
            assert_eq!(pool.len(), 1);
            assert!(pool.take(&route(Some(("proxy.test", 3128))), now).is_none());
            assert!(pool.take(&route(None), now).is_some());
            assert!(pool.is_empty());
        });
    }

    #[test]
    fn a_closed_connection_is_discarded_at_the_next_request() {
        run(async {
            let now = Instant::now();
            let mut pool = Pool::default();
            let (conn, peer) = connection(now, route(None)).await;
            pool.put(conn, now);
            drop(peer);
            assert!(pool.take(&route(None), now).is_none());
            assert!(pool.is_empty());
        });
    }

    #[test]
    fn an_old_connection_is_discarded() {
        run(async {
            let now = Instant::now();
            let mut pool = Pool::default();
            let (conn, _peer) = connection(now, route(None)).await;
            pool.put(conn, now);
            let later = now + IDLE_LIMIT;
            assert!(pool.take(&route(None), later).is_none());
        });
    }

    #[test]
    fn the_pool_keeps_at_most_sixteen_connections() {
        run(async {
            let now = Instant::now();
            let mut pool = Pool::default();
            let mut peers = Vec::new();
            for _ in 0..MAX_IDLE + 1 {
                let (conn, peer) = connection(now, route(None)).await;
                peers.push(peer);
                pool.put(conn, now);
            }
            assert_eq!(pool.len(), MAX_IDLE);
        });
    }

    #[test]
    fn drive_reports_an_ended_connection() {
        run(async {
            let now = Instant::now();
            let (conn, peer) = connection(now, route(None)).await;
            let mut driver = conn.driver;
            drop(peer);
            match drive(&mut driver, pending::<()>()).await {
                Err(DriveFailure::Connection(error)) => assert!(error.is_incomplete_message()),
                other => panic!("expected a connection failure, got {other:?}"),
            }
        });
    }

    #[test]
    fn drive_returns_the_value_of_the_work() {
        run(async {
            let now = Instant::now();
            let (conn, _peer) = connection(now, route(None)).await;
            let mut driver = conn.driver;
            let value = drive(&mut driver, async { 7 }).await.unwrap();
            assert_eq!(value, 7);
        });
    }
}
