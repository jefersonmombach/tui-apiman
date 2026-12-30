//! Writes to the standard streams. These are the only writes to stdout and stderr.

use std::io::{self, IsTerminal, Write};

use apiman_core::i18n::I18nCatalog;
use apiman_core::sanitize::sanitize;

/// The colors that a stream may use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Colors {
    pub stdout: bool,
    pub stderr: bool,
}

/// The color decision of one stream (data-model "Color decision"). It is on only when all
/// these conditions are true: the stream is a terminal, `--no-color` is absent, `TERM` is not
/// `dumb`, and `NO_COLOR` is unset or empty.
pub fn color_allowed(
    is_terminal: bool,
    no_color_flag: bool,
    term: Option<&str>,
    no_color: Option<&str>,
) -> bool {
    is_terminal
        && !no_color_flag
        && term != Some("dumb")
        && no_color.is_none_or(|value| value.is_empty())
}

/// The color decision of both streams, from the process environment.
pub fn detect(no_color_flag: bool) -> Colors {
    let term = std::env::var("TERM").ok();
    let no_color = std::env::var("NO_COLOR").ok();
    let decide = |terminal: bool| {
        color_allowed(
            terminal,
            no_color_flag,
            term.as_deref(),
            no_color.as_deref(),
        )
    };
    let colors = Colors {
        stdout: decide(io::stdout().is_terminal()),
        stderr: decide(io::stderr().is_terminal()),
    };
    if colors.stdout || colors.stderr {
        enable_ansi();
    }
    colors
}

/// Turns on ANSI escape codes in the Windows console. It does nothing on other systems.
fn enable_ansi() {
    #[cfg(windows)]
    let _ = anstyle_query::windows::enable_ansi_colors();
}

/// Wraps text in an ANSI color code when the color is on.
pub fn paint(text: &str, code: &str, on: bool) -> String {
    if on {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

/// Writes text to stdout without a line end.
pub fn stdout(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

/// The marker that splits a prefixed message into the prefix and the message.
const MARKER: &str = "\u{1}";

/// Writes one line to stderr with a prefix. The prefix gets the color.
fn prefixed_line(
    catalog: &I18nCatalog,
    key: &str,
    message: &str,
    code: &str,
    color: bool,
) -> io::Result<()> {
    let shaped = catalog.format(key, &[("message", MARKER)]);
    let message = sanitize(message);
    let line = match shaped.split_once(MARKER) {
        Some((head, tail)) => {
            let word = head.trim_end();
            let spaces = &head[word.len()..];
            format!("{}{spaces}{message}{tail}", paint(word, code, color))
        }
        None => shaped,
    };
    stderr_line(&line)
}

/// Writes one line to stderr with the error prefix.
pub fn error_line(catalog: &I18nCatalog, message: &str, color: bool) -> io::Result<()> {
    prefixed_line(catalog, "cli.error.prefix", message, "1;31", color)
}

/// Writes one line to stderr with the warning prefix.
pub fn warning_line(catalog: &I18nCatalog, message: &str, color: bool) -> io::Result<()> {
    prefixed_line(catalog, "cli.warning.prefix", message, "33", color)
}

/// Writes one complete line to stderr. The caller sanitizes each argument. The line can hold
/// the color codes of the program.
pub fn stderr_line(line: &str) -> io::Result<()> {
    let mut err = io::stderr().lock();
    err.write_all(line.as_bytes())?;
    err.write_all(b"\n")?;
    err.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rule_turns_the_color_off() {
        assert!(color_allowed(true, false, Some("xterm"), None));
        assert!(
            color_allowed(true, false, None, Some("")),
            "an empty NO_COLOR keeps the colors"
        );
        assert!(!color_allowed(false, false, Some("xterm"), None));
        assert!(!color_allowed(true, true, Some("xterm"), None));
        assert!(!color_allowed(true, false, Some("dumb"), None));
        assert!(!color_allowed(true, false, Some("xterm"), Some("1")));
    }

    #[test]
    fn paint_adds_codes_only_when_on() {
        assert_eq!(paint("PASS", "32", false), "PASS");
        assert_eq!(paint("PASS", "32", true), "\u{1b}[32mPASS\u{1b}[0m");
    }
}
