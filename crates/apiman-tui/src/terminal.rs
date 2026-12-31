//! The terminal state of the workspace: entry, restore, panic hook, suspend, and resume (R4,
//! FR-048, FR-079). Only this module and `clipboard.rs` write to the terminal outside a frame.

use std::backtrace::Backtrace;
use std::io::{self, Stdout, Write};
use std::panic;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

/// True between an entry and the next restore. Only one restore may run in this state.
static ENTERED: AtomicBool = AtomicBool::new(false);
/// True after a panic. The event loop stops before it draws another frame.
static PANICKED: AtomicBool = AtomicBool::new(false);

/// True while an external program has the terminal.
static SUSPENDED: AtomicBool = AtomicBool::new(false);

/// True while the mouse capture is on. The guard and the loop change it together.
static MOUSE_CAPTURE: AtomicBool = AtomicBool::new(false);

/// Starts or stops the mouse capture at once (FR-079). The loop calls it when the preference
/// changes.
pub fn set_mouse_capture(on: bool) -> io::Result<()> {
    if on {
        execute!(io::stdout(), EnableMouseCapture)?;
    } else {
        execute!(io::stdout(), DisableMouseCapture)?;
    }
    MOUSE_CAPTURE.store(on, Ordering::SeqCst);
    Ok(())
}
/// True when the keyboard enhancement flags were pushed and must be popped.
static KEYBOARD_PUSHED: AtomicBool = AtomicBool::new(false);

/// Claims the one restore that the current entry allows.
fn claim_restore() -> bool {
    ENTERED.swap(false, Ordering::SeqCst)
}

/// Restores the terminal. The guard, the panic hook, and the exit path all call it. Only the
/// first call of each entry does anything.
pub fn restore() {
    if !claim_restore() {
        return;
    }
    let mut output = io::stdout();
    if KEYBOARD_PUSHED.swap(false, Ordering::SeqCst) {
        let _ = execute!(output, PopKeyboardEnhancementFlags);
    }
    let _ = terminal::disable_raw_mode();
    let _ = execute!(
        output,
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen,
        Show
    );
    let _ = output.flush();
}

/// Starts the raw mode, the alternate screen, and the keyboard flags.
fn start_terminal() -> io::Result<()> {
    terminal::enable_raw_mode()?;
    ENTERED.store(true, Ordering::SeqCst);
    let mut output = io::stdout();
    execute!(output, EnterAlternateScreen, EnableBracketedPaste, Hide)?;
    // A terminal without the flags still shows `F5`, the key that always works.
    if terminal::supports_keyboard_enhancement().unwrap_or(false) {
        execute!(
            output,
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
        KEYBOARD_PUSHED.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// Gives the terminal back to the normal mode for an external program (R12). Call
/// `resume_workspace` after it ends.
pub fn suspend_workspace() {
    SUSPENDED.store(true, Ordering::SeqCst);
    restore();
}

/// True while an external program has the terminal. `Ctrl+C` is then a key of that program, so
/// the workspace ignores its signal (R12).
pub fn suspended() -> bool {
    SUSPENDED.load(Ordering::SeqCst)
}

/// Enters the workspace mode again after `suspend_workspace`. The mouse setting stays the same.
pub fn resume_workspace() -> io::Result<()> {
    SUSPENDED.store(false, Ordering::SeqCst);
    start_terminal()?;
    set_mouse_capture(MOUSE_CAPTURE.load(Ordering::SeqCst))
}

/// The workspace mode of the terminal. Dropping the guard restores the terminal.
pub struct TerminalGuard {}

impl TerminalGuard {
    /// Enters the workspace mode. `mouse` starts the mouse capture (FR-079).
    pub fn enter(mouse: bool) -> io::Result<Self> {
        let mut guard = Self {};
        guard.start()?;
        guard.set_mouse(mouse)?;
        Ok(guard)
    }

    /// Starts the raw mode, the alternate screen, and the keyboard flags.
    fn start(&mut self) -> io::Result<()> {
        start_terminal()
    }

    /// Starts or stops the mouse capture at once.
    pub fn set_mouse(&mut self, on: bool) -> io::Result<()> {
        set_mouse_capture(on)
    }

    /// Gives the terminal back to the normal mode, for example for an external editor.
    /// Call `resume` to enter the workspace mode again.
    pub fn suspend(&mut self) {
        restore();
    }

    /// Enters the workspace mode again after `suspend`. The mouse setting stays the same.
    pub fn resume(&mut self) -> io::Result<()> {
        self.start()?;
        let mouse = MOUSE_CAPTURE.load(Ordering::SeqCst);
        self.set_mouse(mouse)
    }

    /// The ratatui terminal on the standard output. It draws only in the workspace mode.
    pub fn backend() -> io::Result<Terminal<CrosstermBackend<Stdout>>> {
        Terminal::new(CrosstermBackend::new(io::stdout()))
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore();
    }
}

/// A panic hook of the standard library.
type Hook = Box<dyn Fn(&panic::PanicHookInfo<'_>) + Sync + Send + 'static>;

/// The panic hook of the workspace. It restores the terminal, and then calls the hook that was
/// set before. It writes a stack trace when that hook wrote none.
pub struct PanicHook {
    original: Arc<Hook>,
}

/// Installs the panic hook. Call `PanicHook::uninstall` before the function returns.
pub fn install_panic_hook() -> PanicHook {
    let original = Arc::new(panic::take_hook());
    let for_workspace = Arc::clone(&original);
    panic::set_hook(Box::new(move |information| {
        PANICKED.store(true, Ordering::SeqCst);
        restore();
        for_workspace(information);
        if !backtrace_requested() {
            let mut error = io::stderr();
            let _ = writeln!(error, "{}", Backtrace::force_capture());
        }
    }));
    PanicHook { original }
}

impl PanicHook {
    /// Sets the hook of the program before the workspace again.
    pub fn uninstall(self) {
        let original = self.original;
        panic::set_hook(Box::new(move |information| original(information)));
    }
}

/// True when a panic happened in this process.
pub fn panicked() -> bool {
    PANICKED.load(Ordering::SeqCst)
}

/// True when the environment asks for a backtrace, so the standard hook writes one.
fn backtrace_requested() -> bool {
    std::env::var_os("RUST_BACKTRACE").is_some_and(|value| value != "0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restore_is_claimed_only_once_per_entry() {
        ENTERED.store(true, Ordering::SeqCst);
        assert!(claim_restore());
        assert!(!claim_restore());
        ENTERED.store(true, Ordering::SeqCst);
        assert!(claim_restore());
    }

    #[test]
    fn a_backtrace_is_requested_only_by_a_value_other_than_zero() {
        // The variable is read from the environment of the test process only in this form.
        let text = std::env::var_os("RUST_BACKTRACE");
        let expected = text.is_some_and(|value| value != "0");
        assert_eq!(backtrace_requested(), expected);
    }
}
