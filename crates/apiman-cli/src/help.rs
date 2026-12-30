//! Help text. The flag table supplies every flag line.

use apiman_core::i18n::I18nCatalog;

use crate::args::{FLAGS, FlagSpec};

/// The label of a flag, with its value name.
fn label(flag: &FlagSpec, catalog: &I18nCatalog) -> String {
    let mut text = match flag.short {
        Some(short) => format!("-{short}, --{}", flag.long),
        None => format!("    --{}", flag.long),
    };
    if let Some(value) = flag.value {
        text.push_str(&format!(" <{}>", catalog.get(value)));
    }
    text
}

fn lines(flags: impl Iterator<Item = &'static FlagSpec>, catalog: &I18nCatalog) -> String {
    flags
        .map(|flag| {
            format!(
                "  {:<36} {}\n",
                label(flag, catalog),
                catalog.get(flag.help)
            )
        })
        .collect()
}

/// The main help: the commands and the flags that every command accepts.
pub fn main_help(catalog: &I18nCatalog) -> String {
    format!(
        "{}\n\n{}\n\n{}\n  {}\n\n{}\n{}",
        catalog.get("cli.help.main_usage"),
        catalog.get("cli.help.notice"),
        catalog.get("cli.help.commands_title"),
        catalog.get("cli.help.run_line"),
        catalog.get("cli.help.options_title"),
        lines(FLAGS.iter().filter(|flag| !flag.run_only), catalog),
    )
}

/// The help of the run command.
pub fn run_help(catalog: &I18nCatalog) -> String {
    format!(
        "{}\n\n  {}\n\n{}\n{}",
        catalog.get("cli.help.run_usage"),
        catalog.get("cli.help.target"),
        catalog.get("cli.help.options_title"),
        lines(FLAGS.iter().filter(|flag| flag.run_only), catalog),
    )
}
