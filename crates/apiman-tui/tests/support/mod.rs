//! Test support for the workspace (R18). The harness draws into a `TestBackend`, counts the
//! frames, and sends scripted inputs to the real event loop.
//!
//! Each test binary uses only part of this module, so unused items are allowed here.
#![allow(dead_code)]

pub mod fake;
pub mod places;

/// Counts the allocations that a closure makes on this thread, with the crate `allocation-counter`.
/// That crate holds the `unsafe` code of the counting allocator; this module has none. Only the
/// allocations of the current thread are counted, so the measurement is not disturbed by others.
pub fn allocations<T>(closure: impl FnOnce() -> T) -> (T, u64) {
    let mut value = None;
    let info = allocation_counter::measure(|| value = Some(closure()));
    (value.unwrap(), info.count_total)
}
#[cfg(unix)]
pub mod pty;

use std::cell::Cell;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use apiman_core::i18n::I18nCatalog;
use apiman_tui::app::AppState;
use apiman_tui::input::Input;
use apiman_tui::preferences::Preferences;
use apiman_tui::render::layout::LayoutCache;
use apiman_tui::render::theme::Theme;
use apiman_tui::runtime::{Exit, LoopContext, Summary, run_loop};
use futures_core::Stream;
use ratatui::Terminal;
use ratatui::backend::{Backend, ClearType, TestBackend, WindowSize};
use ratatui::buffer::{Buffer, Cell as BufferCell};
use ratatui::layout::{Position, Size};
use tokio::sync::mpsc;

/// A backend that counts the frames. Each frame ends with one `flush`.
pub struct Counting {
    pub inner: TestBackend,
    pub frames: Rc<Cell<usize>>,
}

impl Backend for Counting {
    type Error = std::convert::Infallible;

    fn draw<'a, I>(&mut self, content: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = (u16, u16, &'a BufferCell)>,
    {
        self.inner.draw(content)
    }

    fn hide_cursor(&mut self) -> Result<(), Self::Error> {
        self.inner.hide_cursor()
    }

    fn show_cursor(&mut self) -> Result<(), Self::Error> {
        self.inner.show_cursor()
    }

    fn get_cursor_position(&mut self) -> Result<Position, Self::Error> {
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> Result<(), Self::Error> {
        self.inner.set_cursor_position(position)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.inner.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> Result<(), Self::Error> {
        self.inner.clear_region(clear_type)
    }

    fn size(&self) -> Result<Size, Self::Error> {
        self.inner.size()
    }

    fn window_size(&mut self) -> Result<WindowSize, Self::Error> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        self.frames.set(self.frames.get() + 1);
        self.inner.flush()
    }
}

/// A stream of inputs that are ready at once and then end.
pub struct Scripted(pub VecDeque<Input>);

impl Stream for Scripted {
    type Item = Input;

    fn poll_next(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Input>> {
        Poll::Ready(self.0.pop_front())
    }
}

/// A stream that never has an input.
pub struct Silent;

impl Stream for Silent {
    type Item = Input;

    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Input>> {
        Poll::Pending
    }
}

/// A screen of the given size with a state, a catalog, and a theme.
pub struct Screen {
    pub terminal: Terminal<Counting>,
    pub frames: Rc<Cell<usize>>,
    pub state: AppState,
    pub catalog: I18nCatalog,
    pub theme: Theme,
    pub cache: LayoutCache,
    pub dirs: apiman_tui::paths::UserDirs,
    /// The sender of the file jobs. Its receiver is dropped, so a job result is discarded.
    pub jobs: tokio::sync::mpsc::UnboundedSender<apiman_tui::app::Action>,
}

impl Screen {
    pub fn new(width: u16, height: u16, state: AppState) -> Self {
        let frames = Rc::new(Cell::new(0));
        let backend = Counting {
            inner: TestBackend::new(width, height),
            frames: Rc::clone(&frames),
        };
        Self {
            terminal: Terminal::new(backend).unwrap(),
            frames,
            state,
            catalog: I18nCatalog::english(),
            theme: Theme::new(true, true),
            cache: LayoutCache::default(),
            jobs: tokio::sync::mpsc::unbounded_channel().0,
            dirs: apiman_tui::paths::UserDirs::default(),
        }
    }

    /// A screen with the default preferences and an empty state.
    pub fn blank(width: u16, height: u16) -> Self {
        Self::new(width, height, AppState::new(Preferences::default()))
    }

    /// The buffer of the last frame.
    pub fn buffer(&self) -> Buffer {
        self.terminal.backend().inner.buffer().clone()
    }

    /// The text of the last frame, one line per row.
    pub fn text(&self) -> String {
        buffer_text(&self.buffer())
    }

    /// Runs the real event loop with scripted inputs. The loop ends when the inputs end.
    pub fn drive(&mut self, inputs: Vec<Input>) -> Summary {
        let (_sender, mut tasks) = mpsc::unbounded_channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(self.run_with(Scripted(inputs.into()), &mut tasks, std::future::pending()))
    }

    /// Runs the loop with any input stream and any shutdown future.
    pub async fn run_with(
        &mut self,
        inputs: impl Stream<Item = Input> + Unpin,
        tasks: &mut mpsc::UnboundedReceiver<apiman_tui::app::Action>,
        shutdown: impl Future<Output = ()>,
    ) -> Summary {
        run_loop(
            &mut self.terminal,
            LoopContext {
                state: &mut self.state,
                catalog: &self.catalog,
                theme: &self.theme,
                cache: &mut self.cache,
                dirs: &self.dirs,
                jobs: &self.jobs,
            },
            inputs,
            tasks,
            shutdown,
        )
        .await
        .unwrap()
    }
}

/// The text of a buffer, one line per row.
pub fn buffer_text(buffer: &Buffer) -> String {
    let area = buffer.area;
    (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The exit of a summary, for tests that check it.
pub fn exit_of(summary: &Summary) -> Exit {
    summary.exit
}
