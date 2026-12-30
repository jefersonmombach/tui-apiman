# Contract: `apiman-core` Public API

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

This contract gives the function signatures that other crates use. Field details are in the data model.

## Protocol traits

```rust
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait ProtocolExecutor: Send + Sync {
    fn kind(&self) -> ProtocolKind;

    fn execute<'a>(
        &'a self,
        request: &'a RequestModel,
        context: &'a ExecutionContext,
    ) -> BoxFuture<'a, Result<ResponseModel, CoreError>>;
}

pub struct ExecutionContext {
    pub ram_limit: u64,
    pub temp_dir: Option<PathBuf>,
    pub collection_root: Option<PathBuf>,
}

pub trait ProtocolUiDescriptor: Send + Sync {
    fn kind(&self) -> ProtocolKind;
    fn label_key(&self) -> &'static str;
    fn tabs(&self) -> &[TabDescriptor];
}
```

Rules for an executor:

- The request contains no variable tokens that the resolver can replace.
- The executor MUST create the body with `ResponseBodyWriter` and `context.ram_limit`.
- The executor MUST stop all work when the caller drops the future.
- The executor MUST obey `request.options`. The engine always sets `timeout` before the call and also enforces
  it.
- The executor MUST return `CoreError::Protocol` with its own i18n key for a protocol failure.
- The executor MUST return an error for an unsupported authentication type. It MUST NOT send the request.

`TabDescriptor` contains an identifier, a label key, and a list of `FieldDescriptor`. `FieldDescriptor`
contains a payload path, a label key, a field kind, and an `EditorHint`. The field kinds are text, choice,
toggle, key-value list, and multiline text. An `EditorHint` gives the content type, for example `json`.

## Constructors and helpers

```rust
impl ProtocolKind {
    pub fn new(kind: &str) -> Result<Self, CoreError>; // Custom identifiers
    pub fn as_str(&self) -> &str;
}

impl RequestModel {
    pub fn new(name: impl Into<String>, protocol: ProtocolKind) -> Self;
}

impl ResponseModel {
    pub fn new(status: u32, headers: Vec<(String, String)>, elapsed: Duration, body: ResponseBody) -> Self;
}

impl PathAccess {
    pub fn permit(&mut self, path: impl Into<PathBuf>);
    pub fn check(&self, root: &Path, path: &Path) -> Result<PathBuf, CoreError>;
}

pub const DEFAULT_RAM_LIMIT: u64; // 10 MiB

pub fn yaml::parse::parse(text: &str, path: &Path) -> Result<Parsed, CoreError>;
pub fn yaml::emit::emit(root: &Node, kind: FileKind) -> String;
pub fn yaml::schema::unknown_fields(root: &Node, kind: FileKind, path: &Path) -> Vec<FileWarning>;
pub fn yaml::schema::request_definition(protocol: &str) -> &'static Def;

impl Environment {
    pub fn from_node(node: &Node, path: &Path) -> Result<(Self, Vec<FileWarning>), CoreError>;
}
```

## Response storage

```rust
impl ResponseBodyWriter {
    pub fn new(ram_limit: u64, temp_dir: Option<&Path>) -> Self;
    pub fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), CoreError>;
    pub fn finish(self) -> Result<ResponseBody, CoreError>;
}

impl ResponseBody {
    pub fn len(&self) -> u64;
    pub fn is_on_disk(&self) -> bool;
    pub fn is_empty(&self) -> bool;
    pub fn bytes(&self) -> Option<&[u8]>;
    pub fn reader(&self) -> Result<Box<dyn Read + Send + '_>, CoreError>;
}
```

## Collections

