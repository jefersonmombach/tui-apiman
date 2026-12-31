# Contract: Changes to the Existing Crates

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

These additions extend the [core API](../../001-core-engine-foundation/contracts/core-api.md), the
[engine API](../../001-core-engine-foundation/contracts/engine-api.md), the
[HTTP API](../../002-proto-http/contracts/http-api.md), and the
[Git API](../../003-git-cli-runner/contracts/git-api.md). The results of the headless run command do not change.

## `apiman-core`

### Protocol metadata

```rust
pub struct FieldDescriptor {
    /* existing fields */
    pub secret: bool,
    pub visible_when: Option<FieldCondition>,
    pub clear_path: Option<&'static str>,
    pub entry_choice: Option<EntryChoice>,
}
pub struct FieldCondition { pub payload_path: &'static str, pub values: &'static [&'static str] }
pub struct EntryChoice { pub key: &'static str, pub options: &'static [&'static str] }

pub trait ProtocolExecutor: Send + Sync {
    /* existing functions */
    /// Deletes the state that the executor keeps between requests, for example cookies.
    fn clear_session(&self) {}
}
```

### Documents and collections

```rust
impl RequestDocument {
    /// The node at a descriptor path. A `settings.` path starts at the file root.
    pub fn field(&self, path: &str) -> Option<&Node>;
    /// The node at the same path in the saved file. A new document has none.
    pub fn saved_field(&self, path: &str) -> Option<&Node>;
    /// Changes or removes a node, and reads the model again. An error changes nothing.
    pub fn set_field(&mut self, path: &str, value: Option<Node>) -> Result<(), CoreError>;
    pub fn is_modified(&self) -> bool;
}

impl Collection {
    /// The nearest directory with an `opencollection.yml` file, or `start`. `start` must be a directory.
    pub fn find_root(start: &Path) -> PathBuf;
    /// Writes `opencollection.yml` in a directory. It creates the directory, but not its parents.
    pub fn create(directory: &Path) -> Result<(), CoreError>;
    /// True when the root has an `opencollection.yml` file.
    pub fn has_file(&self) -> bool;
    /// The environment names, sorted. It reads only the directory.
    pub fn environments(&self) -> Result<Vec<String>, CoreError>;

    // The result is the new path, relative to the root. `None` selects the root folder.
    pub fn create_request(&self, parent: Option<ItemId>, name: &str, protocol: &ProtocolKind)
        -> Result<PathBuf, CoreError>;
    pub fn create_folder(&self, parent: Option<ItemId>, name: &str) -> Result<PathBuf, CoreError>;
    pub fn rename(&self, id: ItemId, name: &str, options: WriteOptions) -> Result<PathBuf, CoreError>;
    pub fn delete_preview(&self, id: ItemId) -> Result<DeletePreview, CoreError>;
    pub fn delete(&self, id: ItemId) -> Result<(), CoreError>;
}
```

- After a successful create, rename, or delete, the caller must scan the collection again.
- `allow_overwrite` has no effect on the name check of `rename`. An existing name always gives `NameInUse`.
- The CLI uses `find_root` in place of its own search. The result is the same. For a path to a file, the CLI supplies
  the parent directory of the file.
- `RequestDocument` gets one more function, `rebase`. After a rename, it gives the open document the new path, name, and
  fingerprint. It keeps the unsaved edits (FR-097).

New variants of `CoreError`:

| Variant | Key | Arguments |
|---------|-----|-----------|
| `NameInUse` | `error.file.name_in_use` | `name` |
| `InvalidName` | `error.file.invalid_name` | none |

An empty name, or a name that contains only spaces, gives `InvalidName`.

### Response, redaction, and translation

```rust
impl ResponseBody {
    /// Reads bytes from an offset. The result 0 means the end of the body.
    pub fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, CoreError>;
}

impl Redactor {
    /// The positions of all secrets, sorted and without overlap. It reuses `spans`.
    pub fn spans(&self, bytes: &[u8], spans: &mut Vec<Range<usize>>);
    /// The length of the longest pattern in bytes.
    pub fn longest_pattern(&self) -> usize;
}

/// The catalogs in the program: `en`, `pt-BR`, and `es`.
pub struct EmbeddedCatalogs;
impl LocaleSource for EmbeddedCatalogs { /* ... */ }
impl EmbeddedCatalogs {
    pub const LOCALES: &'static [&'static str];
    /// The name of a locale in its own language.
    pub fn name(locale: &str) -> Option<&'static str>;
}

pub trait ProtocolExecutor {
    /// Secret texts that the executor derives from a request, for example encoded credentials.
    /// The default is an empty list.
    fn derived_secrets(&self, request: &RequestModel) -> Vec<String>;
}
```

