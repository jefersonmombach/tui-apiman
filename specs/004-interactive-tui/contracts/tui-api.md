# Contract: `apiman-tui` API

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

`apiman-cli` is the only user of this interface. The file `workspace.rs` creates the values and calls `run`.

```rust
/// The directories of the constitution. A field is `None` when no directory is known.
pub struct UserDirs {
    pub config: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub logs: Option<PathBuf>,
}
impl UserDirs { pub fn detect() -> Self; }

impl Preferences {
    /// Never fails. A damaged file gives default values and warnings.
    pub fn load(dirs: &UserDirs) -> (Self, Vec<Message>);
}

pub struct Launch {
    pub registry: Arc<ExecutorRegistry>,
    pub catalog: I18nCatalog,
    /// The result of the first scan. An error appears in the workspace.
    pub collection: Result<Collection, CoreError>,
    /// The path that the user selected, for messages.
    pub collection_path: PathBuf,
    pub git: GitClient,
    /// The start flags. The workspace changes only the environment, the RAM limit, and `temp_dir`.
    pub options: RunOptions,
    pub preferences: Preferences,
    pub dirs: UserDirs,
    /// False for `--no-color`, `NO_COLOR`, or `TERM=dumb`.
    pub allow_color: bool,
    /// Warnings about the locale and the preferences.
    pub warnings: Vec<Message>,
}

/// Opens the workspace and blocks until the exit.
pub fn run(launch: Launch) -> Result<(), TuiError>;

pub enum TuiError {
    /// Stdin or stdout is not a terminal. The terminal did not change.
    NotATerminal,
    Terminal { detail: String },
    /// The panic hook already wrote the message.
    Panicked,
    /// A signal closed the workspace.
    Signal,
}
```

## Rules for `apiman-cli`

- The CLI loads the preferences first. It then selects the locale and creates the catalog.
- If the flags contain `--max-ram-bytes`, this value has priority over the preference (FR-055).
- The CLI does not start its own signal thread for the workspace.
- `TuiError` has `key()` and `args()`. The CLI writes the translated text to stderr, except for `Panicked` and
  `Signal`.

## Rules for `run`

- It checks both streams before it changes the terminal.
- It registers the panic hook before raw mode. At the return, it sets the original hook again.
- At each return, the terminal is in its normal state, and no temporary file is left.
- For a different collection, it creates a new `GitClient` with the new root.
- It starts no network access before a Send, a run, a push, or a pull (FR-093).

## Boundaries

- `apiman-tui` depends on no `apiman-proto-*` crate, also not for tests.
- A source test rejects the names of protocols and of HTTP payload fields in `crates/apiman-tui/src`.
- The modules are declared in `lib.rs` as `#[doc(hidden)] pub mod`, because the integration tests call `update()` and
  `render()`.