```rust
impl Collection {
    pub fn scan(root: &Path, access: &PathAccess) -> Result<Self, CoreError>;
    pub fn root(&self) -> &Path;
    pub fn access(&self) -> &PathAccess;
    pub fn name(&self) -> &str;
    pub fn items(&self) -> &[IndexItem];
    pub fn open(&self, id: ItemId) -> Result<Arc<RequestDocument>, CoreError>;
    pub fn is_loaded(&self, id: ItemId) -> bool;
    pub fn unload(&self, id: ItemId);
    pub fn defaults(&self) -> Result<Arc<Defaults>, CoreError>;
    pub fn folder_defaults(&self, id: ItemId) -> Result<Vec<Arc<Defaults>>, CoreError>; // Nearest folder first
    pub fn warnings(&self) -> Vec<FileWarning>; // Collection, folder, and environment files
    pub fn environment(&self, name: &str) -> Result<Environment, CoreError>;
    pub fn environment_with_warnings(&self, name: &str)
        -> Result<(Environment, Vec<FileWarning>), CoreError>;
}

impl RequestDocument {
    pub fn new(path: PathBuf, model: RequestModel) -> Self;
    pub fn path(&self) -> &Path;
    pub fn model(&self) -> &RequestModel;
    pub fn tree(&self) -> &Node;
    pub fn warnings(&self) -> &[FileWarning];
    pub fn set_model(&mut self, model: RequestModel);
    pub fn save(&mut self, options: WriteOptions) -> Result<WriteOutcome, CoreError>;
}

pub struct WriteOptions {
    pub allow_comment_loss: bool, // Default: false
    pub allow_overwrite: bool,    // Default: false
}

pub enum WriteOutcome { Unchanged, Written }

// The two steps of an atomic write. `RequestDocument::save` uses them.
pub fn collection::write::prepare(target: &Path, bytes: &[u8]) -> Result<PreparedWrite, CoreError>;

impl PreparedWrite {
    pub fn commit(self, expected: Fingerprint, options: WriteOptions) -> Result<Fingerprint, CoreError>;
}

impl Fingerprint {
    pub fn of(bytes: &[u8]) -> Self;
}
```

- `FileWarning` supplies `key()` and `args()`. The key for an unknown field is `warning.unknown_field`. The
  arguments are `path` and `field`, without the field value.
- `PathAccess` contains the paths outside the collection that the caller permits. It is empty by default.
- `save` returns `CoreError::UnsupportedProtocol` for a custom `ProtocolKind`. The official schema has no
  section for it.
- To edit a cached document, the caller clones it, saves the clone, and then calls `unload`. The next `open`
  reads the new file.
- `scan` returns an error only when it cannot read the root directory.
- `scan` reads only the `info` section of `opencollection.yml` and `folder.yml`. The first call of `defaults` or
  `folder_defaults` parses the full file and keeps the result. A damaged file gives an error from that call. An `info` section that the scan
  rejected also gives that error.
- `IndexItem.path` is relative to the collection root. `RequestDocument::path` is the full path.
- `Defaults` contains the headers, gRPC metadata, authentication, variables, settings, proxy toggle, and client certificates of
  one file. It also contains the warnings of that file. An incorrect type in the `http` or `graphql` settings is an
  error of that file. A missing `opencollection.yml` or `folder.yml` gives empty defaults.
- `warnings` returns the warnings of the files that the loader parsed before the call. A script in a collection
  file or a folder file gives `warning.script_not_run`.
- `environment` finds the file `environments/<name>.yml`. It does not compare the `name` field. A name with a path
  separator returns `CoreError::UnknownEnvironment`.

## Variables, redaction, and sanitization

