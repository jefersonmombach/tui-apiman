//! Command line entry point of tui-apiman.

mod app;
mod args;
mod console;
mod help;
mod locale;
mod protocols;
mod report;
mod run;
mod signals;
mod target;

// The workspace module uses this crate from task T030 on.
#[cfg(feature = "tui")]
use apiman_tui as _;

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1).collect();
    ExitCode::from(app::run(arguments))
}
