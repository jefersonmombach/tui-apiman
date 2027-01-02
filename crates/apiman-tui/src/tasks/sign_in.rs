//! The sign-in of a user: the browser, the callback listener, and the pasted text (R12, FR-046 to
//! FR-056). The core reads the requests and creates the pages, and the engine checks each callback.
//! This module only moves the bytes.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use apiman_core::auth::AuthError;
use apiman_core::auth::callback::{CallbackAddress, Incoming, PageStatus, page, read_request};
use apiman_core::error::CoreError;
use apiman_core::i18n::I18nCatalog;
use apiman_core::protocol::BoxFuture;
use apiman_engine::error::EngineError;
use apiman_engine::oauth2::{AuthorizationCode, OAuth2InteractiveAuthorizer, SignInRequest};
use apiman_engine::report::Message;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

use crate::app::sign_in::{Listening, SignInAttempt, SignInEvent};
use crate::app::{Action, Slot, TaskEvent, TaskKind};
use crate::browser::Browser;

/// The longest time of one sign-in.
pub const SIGN_IN_MINUTES: u64 = 5;
/// The longest time of one connection.
const CONNECTION_TIME: Duration = Duration::from_secs(5);
/// The largest start of a browser request.
const REQUEST_BYTES: usize = 8 * 1024;
/// The connections at the same time. The others wait.
const CONNECTIONS: usize = 16;

/// The pages for the browser. They have only translated texts, and no part of a request (FR-055).
#[derive(Debug)]
pub struct Pages {
    done: Vec<u8>,
    rejected: Vec<u8>,
    unrelated: Vec<u8>,
}

impl Pages {
    pub fn new(catalog: &I18nCatalog) -> Self {
        let text = |status, title, body| page(status, catalog.get(title), catalog.get(body));
        Self {
            done: text(
                PageStatus::Ok,
                "tui.sign_in.page.done_title",
                "tui.sign_in.page.done_text",
            ),
            rejected: text(
                PageStatus::BadRequest,
                "tui.sign_in.page.rejected_title",
                "tui.sign_in.page.rejected_text",
            ),
            unrelated: text(
                PageStatus::NotFound,
                "tui.sign_in.page.unrelated_title",
                "tui.sign_in.page.unrelated_text",
            ),
        }
    }
}

/// What each sign-in of the workspace needs.
#[derive(Clone)]
pub struct SignInTools {
    pub browser: Arc<dyn Browser>,
    pub pages: Arc<Pages>,
}

/// Asks the user of the workspace for a code. One value serves one run or one token action, and its
/// messages belong to that task.
pub struct Authorizer {
    tools: SignInTools,
    jobs: UnboundedSender<Action>,
    kind: TaskKind,
    generation: u64,
    /// Only one sign-in is active at a time.
    active: Mutex<()>,
}

impl Authorizer {
    pub fn new(
        tools: SignInTools,
        jobs: UnboundedSender<Action>,
        kind: TaskKind,
        generation: u64,
    ) -> Self {
        Self {
            tools,
            jobs,
            kind,
            generation,
            active: Mutex::new(()),
        }
    }

    fn send(&self, event: SignInEvent) {
        let _ = self.jobs.send(Action::Task {
            kind: self.kind,
            generation: self.generation,
            event: TaskEvent::SignIn(event),
        });
    }

    fn reject(&self, error: &EngineError) {
        self.send(SignInEvent::Rejected(Message::from(error)));
    }

