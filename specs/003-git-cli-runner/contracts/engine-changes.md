# Contract: Changes to the Existing Crates

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

These changes extend the [engine API](../../001-core-engine-foundation/contracts/engine-api.md) and the
[HTTP API](../../002-proto-http/contracts/http-api.md). Each default keeps the current behavior. The signatures of
`ProtocolExecutor` and `ProtocolUiDescriptor` do not change (FR-068).

## `apiman-core`

```rust
// request
pub struct CallerCertificate { pub certificate: PathBuf, pub private_key: PathBuf }
pub struct RequestOptions { /* existing fields */ pub caller_certificate: Option<CallerCertificate> }

// collection
impl Collection {
    /// Reads an environment file that the caller selects. It can be outside the collection.
    pub fn environment_from_file(&self, path: &Path)
        -> Result<(Environment, Vec<FileWarning>), CoreError>;
}

// collection::write
/// Replaces a file atomically. It does not check the old content.
pub fn replace(target: &Path, bytes: &[u8]) -> Result<(), CoreError>;

// variables::dotenv
/// Reads a `.env` file that the caller selects.
pub fn load_dotenv_file(path: &Path) -> Result<DotenvValues, CoreError>;
impl DotenvValues {
    /// The values of `other` replace equal names.
    pub fn merge(&mut self, other: DotenvValues);
}
```

- The size limits and the regular-file check of the existing functions also apply to the new functions.
- `environment_from_file` gives no permission to `PathAccess`. The paths inside the file start at the collection root
  and obey the collection rules.
- `replace` keeps the permissions of an existing file. After a failure, the old file is unchanged.

## `apiman-engine`

```rust
pub struct TlsOptions { /* existing fields */ pub client_certificate: Option<CallerCertificate> }

pub struct RunOptions {
    /* existing fields */
    pub environment_file: Option<PathBuf>,
    pub dotenv_file: Option<PathBuf>,
    pub max_redirects: Option<u32>,
    pub use_system_proxy: bool,
}

impl Message {
    /// The translated and sanitized text.
    pub fn translate(&self, catalog: &I18nCatalog) -> String;
}
```

| Option | Effect |
|--------|--------|
| `environment_file` | It replaces `environment`. An invalid file prevents the start of the run. |
| `dotenv_file` | It loads after the other `.env` file. An invalid file prevents the start of the run. |
| `max_redirects` | The lower of this value and the file value applies. Without a file value, this value applies. |
| `use_system_proxy` | The value `false` turns off the proxy. The value `true` keeps the collection setting. |
| `tls.client_certificate` | It becomes `caller_certificate`. The other client certificates do not apply. |
| `skip_all_headers` | It also masks the expected value and the actual value of header assertions. |

`followRedirects: false` sets the limit 0, so the lower-value rule keeps it. In `run_request`, the model always contains
a redirect limit. The lower of the two values applies there.

The JSON report keeps its schema and `schema_version` 1.

## `apiman-proto-http`

- When `caller_certificate` is set, the executor uses it for each HTTPS step, also after a redirect.
- The executor reads these two files directly. The collection path rule does not apply to them.
- This rule does not permit an upload of the same files.
- The error keys for an invalid certificate and for an encrypted key do not change.
