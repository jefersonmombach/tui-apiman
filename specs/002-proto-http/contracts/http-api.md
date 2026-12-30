# Contract: `apiman-proto-http` Public API

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Executor

```rust
pub struct HttpExecutor { /* private */ }

impl HttpExecutor {
    /// Permits no path outside the collection.
    pub fn new() -> Self;

    /// Also permits the given files and directories.
    pub fn with_permitted_paths(paths: impl IntoIterator<Item = PathBuf>) -> Self;
}

impl Default for HttpExecutor { /* same as new() */ }
impl ProtocolExecutor for HttpExecutor { /* kind() is ProtocolKind::HTTP */ }
```

Rules for the caller:

- Call `execute` inside a Tokio runtime with the I/O driver and the time driver.
- Create one executor for each run that needs its own cookies.
- Create the executor after the proxy variables have their final values.
- Drop the future to cancel the request.

Rules for the executor:

- The constructors do not fail. An invalid proxy variable gives an error at the first request that uses the proxy
  settings.
- The executor does not change `request` or `context`.
- A 4xx or 5xx status gives `Ok`.
- The executor accepts parallel calls. Each call uses its own connection.

## Response

| Field of `ResponseModel` | Value |
|--------------------------|-------|
| `status` | The status code of the last response |
| `headers` | Lowercase names. Each repeated value has its own entry, in the received order. |
| `elapsed` | The time from the start of the first connect phase to the last body byte |
| `byte_size` | The number of received body bytes, before decompression |
| `body` | The received bytes without changes |

## UI descriptor

```rust
#[derive(Default)]
pub struct HttpUiDescriptor { /* private */ }

impl HttpUiDescriptor {
    pub fn new() -> Self;
}

impl ProtocolUiDescriptor for HttpUiDescriptor { /* kind() is ProtocolKind::HTTP */ }
```

`label_key()` returns `ui.http.label`. The tabs have this order:

| Tab | Tab label key |
|-----|---------------|
| `request` | `ui.http.tab.request` |
| `params` | `ui.http.tab.params` |
| `headers` | `ui.http.tab.headers` |
| `body` | `ui.http.tab.body` |
| `auth` | `ui.http.tab.auth` |
| `options` | `ui.http.tab.options` |

The fields have this order. Each field label key is `ui.http.field.` and the name in the table:

| Tab | Payload path | Name | Kind | Editor |
|-----|--------------|------|------|--------|
| `request` | `method` | `method` | Choice of the seven standard methods | `text` |
| `request` | `url` | `url` | Text | `text` |
| `params` | `params` | `params` | Key-value list | `text` |
| `headers` | `headers` | `headers` | Key-value list | `text` |
| `body` | `body.type` | `body_type` | Choice of the body types | `text` |
| `body` | `body.data` | `body_json` | Multiline text | `json` |
| `body` | `body.data` | `body_xml` | Multiline text | `xml` |
| `body` | `body.data` | `body_text` | Multiline text | `text` |
| `body` | `body.data` | `body_form` | Key-value list | `text` |
| `body` | `body.data` | `body_multipart` | Key-value list | `text` |
| `auth` | `auth.type` | `auth_type` | Choice of the three types | `text` |
| `auth` | `auth.username` | `auth_username` | Text | `text` |
| `auth` | `auth.password` | `auth_password` | Text | `text` |
| `auth` | `auth.token` | `auth_token` | Text | `text` |
| `auth` | `auth.key` | `auth_key` | Text | `text` |
| `auth` | `auth.value` | `auth_value` | Text | `text` |
| `auth` | `auth.placement` | `auth_placement` | Choice of `header` and `query` | `text` |
| `options` | `settings.timeout` | `timeout` | Text | `text` |
| `options` | `settings.maxRedirects` | `max_redirects` | Text | `text` |
| `options` | `settings.followRedirects` | `follow_redirects` | Toggle | `text` |

- The `sparql` body type uses the `body_text` field.
- `FieldKind` of `apiman-core` has no kind for a file list. The descriptor thus has no field for the `file` body type.
- For the same reason, `body_multipart` describes only the name and the value of each part.
- The TUI feature can add a new field kind. Until then, users edit these values in the request file.
- `headers` is the field of `RequestModel`. The `settings` paths start at the root of the request file.
- The descriptor does not contain the TLS options. No collection file can contain them.

## Key lists

```rust
/// Every key that the executor can return in `CoreError::Protocol`.
pub const HTTP_ERROR_KEYS: &[&str];
/// Every key that the descriptor uses.
pub const HTTP_UI_KEYS: &[&str];
```

A test proves that the English catalog contains each key (FR-060).

## Registration

```rust
let mut registry = ExecutorRegistry::new();
registry.register_with_descriptor(
    Arc::new(HttpExecutor::new()),
    Arc::new(HttpUiDescriptor::new()),
)?;
```