```rust
pub fn load_dotenv(
    root: &Path,
    access: &PathAccess,
    environment: Option<&Environment>,
) -> Result<DotenvValues, CoreError>;

pub enum ResolveMode { Strict, KeepUndefined }

impl DotenvValues {
    pub fn parse(text: &str, path: &Path) -> Result<Self, CoreError>;
    pub fn get(&self, name: &str) -> Option<&str>;
    pub fn values(&self) -> impl Iterator<Item = &str>;
}

// The scopes `overrides`, `request`, `folders`, `environment`, `dotenv`, and `collection` are public fields.
impl VariableScopes {
    pub fn new(permitted: Vec<String>, lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self;
    pub fn capture(&mut self, name: impl Into<String>, value: impl Into<String>);
    pub fn redaction_values(&self) -> RedactionValues; // Fields: `secrets` and `limited`
    pub fn resolve(&self, text: &str, mode: ResolveMode) -> Result<String, CoreError>;
    pub fn resolve_request(&self, request: &RequestModel, mode: ResolveMode)
        -> Result<RequestModel, CoreError>;
}

impl Redactor {
    pub fn new(custom_headers, secrets, limited) -> Self; // Each argument is an iterator of text
    pub fn add_captured(&mut self, value: &str); // Masks a value of 6 or more characters
    pub fn add_secret(&mut self, value: &str);   // Masks each non-empty value
    pub fn text<'a>(&self, text: &'a str) -> Cow<'a, str>;
    pub fn header<'a>(&self, name: &str, value: &'a str) -> Cow<'a, str>;
    pub fn is_sensitive_header(&self, name: &str) -> bool;
}

pub fn sanitize(text: &str) -> Cow<'_, str>;           // Escapes all control characters
pub fn sanitize_multiline(text: &str) -> Cow<'_, str>; // Keeps newline and tab
```

`load_dotenv` selects and reads the `.env` file with the rules in FR-117 and FR-118. The engine and the future TUI
use this function, so the rules exist in one place.

`resolve_request` replaces tokens in header names, header values, payload text, and assertion values. It also
replaces tokens in the passphrase and the file paths of each client certificate. It does not change mapping keys
or expressions.

## i18n

```rust
impl I18nCatalog {
    pub fn english() -> Self;
    pub fn with_locale(locale: &str, source: &dyn LocaleSource) -> Result<Self, CoreError>;
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str;
    pub fn format(&self, key: &str, args: &[(&str, &str)]) -> String;
}
```

- `LocaleSource` has one method, `fn load(&self, locale: &str) -> Option<String>`. It returns the catalog text
  for a locale, or `None` for an unknown locale.
- `with_locale` returns an error for a catalog that is not a flat map of texts.
- `with_locale` calls the source only for a locale that is not `en`.

## CoreError

Each variant supplies `key() -> &'static str` and `args()`. The `Display` output is the key.

| Variant | Key | Arguments |
|---------|-----|-----------|
| `Io` | `error.io` | `path`, `detail` |
| `NotFound` | `error.file.not_found` | `path` |
| `OutsideCollection` | `error.file.outside_collection` | `path` |
| `YamlSyntax` | `error.yaml.syntax` | `path`, `line`, `column` |
| `InvalidField` | `error.yaml.invalid_field` | `path`, `field` |
| `LimitExceeded` | `error.limit.<limit>` | `path` |
| `CommentLoss` | `error.write.comment_loss` | `path`, `count` |
| `WriteConflict` | `error.write.conflict` | `path` |
| `SecretValue` | `error.write.secret_value` | `path`, `name` |
| `UnsupportedProtocol` | `error.write.unsupported_protocol` | `protocol` |
| `DotenvSyntax` | `error.dotenv.syntax` | `path`, `line` |
| `UnknownEnvironment` | `error.environment.unknown` | `name` |
| `UndefinedVariable` | `error.variable.undefined` | `name` |
| `ProcessVariableNotPermitted` | `error.variable.process_not_permitted` | `name` |
| `VariableLoop` | `error.variable.loop` | `names` |
| `ExpansionLimit` | `error.variable.limit.<kind>` | `name` |
| `InvalidProtocolKind` | `error.protocol.invalid_kind` | `kind` |
| `Protocol` | The executor supplies the key. | The executor supplies the arguments. |

`Limit` selects the key of `LimitExceeded`: `file_size`, `nodes`, `text_bytes`, `anchors`, `nesting_depth`, or
`directory_depth`. `ExpansionKind` selects the key of `ExpansionLimit`: `text_bytes`, `expansions`, or `depth`.

The `DotenvSyntax` error MUST NOT contain the text of the line. The line can contain a secret.
