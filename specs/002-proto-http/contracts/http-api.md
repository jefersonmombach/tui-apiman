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

| Tab | Label key | Fields and payload paths | Kind | Editor |
|-----|-----------|--------------------------|------|--------|
| `request` | `ui.http.tab.request` | `method` | Choice of the seven standard methods | `text` |
| | | `url` | Text | `text` |
| `params` | `ui.http.tab.params` | `params` | Key-value list | `text` |
| `headers` | `ui.http.tab.headers` | `headers` | Key-value list | `text` |
| `body` | `ui.http.tab.body` | `body.type` | Choice of the body types | `text` |
| | | `body.data` for JSON | Multiline text | `json` |
| | | `body.data` for XML | Multiline text | `xml` |
| | | `body.data` for plain text | Multiline text | `text` |
| `auth` | `ui.http.tab.auth` | `auth.type` | Choice of the three types | `text` |
| `options` | `ui.http.tab.options` | `settings.timeout`, `settings.maxRedirects` | Text | `text` |
| | | `settings.followRedirects` | Toggle | `text` |

- Each field has the label key `ui.http.field.<name>`.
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
