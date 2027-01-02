//! Test support for the workspace (R18). The harness draws into a `TestBackend`, counts the
//! frames, and sends scripted inputs to the real event loop.
//!
//! Each test binary uses only part of this module, so unused items are allowed here.
#![allow(dead_code)]

pub mod fake;
pub mod identity;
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

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use apiman_core::i18n::I18nCatalog;
use apiman_tui::app::AppState;
use apiman_tui::browser::Browser;
use apiman_tui::clipboard::{Copy, Writer};
use apiman_tui::input::Input;
use apiman_tui::memory::MemoryReader;
use apiman_tui::preferences::Preferences;
use apiman_tui::render::layout::LayoutCache;
use apiman_tui::render::theme::Theme;
use apiman_tui::runtime::{Exit, InputSource, LoopContext, Summary, run_loop};
use apiman_tui::tasks::sign_in::{Pages, SignInTools};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use futures_core::Stream;
use ratatui::Terminal;
use ratatui::backend::{Backend, ClearType, TestBackend, WindowSize};
use ratatui::buffer::{Buffer, Cell as BufferCell};
use ratatui::layout::{Position, Size};
use tokio::sync::mpsc;
use unicode_width::UnicodeWidthStr;

/// A backend that counts the frames. Each frame ends with one `flush`.
pub struct Counting {
    pub inner: TestBackend,
    pub frames: Rc<Cell<usize>>,
    /// The last frame, for a test that reads the screen while the loop runs.
    pub shown: Rc<RefCell<Buffer>>,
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
        *self.shown.borrow_mut() = self.inner.buffer().clone();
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

impl InputSource for Scripted {}

/// A clipboard that keeps each write, so a test can count them.
#[derive(Default)]
pub struct Written(pub Vec<Copy>);

impl Writer for Written {
    fn write(&mut self, copy: &Copy) -> Result<(), String> {
        self.0.push(copy.clone());
        Ok(())
    }
}

/// A browser that only keeps the addresses. No test opens a real browser.
#[derive(Default)]
pub struct Opened(pub Mutex<Vec<String>>);

impl Browser for Opened {
    fn open(&self, address: &str) {
        self.0.lock().unwrap().push(address.to_owned());
    }
}

/// The sign-in tools of a test, with the texts in English.
pub fn tools() -> SignInTools {
    SignInTools {
        browser: Arc::new(Opened::default()),
        pages: Arc::new(Pages::new(&I18nCatalog::english())),
    }
}

/// A reader with scripted values. The last value stays. Without values, the screen has no
/// indicator.
#[derive(Default)]
pub struct Scale {
    pub values: VecDeque<Option<u64>>,
    pub reads: Rc<Cell<usize>>,
}

impl MemoryReader for Scale {
    fn resident_bytes(&mut self) -> Option<u64> {
        self.reads.set(self.reads.get() + 1);
        match self.values.len() {
            0 | 1 => self.values.front().copied().flatten(),
            _ => self.values.pop_front().flatten(),
        }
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

impl InputSource for Silent {}

/// The inputs that a test sends while the loop runs.
pub struct Typed(pub mpsc::UnboundedReceiver<Input>);

impl Stream for Typed {
    type Item = Input;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Input>> {
        self.0.poll_recv(cx)
    }
}

impl InputSource for Typed {}

/// A screen of the given size with a state, a catalog, and a theme.
pub struct Screen {
    pub terminal: Terminal<Counting>,
    pub frames: Rc<Cell<usize>>,
    pub state: AppState,
    pub catalog: I18nCatalog,
    pub theme: Theme,
    pub cache: LayoutCache,
    pub dirs: apiman_tui::paths::UserDirs,
    pub clipboard: Written,
    /// The addresses that the workspace opened in the browser.
    pub browser: Arc<Opened>,
    pub memory: Scale,
    /// The sender of the file jobs. Its receiver is dropped, so a job result is discarded.
    pub jobs: tokio::sync::mpsc::UnboundedSender<apiman_tui::app::Action>,
}

impl Screen {
    pub fn new(width: u16, height: u16, state: AppState) -> Self {
        let frames = Rc::new(Cell::new(0));
        let backend = Counting {
            inner: TestBackend::new(width, height),
            frames: Rc::clone(&frames),
            shown: Rc::default(),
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
            clipboard: Written::default(),
            browser: Arc::default(),
            memory: Scale::default(),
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

    /// Runs the real loop, its background tasks, and the script at the same time. The script is the
    /// user: it types keys, clicks, and reads the screen. The loop ends when the script ends.
    pub fn live(&mut self, script: impl AsyncFnOnce(User)) -> Summary {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (jobs, mut tasks) = mpsc::unbounded_channel();
        self.jobs = jobs;
        let (inputs, receiver) = mpsc::unbounded_channel();
        let user = User {
            inputs,
            shown: Rc::clone(&self.terminal.backend().shown),
            frames: Rc::clone(&self.frames),
        };
        let all = async {
            let run = self.run_with(Typed(receiver), &mut tasks, std::future::pending());
            tokio::join!(run, script(user)).0
        };
        // After a failed check, a task of the workspace can still wait for the user. The end of the
        // runtime must not wait for that task.
        let summary = catch_unwind(AssertUnwindSafe(|| runtime.block_on(all)));
        runtime.shutdown_timeout(Duration::from_secs(5));
        summary.unwrap_or_else(|panic| resume_unwind(panic))
    }

    /// Runs the loop with any input stream and any shutdown future.
    pub async fn run_with(
        &mut self,
        inputs: impl InputSource,
        tasks: &mut mpsc::UnboundedReceiver<apiman_tui::app::Action>,
        shutdown: impl Future<Output = ()>,
    ) -> Summary {
        let tools = SignInTools {
            browser: self.browser.clone(),
            pages: Arc::new(Pages::new(&self.catalog)),
        };
        run_loop(
            &mut self.terminal,
            LoopContext {
                state: &mut self.state,
                catalog: &self.catalog,
                theme: &self.theme,
                cache: &mut self.cache,
                dirs: &self.dirs,
                jobs: &self.jobs,
                clipboard: &mut self.clipboard,
                sign_in: &tools,
                memory: &mut self.memory,
            },
            inputs,
            tasks,
            shutdown,
        )
        .await
        .unwrap()
    }
}

/// The user of a live test.
pub struct User {
    inputs: mpsc::UnboundedSender<Input>,
    shown: Rc<RefCell<Buffer>>,
    pub frames: Rc<Cell<usize>>,
}

/// The longest time that a live test waits for a text on the screen.
const PATIENCE: Duration = Duration::from_secs(10);

impl User {
    pub fn key(&self, code: KeyCode) {
        self.input(Input::Key(code, KeyModifiers::NONE));
    }

    pub fn ctrl(&self, letter: char) {
        self.input(Input::Key(KeyCode::Char(letter), KeyModifiers::CONTROL));
    }

    /// Types each character as its own key. A capital letter comes with Shift, as terminals do.
    pub fn typed(&self, text: &str) {
        for letter in text.chars() {
            let modifiers = if letter.is_uppercase() {
                KeyModifiers::SHIFT
            } else {
                KeyModifiers::NONE
            };
            self.input(Input::Key(KeyCode::Char(letter), modifiers));
        }
    }

    pub fn input(&self, input: Input) {
        // After the end of the loop, nobody reads the inputs.
        let _ = self.inputs.send(input);
    }

    /// The text of the screen now.
    pub fn text(&self) -> String {
        buffer_text(&self.shown.borrow())
    }

    /// The first position of a text on the screen.
    pub fn find(&self, text: &str) -> Option<(u16, u16)> {
        let screen = self.text();
        screen.lines().enumerate().find_map(|(row, line)| {
            let column = line[..line.find(text)?].width();
            Some((column as u16, row as u16))
        })
    }

    pub fn click(&self, text: &str) {
        self.mouse(MouseEventKind::Down(MouseButton::Left), text);
    }

    pub fn wheel_down(&self, text: &str) {
        self.mouse(MouseEventKind::ScrollDown, text);
    }

    fn mouse(&self, kind: MouseEventKind, text: &str) {
        let (column, row) = self
            .find(text)
            .unwrap_or_else(|| panic!("no {text:?} on the screen:\n{}", self.text()));
        self.input(Input::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }));
    }

    /// Waits until the screen has the text.
    pub async fn sees(&self, text: &str) {
        self.until(&format!("{text:?}"), |screen| screen.contains(text))
            .await;
    }

    /// Waits until the screen does not have the text.
    pub async fn loses(&self, text: &str) {
        self.until(&format!("no {text:?}"), |screen| !screen.contains(text))
            .await;
    }

    pub async fn until(&self, what: &str, done: impl Fn(&str) -> bool) {
        let started = std::time::Instant::now();
        while !done(&self.text()) {
            assert!(
                started.elapsed() < PATIENCE,
                "the screen never shows {what}:\n{}",
                self.text()
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Lets the loop handle the inputs that were sent, also when they change nothing.
    pub async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    /// Waits until the loop has ended. A script that returns earlier closes the input.
    pub async fn exit(&self) {
        tokio::time::timeout(PATIENCE, self.inputs.closed())
            .await
            .expect("the loop ends");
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
