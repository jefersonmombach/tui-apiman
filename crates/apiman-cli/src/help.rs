//! Help text. The flag table supplies every flag line.

use apiman_core::i18n::I18nCatalog;

use crate::args::{FLAGS, FlagSpec, Scope};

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

/// The main help. An interactive build describes the workspace and the flags that it accepts
/// without a command. A headless build shows the notice that it has no terminal interface.
pub fn main_help(catalog: &I18nCatalog) -> String {
    let interactive = cfg!(feature = "tui");
    let mut text = format!("{}\n\n", catalog.get("cli.help.main_usage"));
    if !interactive {
        text.push_str(&format!("{}\n\n", catalog.get("cli.help.notice")));
    }
    text.push_str(&format!("{}\n", catalog.get("cli.help.commands_title")));
    if interactive {
        text.push_str(&format!("  {}\n", catalog.get("cli.help.workspace_line")));
    }
    text.push_str(&format!("  {}\n\n", catalog.get("cli.help.run_line")));
    text.push_str(&format!("{}\n", catalog.get("cli.help.options_title")));
    text.push_str(&lines(
        FLAGS.iter().filter(|flag| {
            flag.scope == Scope::Everywhere || (interactive && flag.scope != Scope::Run)
        }),
        catalog,
    ));
    text
}

/// The help of the run command.
pub fn run_help(catalog: &I18nCatalog) -> String {
    format!(
        "{}\n\n  {}\n\n{}\n{}",
        catalog.get("cli.help.run_usage"),
        catalog.get("cli.help.target"),
        catalog.get("cli.help.options_title"),
        lines(
            FLAGS
                .iter()
                .filter(|flag| matches!(flag.scope, Scope::Run | Scope::RunAndWorkspace)),
            catalog
        ),
    )
}
