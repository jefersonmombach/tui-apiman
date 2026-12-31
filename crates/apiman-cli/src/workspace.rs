//! The workspace command: opens the interactive workspace with the flags of the command line
//! (cli-changes.md, FR-001, FR-052, FR-053, FR-055, R16).

use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::error::CoreError;
use apiman_core::git::GitClient;
use apiman_core::i18n::EmbeddedCatalogs;
use apiman_engine::report::Message;
use apiman_tui::paths::UserDirs;
use apiman_tui::preferences::Preferences;
use apiman_tui::{Launch, TuiError};

use crate::args::WorkspaceCommand;
use crate::console::{self, Colors};
use crate::locale;
use crate::{protocols, run};

const OK: u8 = 0;
const FAILED: u8 = 1;

/// Opens the workspace and returns its exit code. `locale_flag` is the value of `--locale`.
pub fn run(command: &WorkspaceCommand, locale_flag: Option<&str>, colors: Colors) -> u8 {
    let dirs = UserDirs::detect();
    let (preferences, mut warnings) = Preferences::load(&dirs);
    // The order of FR-055: the flag, the environment, the preference, and English.
    let environment = std::env::var("APIMAN_LOCALE").ok();
    let flag = locale_flag
        .map(str::to_owned)
        .or(environment.filter(|value| !value.is_empty()));
    let selection = locale::select(
        flag.as_deref(),
        preferences.language.as_deref(),
        &EmbeddedCatalogs,
    );
    if let Some(unknown) = selection.unknown {
        warnings.push(Message::new(
            "cli.warning.unknown_locale",
            vec![("locale", unknown)],
        ));
    }
    let catalog = selection.catalog;

    // The file checks of the run come first. A failed check gives exit code 1.
    if let Err(message) = run::check_shared(&command.shared, &catalog) {
        let _ = console::error_line(&catalog, &message, colors.stderr);
        return FAILED;
    }

    let start = match &command.collection {
        Some(path) if path.is_file() => path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| parent.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from(".")),
        Some(path) => path.clone(),
        None => match std::env::current_dir() {
            Ok(directory) => directory,
            Err(error) => {
                let detail = error.to_string();
                let message = catalog.format("cli.error.runtime", &[("detail", &detail)]);
                let _ = console::error_line(&catalog, &message, colors.stderr);
                return FAILED;
            }
        },
    };
    let root = Collection::find_root(&start);
    let collection = Collection::scan(&root, &PathAccess::default());

    let mut options = run::shared_options(&command.shared);
    // A flag has priority over the preference (FR-055). Without a flag, the preference applies.
    options.ram_limit = command
        .shared
        .max_ram_bytes
        .unwrap_or(preferences.ram_limit);

    let launch = Launch {
        registry: Arc::new(protocols::registry()),
        catalog: catalog.clone(),
        collection: collection.map_err(|error: CoreError| error),
        collection_path: start,
        git: GitClient::new(root),
        options,
        preferences,
        dirs,
        allow_color: colors.stdout,
        warnings,
    };
    match apiman_tui::run(launch) {
        Ok(()) => OK,
        Err(TuiError::Panicked | TuiError::Signal) => FAILED,
        Err(error) => {
            let owned = error.args();
            let args: Vec<(&str, &str)> = owned
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            let message = catalog.format(error.key(), &args);
            let _ = console::error_line(&catalog, &message, colors.stderr);
            FAILED
        }
    }
}
