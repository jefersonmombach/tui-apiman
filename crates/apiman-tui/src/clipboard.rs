//! The clipboard (R11, FR-032 to FR-034, FR-081). One pure function chooses the method from the
//! preference and the environment. The write happens on the UI thread between two frames, and the
//! native clipboard lives until the exit, because the program that copied the text supplies it.

use std::io::{self, Write};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::preferences::ClipboardMode;

/// The encoded text that a terminal accepts in one OSC 52 sequence (R11).
pub const OSC52_LIMIT: usize = 74_994;
/// The text that the native clipboard accepts (R11).
pub const NATIVE_LIMIT: usize = 32 * 1024 * 1024;

/// What tmux allows, from its two settings (R11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmuxSetting {
    /// `set-clipboard` is `on`: the plain sequence works.
    Plain,
    /// `allow-passthrough` is `on` or `all`: the sequence goes wrapped.
    Passthrough,
    /// Neither setting allows it.
    Blocked,
}

/// The facts that the choice needs. They are read once when the workspace starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    /// `SSH_CONNECTION` or `SSH_TTY` is set.
    pub ssh: bool,
    /// `TMUX` is set, and these are the tmux options that it allows.
    pub tmux: Option<TmuxSetting>,
}

/// How the text is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Native,
    Osc52(Wrap),
    /// Blocked by tmux. The notice names the setting that must change.
    Blocked,
}

/// How an OSC 52 sequence reaches the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    Plain,
    /// The tmux passthrough form.
    Tmux,
}

/// The method of a copy. It is a pure function of the preference and the environment, so each row
/// of the table in R11 is a test.
pub fn select(mode: ClipboardMode, environment: Environment) -> Method {
    let osc52 = match environment.tmux {
        None => Method::Osc52(Wrap::Plain),
        Some(TmuxSetting::Plain) => Method::Osc52(Wrap::Plain),
        Some(TmuxSetting::Passthrough) => Method::Osc52(Wrap::Tmux),
        Some(TmuxSetting::Blocked) => Method::Blocked,
    };
    match mode {
        ClipboardMode::Native => Method::Native,
        ClipboardMode::Osc52 => osc52,
        ClipboardMode::Auto if environment.ssh => osc52,
        ClipboardMode::Auto if environment.tmux.is_some() => match osc52 {
            Method::Blocked => Method::Native,
            other => other,
        },
        ClipboardMode::Auto => Method::Native,
    }
}

/// The tmux setting from the two options. `set-clipboard` comes first, then `allow-passthrough`.
pub fn tmux_setting(set_clipboard: &str, allow_passthrough: &str) -> TmuxSetting {
    if set_clipboard.trim() == "on" {
        TmuxSetting::Plain
    } else if matches!(allow_passthrough.trim(), "on" | "all") {
        TmuxSetting::Passthrough
    } else {
        TmuxSetting::Blocked
    }
}

/// A copy that the UI thread writes between two frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    pub text: Arc<str>,
    pub method: Method,
}

/// The reason a copy is refused before any write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The text is too large for the method.
    TooLarge,
    /// The method is blocked by tmux.
    Blocked,
}

/// Checks the text against the limit of the method. The text is never copied in part.
pub fn check(method: Method, text: &str) -> Result<(), Refusal> {
    check_length(method, text.len() as u64)
}

/// Checks a text of this many bytes, before it is read.
pub fn check_length(method: Method, bytes: u64) -> Result<(), Refusal> {
    match method {
        Method::Blocked => Err(Refusal::Blocked),
        Method::Native if bytes > NATIVE_LIMIT as u64 => Err(Refusal::TooLarge),
        Method::Osc52(_) if encoded_len(bytes) > OSC52_LIMIT as u64 => Err(Refusal::TooLarge),
        _ => Ok(()),
    }
}

/// The length of the base64 text of this many bytes.
fn encoded_len(bytes: u64) -> u64 {
    bytes.div_ceil(3) * 4
}

/// The OSC 52 sequence for the text. The tmux form wraps it and doubles each escape.
pub fn osc52_sequence(text: &str, wrap: Wrap) -> String {
    let sequence = format!("\x1b]52;c;{}\x07", STANDARD.encode(text));
    match wrap {
        Wrap::Plain => sequence,
        Wrap::Tmux => format!("\x1bPtmux;{}\x1b\\", sequence.replace('\x1b', "\x1b\x1b")),
    }
}

/// Puts a copied text in a clipboard. The tests use a different one than the workspace.
pub trait Writer {
    /// Writes the text one time. The error does not contain the text.
    fn write(&mut self, copy: &Copy) -> Result<(), String>;
}

/// A clipboard of the system that takes a text.
pub trait NativeWriter {
    fn write(&mut self, text: &str) -> Result<(), String>;
}

/// The clipboard of the workspace: the native one, and the output of the terminal for OSC 52.
pub struct System<N, W> {
    pub native: N,
    pub output: W,
}

impl<N: NativeWriter, W: Write> Writer for System<N, W> {
    fn write(&mut self, copy: &Copy) -> Result<(), String> {
        match copy.method {
            Method::Native => self.native.write(&copy.text),
            Method::Osc52(wrap) => {
                write_osc52(&mut self.output, &copy.text, wrap).map_err(|error| error.to_string())
            }
            Method::Blocked => Ok(()),
        }
    }
}

/// The native clipboard, kept until the exit.
#[derive(Default)]
pub struct Native {
    clipboard: Option<arboard::Clipboard>,
}

