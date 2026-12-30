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
#[cfg(feature = "tui")]
mod workspace;

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1).collect();
    ExitCode::from(app::run(arguments))
}