    async fn sign_in(&self, request: &SignInRequest) -> Result<AuthorizationCode, EngineError> {
        let _one = self.active.lock().await;
        // Each end closes the dialog, also when a cancel drops this future. The guard comes before
        // the listeners, so the port is free when the dialog closes.
        let _end = OnEnd(self);
        let (listeners, path) = bind(request.callback()).await;
        let listening = match request.callback() {
            CallbackAddress::External => Listening::External,
            CallbackAddress::Local { .. } if listeners.is_empty() => Listening::PortInUse,
            CallbackAddress::Local { .. } => Listening::Waiting,
        };
        let (answers, mut pasted) = unbounded_channel();
        self.send(SignInEvent::Started(Slot::new(SignInAttempt::new(
            request.address().to_owned(),
            request.masked_address(),
            request.callback_address().to_owned(),
            listening,
            answers,
        ))));
        self.tools.browser.open(request.address());
        let limit = sleep(Duration::from_secs(SIGN_IN_MINUTES * 60));
        tokio::pin!(limit);
        let mut connections: JoinSet<Option<(TcpStream, String)>> = JoinSet::new();
        loop {
            tokio::select! {
                biased;
                () = &mut limit => {
                    let minutes = SIGN_IN_MINUTES;
                    return Err(AuthError::SignInTimeout { minutes }.into());
                }
                text = pasted.recv() => {
                    // The dialog closes the channel for a cancel.
                    let text = text.ok_or(AuthError::SignInCancelled)?;
                    match request.accept_pasted(&text) {
                        Err(error) if !is_final(&error) => self.reject(&error),
                        answer => return answer,
                    }
                }
                Some(received) = connections.join_next() => {
                    let Ok(Some((stream, query))) = received else {
                        continue;
                    };
                    let answer = request.accept_callback(&query);
                    let pages = &self.tools.pages;
                    let page = if answer.is_ok() { &pages.done } else { &pages.rejected };
                    respond(stream, page).await;
                    match answer {
                        Err(error) if !is_final(&error) => self.reject(&error),
                        answer => return answer,
                    }
                }
                stream = accept(&listeners), if connections.len() < CONNECTIONS => {
                    let (path, pages) = (path.clone(), Arc::clone(&self.tools.pages));
                    connections.spawn(receive(stream, path, pages));
                }
            }
        }
    }
}

impl OAuth2InteractiveAuthorizer for Authorizer {
    fn authorize<'a>(
        &'a self,
        request: &'a SignInRequest,
    ) -> BoxFuture<'a, Result<AuthorizationCode, EngineError>> {
        Box::pin(self.sign_in(request))
    }
}

struct OnEnd<'a>(&'a Authorizer);

impl Drop for OnEnd<'_> {
    fn drop(&mut self) {
        self.0.send(SignInEvent::Ended);
    }
}

/// Only an answer of the identity provider ends the sign-in. Each program of this computer can send
/// a different text to the port, and such a text must not stop a correct sign-in.
fn is_final(error: &EngineError) -> bool {
    matches!(
        error,
        EngineError::Core(CoreError::Auth(AuthError::Provider { .. }))
    )
}

/// The listeners of a callback address, and its path. An address with two hosts needs only one of
/// them, because some systems have no IPv6.
async fn bind(callback: &CallbackAddress) -> (Vec<TcpListener>, String) {
    let CallbackAddress::Local { hosts, port, path } = callback else {
        return (Vec::new(), String::new());
    };
    let mut listeners = Vec::new();
    for host in hosts {
        if let Ok(listener) = TcpListener::bind(SocketAddr::new(*host, *port)).await {
            listeners.push(listener);
        }
    }
    (listeners, path.clone())
}

/// The next connection of one of the listeners.
async fn accept(listeners: &[TcpListener]) -> TcpStream {
    loop {
        let accepted = match listeners {
            [] => std::future::pending().await,
            [one] => one.accept().await,
            [first, second, ..] => tokio::select! {
                accepted = first.accept() => accepted,
                accepted = second.accept() => accepted,
            },
        };
        match accepted {
            Ok((stream, _)) => return stream,
            // For example, the process has no free file. A short wait prevents a busy loop.
            Err(_) => sleep(Duration::from_millis(100)).await,
        }
    }
}

/// Reads one request. A callback comes back with its connection, because its page depends on the
/// check. An unrelated request gets its page here.
async fn receive(
    mut stream: TcpStream,
    path: String,
    pages: Arc<Pages>,
) -> Option<(TcpStream, String)> {
    let read = async {
        let mut bytes = Vec::new();
        let mut buffer = [0; 1024];
        loop {
            let count = stream
                .read(&mut buffer)
                .await
                .ok()
                .filter(|count| *count > 0)?;
            bytes.extend_from_slice(&buffer[..count]);
            match read_request(&bytes, &path) {
                Incoming::Incomplete if bytes.len() < REQUEST_BYTES => {}
                Incoming::Callback { query } if bytes.len() <= REQUEST_BYTES => {
                    return Some(query);
                }
                _ => return None,
            }
        }
    };
    match timeout(CONNECTION_TIME, read).await {
        Ok(Some(query)) => Some((stream, query)),
        Ok(None) => {
            respond(stream, &pages.unrelated).await;
            None
        }
        Err(_) => None,
    }
}

async fn respond(mut stream: TcpStream, page: &[u8]) {
    let write = async {
        stream.write_all(page).await?;
        stream.shutdown().await
    };
    let _ = timeout(CONNECTION_TIME, write).await;
}