impl NativeWriter for Native {
    /// Puts the text in the native clipboard. The error does not contain the text.
    fn write(&mut self, text: &str) -> Result<(), String> {
        if self.clipboard.is_none() {
            let clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
            self.clipboard = Some(clipboard);
        }
        match self.clipboard.as_mut() {
            Some(clipboard) => clipboard
                .set_text(text.to_owned())
                .map_err(|error| error.to_string()),
            None => Err("no clipboard".to_owned()),
        }
    }
}

/// Writes an OSC 52 sequence to the output, and flushes it so the terminal gets it now.
pub fn write_osc52(output: &mut impl Write, text: &str, wrap: Wrap) -> io::Result<()> {
    output.write_all(osc52_sequence(text, wrap).as_bytes())?;
    output.flush()
}

/// The environment of this process. It runs `tmux` only inside tmux, and at the start, so the
/// copy itself never waits for a process.
pub fn environment_from_process() -> Environment {
    let ssh = std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some();
    let tmux = std::env::var_os("TMUX").map(|_| {
        let option = |name: &str| {
            std::process::Command::new("tmux")
                .args(["show-options", "-gv", name])
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
                .unwrap_or_default()
        };
        tmux_setting(&option("set-clipboard"), &option("allow-passthrough"))
    });
    Environment { ssh, tmux }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Environment = Environment {
        ssh: false,
        tmux: None,
    };

    fn in_tmux(setting: TmuxSetting) -> Environment {
        Environment {
            ssh: false,
            tmux: Some(setting),
        }
    }

    #[test]
    fn native_is_always_native() {
        assert_eq!(select(ClipboardMode::Native, PLAIN), Method::Native);
        assert_eq!(
            select(ClipboardMode::Native, in_tmux(TmuxSetting::Blocked)),
            Method::Native
        );
    }

    #[test]
    fn osc52_is_always_osc52_and_blocked_by_tmux_when_the_settings_block_it() {
        assert_eq!(
            select(ClipboardMode::Osc52, PLAIN),
            Method::Osc52(Wrap::Plain)
        );
        assert_eq!(
            select(ClipboardMode::Osc52, in_tmux(TmuxSetting::Plain)),
            Method::Osc52(Wrap::Plain)
        );
        assert_eq!(
            select(ClipboardMode::Osc52, in_tmux(TmuxSetting::Passthrough)),
            Method::Osc52(Wrap::Tmux)
        );
        assert_eq!(
            select(ClipboardMode::Osc52, in_tmux(TmuxSetting::Blocked)),
            Method::Blocked
        );
    }

    #[test]
    fn auto_without_ssh_or_tmux_is_native() {
        assert_eq!(select(ClipboardMode::Auto, PLAIN), Method::Native);
    }

    #[test]
    fn auto_in_ssh_is_osc52() {
        let ssh = Environment {
            ssh: true,
            tmux: None,
        };
        assert_eq!(select(ClipboardMode::Auto, ssh), Method::Osc52(Wrap::Plain));
    }

    #[test]
    fn auto_in_tmux_is_osc52_unless_tmux_blocks_it_then_native() {
        assert_eq!(
            select(ClipboardMode::Auto, in_tmux(TmuxSetting::Plain)),
            Method::Osc52(Wrap::Plain)
        );
        assert_eq!(
            select(ClipboardMode::Auto, in_tmux(TmuxSetting::Passthrough)),
            Method::Osc52(Wrap::Tmux)
        );
        assert_eq!(
            select(ClipboardMode::Auto, in_tmux(TmuxSetting::Blocked)),
            Method::Native
        );
    }

    #[test]
    fn auto_in_ssh_and_tmux_that_blocks_says_so_instead_of_using_native() {
        let both = Environment {
            ssh: true,
            tmux: Some(TmuxSetting::Blocked),
        };
        assert_eq!(select(ClipboardMode::Auto, both), Method::Blocked);
    }

    #[test]
    fn the_tmux_settings_are_read_in_their_order() {
        assert_eq!(tmux_setting("on", "off"), TmuxSetting::Plain);
        assert_eq!(tmux_setting("off", "on"), TmuxSetting::Passthrough);
        assert_eq!(tmux_setting("off", "all"), TmuxSetting::Passthrough);
        assert_eq!(tmux_setting("off", "off"), TmuxSetting::Blocked);
        assert_eq!(tmux_setting("", ""), TmuxSetting::Blocked);
    }

    #[test]
    fn an_osc52_sequence_encodes_the_text() {
        assert_eq!(osc52_sequence("hi", Wrap::Plain), "\x1b]52;c;aGk=\x07");
    }

    #[test]
    fn the_tmux_form_doubles_the_escapes_and_wraps_the_sequence() {
        assert_eq!(
            osc52_sequence("hi", Wrap::Tmux),
            "\x1bPtmux;\x1b\x1b]52;c;aGk=\x07\x1b\\"
        );
    }

    #[test]
    fn a_text_above_the_osc52_limit_is_refused_before_any_write() {
        let fits = "a".repeat(OSC52_LIMIT / 4 * 3);
        assert_eq!(check(Method::Osc52(Wrap::Plain), &fits), Ok(()));
        let too_big = "a".repeat(OSC52_LIMIT / 4 * 3 + 3);
        assert_eq!(
            check(Method::Osc52(Wrap::Plain), &too_big),
            Err(Refusal::TooLarge)
        );
    }

    #[test]
    fn a_text_above_the_native_limit_is_refused() {
        assert_eq!(check(Method::Native, "abc"), Ok(()));
        let big = "a".repeat(NATIVE_LIMIT + 1);
        assert_eq!(check(Method::Native, &big), Err(Refusal::TooLarge));
    }

    #[test]
    fn a_blocked_method_refuses_every_text() {
        assert_eq!(check(Method::Blocked, "x"), Err(Refusal::Blocked));
    }
}