`text` uses `spans`, so both functions always find the same secrets. If the matcher cannot be built, `spans` returns one
range for all bytes.

### Git

```rust
/// All copies share one state.
#[derive(Clone, Debug, Default)]
pub struct GitCancel(/* private */);
impl GitCancel { pub fn cancel(&self); pub fn is_cancelled(&self) -> bool; }

impl GitClient {
    pub fn with_cancel(self, cancel: GitCancel) -> Self;
    /// Removes the paths from the index. The working files stay the same.
    pub fn unstage(&self, paths: &[PathBuf]) -> Result<(), CoreError>;
    /// The content of an untracked file as added text.
    pub fn diff_untracked(&self, path: &Path) -> Result<String, CoreError>;
}
```

- `unstage` adds the old path of a staged rename itself. An empty list does nothing.
- `unstage` returns `GitError::Conflict` when the list contains a file with a conflict. It then changes nothing.
- A cancelled operation returns the new variant `GitError::Cancelled` with the key `error.git.cancelled` and the
  argument `command`.
- A cancel after the end of the process has no effect.

## `apiman-engine`

Before each send, the runner adds these values to the secrets of the session (FR-118):

- The resolved value of each field that the protocol descriptor marks with `secret`
- Each text of `ProtocolExecutor::derived_secrets`

```rust
// session
#[derive(Default)]
pub struct RunSession { /* private */ }
impl RunSession { pub fn clear(&mut self); }

/// Receives the responses of a run. The functions run on the engine task and must not block.
pub trait StepObserver: Send {
    /// The RAM limit of the next response body.
    fn ram_limit(&mut self) -> u64;
    /// The response is not redacted. The redactor knows all secrets of the session.
    fn finished(&mut self, index: usize, status: StepStatus, response: Option<ResponseModel>,
        redactor: &Redactor);
}

// runner
pub struct SessionRun<'a> {
    pub collection: &'a Collection,
    pub target: RunTarget,
    /// The open document. It is valid only for `RunTarget::Request`.
    pub draft: Option<&'a RequestDocument>,
    pub options: &'a RunOptions,
    pub control: &'a RunControl,
}

impl CollectionRunner {
    pub async fn run_in_session(&self, run: SessionRun<'_>, session: &mut RunSession,
        observer: &mut dyn StepObserver) -> Result<RunReport, EngineError>;
    /// Knows the secrets of the session, the environment, the `.env` files, and one request.
    pub fn redactor(&self, collection: &Collection, document: Option<(ItemId, &RequestDocument)>,
        options: &RunOptions, session: &RunSession) -> Result<Redactor, EngineError>;
}

// registry
impl ExecutorRegistry {
    /// The protocols with a descriptor, sorted by identifier.
    pub fn descriptors(&self) -> Vec<&Arc<dyn ProtocolUiDescriptor>>;
    /// Calls `clear_session` of each executor.
    pub fn clear_sessions(&self);
}
```

- A draft with a different target gives the new error `EngineError::InvalidDraft` with the key
  `error.engine.invalid_draft`.
- The value of `ram_limit()` replaces `RunOptions::ram_limit` for the step.
- The engine calls `finished` for each step that started. It calls it before the `StepFinished` event.
- `run` uses an empty session and an observer that returns `RunOptions::ram_limit`. The JSON schema does not change.

## `apiman-proto-http`

`clear_session` deletes the cookies and the idle connections. The descriptor supplies these new values:

| Field | New values |
|-------|------------|
| `params` | `entry_choice`: `type` with `query`, `path` |
| `body_type` | `clear_path`: `body` |
| `body_json`, `body_xml` | Visible for the `body.type` values `json` and `xml` |
| `body_text` | Visible for `text` and `sparql` |
| `body_form` | Visible for `form-urlencoded` |
| `body_multipart` | Visible for `multipart-form`. `entry_choice`: `type` with `text`, `file` |
| `auth_type` | `clear_path`: `auth` |
| `auth_username` | Visible for the `auth.type` value `basic` |
| `auth_password` | Visible for `basic`. Secret. |
| `auth_token` | Visible for `bearer`. Secret. |
| `auth_key`, `auth_placement` | Visible for `apikey` |
| `auth_value` | Visible for `apikey`. Secret. |

The labels, the kinds, and the order of the fields do not change.
