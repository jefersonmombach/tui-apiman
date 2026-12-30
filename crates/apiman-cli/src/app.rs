//! Runs one command and returns its exit code.

use std::ffi::OsString;

use apiman_core::i18n::I18nCatalog;

use crate::args::{self, Command, HelpTopic, UsageError};
use crate::console::{self, Colors};
use crate::help;
use crate::locale::{self, NoCatalogs};
use crate::run::{self, Output};

const OK: u8 = 0;
const FAILED: u8 = 1;
const USAGE: u8 = 2;

/// Runs the command with the arguments that follow the program name.
pub fn run(arguments: Vec<OsString>) -> u8 {
    let environment = std::env::var_os("APIMAN_LOCALE").and_then(|value| value.into_string().ok());
    let flag = args::find_locale(&arguments);
    let selection = locale::select(flag.as_deref(), environment.as_deref(), &NoCatalogs);
    let catalog = selection.catalog;
    let no_color_flag = arguments.iter().any(|argument| argument == "--no-color");
    let colors = console::detect(no_color_flag);
    let parsed = match args::parse(arguments) {
        Ok(parsed) => parsed,
        Err(error) => {
            // The warning about the locale comes before the usage error.
            warn_locale(&catalog, selection.unknown.as_deref(), false, colors);
            return usage(&catalog, &error, colors);
        }
    };
    warn_locale(&catalog, selection.unknown.as_deref(), parsed.quiet, colors);
    let output = Output {
        colors,
        quiet: parsed.quiet,
    };
    let result = match parsed.command {
        Command::Help(HelpTopic::Main) => console::stdout(&help::main_help(&catalog)),
        Command::Help(HelpTopic::Run) => console::stdout(&help::run_help(&catalog)),
        Command::Version => console::stdout(&format!(
            "{}\n",
            catalog.format("cli.version", &[("version", env!("CARGO_PKG_VERSION"))])
        )),
        Command::Run(run) => return run::run(&run, &catalog, &output),
    };
    match result {
        Ok(()) => OK,
        Err(_) => FAILED,
    }
}

fn warn_locale(catalog: &I18nCatalog, unknown: Option<&str>, quiet: bool, colors: Colors) {
    if let Some(locale) = unknown.filter(|_| !quiet) {
        let message = catalog.format("cli.warning.unknown_locale", &[("locale", locale)]);
        let _ = console::warning_line(catalog, &message, colors.stderr);
    }
}

fn usage(catalog: &I18nCatalog, error: &UsageError, colors: Colors) -> u8 {
    let args: Vec<(&str, &str)> = error
        .args
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let message = catalog.format(error.key, &args);
    let _ = console::error_line(catalog, &message, colors.stderr);
    let _ = console::stderr_line(catalog.get("cli.usage.hint"));
    USAGE
}
