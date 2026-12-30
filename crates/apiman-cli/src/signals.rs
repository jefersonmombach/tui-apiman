//! Signal handling on its own thread (R8, FR-094, FR-095).
//!
//! The first signal cancels the run. The second signal ends the process with exit code 130.

use std::io;
use std::sync::mpsc;

use apiman_engine::cancel::CancelToken;

/// The exit code of a second signal.
const SECOND_SIGNAL_EXIT: i32 = 130;

/// Starts the signal thread. It returns only after the signal handlers are active.
pub fn start(cancel: CancelToken) -> io::Result<()> {
    let (ready, registered) = mpsc::channel::<io::Result<()>>();
    std::thread::Builder::new()
        .name("apiman-signals".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            runtime.block_on(async move {
                let mut streams = match Streams::register() {
                    Ok(streams) => streams,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let _ = ready.send(Ok(()));
                streams.next().await;
                cancel.cancel();
                streams.next().await;
                std::process::exit(SECOND_SIGNAL_EXIT);
            });
        })?;
    registered
        .recv()
        .map_err(|_| io::Error::other("the signal thread stopped"))?
}

#[cfg(unix)]
struct Streams {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Streams {
    fn register() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    async fn next(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

#[cfg(not(unix))]
struct Streams;

#[cfg(not(unix))]
impl Streams {
    fn register() -> io::Result<Self> {
        Ok(Self)
    }

    async fn next(&mut self) {
        let _ = tokio::signal::ctrl_c().await;
    }
}
