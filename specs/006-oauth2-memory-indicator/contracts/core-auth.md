# Contract: Additions to `apiman-core` and `apiman-proto-http`

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Module `auth`

```rust
impl AuthConfig {
    /// Reads an authentication section. `None` means that the section is absent.
    pub fn from_node(node: Option<&Node>) -> Result<Self, AuthError>;
}
impl OAuth2Config {
    pub fn from_node(node: &Node) -> Result<Self, AuthError>;
    /// The section with the key order of the schema. Default values are absent.
    pub fn to_node(&self) -> Node;
    /// Checks the rules of the data model. It makes no network call.
    pub fn validate(&self) -> Result<(), AuthError>;
    /// The name of the header with the token. `None` means a query parameter.
    pub fn token_header(&self) -> Option<&str>;
}
pub fn is_secret_parameter(name: &str) -> bool;

pub mod pkce {
    /// 32 random bytes as 43 URL-safe characters. It is also the source of state values.
    pub fn random_text() -> Result<String, AuthError>;
    pub fn challenge(method: PkceMethod, verifier: &str) -> String;
}

pub mod callback {
    pub const DEFAULT_CALLBACK: &str = "http://127.0.0.1:8765/callback";
    pub enum CallbackAddress { Local { hosts: Vec<IpAddr>, port: u16, path: String }, External }
    pub enum Incoming { Incomplete, Callback { query: String }, Unrelated }

    pub fn parse_address(text: &str) -> Result<CallbackAddress, AuthError>;
    /// Reads the first line of a request.
    pub fn read_request(bytes: &[u8], path: &str) -> Incoming;
    /// The full response for the browser. It escapes the text.
    pub fn page(status: PageStatus, title: &str, text: &str) -> Vec<u8>;
}

pub mod address {
    pub fn encode(text: &str) -> String;
    pub fn add_query(address: &str, pairs: &[(&str, &str)]) -> String;
    pub fn query_pairs(query: &str) -> Vec<(String, String)>;
    pub fn remove_query(address: &str, name: &str) -> String;
    /// The host of an address without encryption on a different computer (FR-023).
    pub fn insecure_host(address: &str) -> Option<&str>;
    /// The encoded name and password for the `Basic` scheme (RFC 6749, section 2.3.1).
    pub fn basic_credentials(username: &str, password: &str) -> String;
}
```

- `AuthError` is one enumeration for all keys in the group `error.oauth2.*`. `CoreError::Auth` contains it.
- The module opens no socket and writes no file.

## Collections and documents

```rust
pub const COLLECTION_FILE: &str = "opencollection.yml";
pub enum DefaultsOwner { Collection, Folder(ItemId) }

impl Collection {
    pub fn open_defaults(&self, owner: DefaultsOwner) -> Result<DefaultsDocument, CoreError>;
    /// The folders of an item, with the nearest folder first.
    pub fn folders(&self, id: ItemId) -> Result<Vec<&IndexItem>, CoreError>;
    /// `item` is the relative path of the item. An empty path is the collection.
    pub fn save_with_prefix(&self, item: &Path, document: &mut dyn PrefixDocument, options: WriteOptions,
        collection_options: WriteOptions) -> Result<WriteOutcome, CoreError>;
}
/// A document with a token prefix that is not saved yet. `RequestDocument` and `DefaultsDocument`
/// implement it. `None` means that the prefix of the collection file applies.
pub trait PrefixDocument {
    fn token_prefix(&self) -> Option<&str>;
    fn set_token_prefix(&mut self, prefix: Option<String>);
    /* private steps of a save */
}
/// The key of an item in the prefix map.
pub fn prefix_key(item: &Path) -> String;
impl DefaultsDocument {
    pub fn field(&self, path: &str) -> Option<&Node>;
    pub fn saved_field(&self, path: &str) -> Option<&Node>;
    pub fn set_field(&mut self, path: &str, value: Option<Node>) -> Result<(), CoreError>;
    pub fn is_modified(&self) -> bool;
    pub fn discard_edits(&mut self) -> Result<(), CoreError>;
    /// Puts the unsaved edits on newer content of the same file.
    pub fn rebase(&mut self, fresh: DefaultsDocument);
    pub fn save(&mut self, options: WriteOptions) -> Result<WriteOutcome, CoreError>;
}
pub struct Defaults {
    /* existing fields */
    /// The custom token prefixes. Only the collection file supplies them.
    pub token_prefixes: BTreeMap<String, String>,
}
```

- `VariableScopes::resolve_section` resolves the variables of one section with the scopes of an item.
- `Collection::save_with_prefix` saves a document and one prefix. It prepares both files before the first rename.
- `rename` and `delete` keep the prefix map correct. They write `opencollection.yml` only if the map has an entry for
  the item or for its content.
- The write of a prefix reads `opencollection.yml` immediately before the change, and it changes only the prefix map.
  The fingerprint of this read is the expected content. An old copy of the file thus never replaces newer content.
- `save_with_prefix`, `rename`, and `delete` get a separate `WriteOptions` for `opencollection.yml`. A permission for
  one file never applies to the other file. In these options, `allow_overwrite` has no effect.
- A save of the collection settings changes only one file. It uses the fingerprint and the options of the
  `DefaultsDocument`, also for the prefix.
- All checks of both files come before the first rename. `CommentLoss` and `WriteConflict` contain the path of the file,
  and the workspace shows this path in its dialog or its message.

## Protocol metadata

```rust
pub struct FieldDescriptor {
    /* existing fields */
    pub default: Option<DefaultValue>,
    /// Setting this field removes the value at this path.
    pub excludes: Option<&'static str>,
    /// An option that replaces a full section with one text, for example `inherit`.
    pub whole_value: Option<WholeValue>,
    pub store: FieldStore,
    /// False when a list entry cannot be disabled.
    pub entry_toggle: bool,
    /// True when the name of a list entry can make its value a secret.
    pub credential_names: bool,
}
pub enum DefaultValue {
    /// The editor shows it, and the file does not contain it.
    Shown(&'static str),
    /// The editor writes it when the field appears.
    Written(&'static str),
}
pub struct WholeValue { pub option: &'static str, pub path: &'static str }
pub enum FieldStore { Document, TokenPrefix }

pub struct TabDescriptor {
    /* existing fields */
    /// The tab also shows the source and the token of the authorization.
    pub authorization: bool,
}
pub trait ProtocolUiDescriptor: Send + Sync {
    /* existing functions */
    /// The tabs for the settings of a folder or a collection.
    fn defaults_tabs(&self) -> &[TabDescriptor] { &[] }
}
```

- `FieldDescriptor::new(path, label_key, kind, editor)` gives a field without the optional metadata.
- The editor shows a default only while the path in `excludes` has no value.
- If more than one protocol supplies the same tab identifier, the first protocol applies.

## Response limit

```rust
pub struct ExecutionContext {
    /* existing fields */
    /// The maximum size of a response body. `None` means no limit.
    pub body_limit: Option<u64>,
}
```

`CoreError::BodyTooLarge { limit }` has the key `error.response.too_large`. An executor MUST stop the transfer at the
limit.

## Redactor

```rust
impl Redactor {
    /// Adds a sensitive header name.
    pub fn add_header(&mut self, name: &str);
}
/// Masks the values of credential names in form text, JSON text, and addresses.
pub fn credential_values<'a>(text: &'a str, extra_names: &[&str]) -> Cow<'a, str>;
```

The credential names are `client_secret`, `client_assertion`, `password`, `access_token`, `refresh_token`, `id_token`,
`code`, and `code_verifier`. `extra_names` contains the configured query name.

## `apiman-proto-http`

The executor still rejects the type `oauth2`, because the engine replaces it before the call. The descriptor changes the
tab `auth`:

| Field | Path | Visible for | Metadata |
|-------|------|-------------|----------|
| `auth_type` | `auth.type` | always | New values `oauth2` and `inherit`. `whole_value` for `inherit`. |
| `auth_flow` | `auth.flow` | `oauth2` | Choice. Writes `client_credentials`. |
| `auth_authorization_url` | `auth.authorizationUrl` | Authorization Code | |
| `auth_token_url` | `auth.accessTokenUrl` | all grant types | |
| `auth_refresh_url` | `auth.refreshTokenUrl` | all grant types | |
| `auth_callback_url` | `auth.callbackUrl` | Authorization Code | Shows the default callback address |
| `auth_client_id` | `auth.credentials.clientId` | all grant types | |
| `auth_client_secret` | `auth.credentials.clientSecret` | all grant types | Secret |
| `auth_client_placement` | `auth.credentials.placement` | all grant types | Shows `basic_auth_header` |
| `auth_owner_username` | `auth.resourceOwner.username` | Password Credentials | |
| `auth_owner_password` | `auth.resourceOwner.password` | Password Credentials | Secret |
| `auth_scope` | `auth.scope` | all grant types | |
| `auth_state` | `auth.state` | Authorization Code | |
| `auth_pkce_off` | `auth.pkce.disabled` | Authorization Code | Toggle. Shows `false`. |
| `auth_pkce_method` | `auth.pkce.method` | Authorization Code | Shows `S256` |
| `auth_token_header` | `auth.tokenConfig.placement.header` | all grant types | Shows `Authorization`. Excludes `query`. |
| `auth_token_prefix` | none | all grant types | `FieldStore::TokenPrefix`. Shows `Bearer`. |
| `auth_token_query` | `auth.tokenConfig.placement.query` | all grant types | Excludes `header` |
| `auth_token_id` | `auth.tokenConfig.id` | all grant types | |
| `auth_auto_fetch` | `auth.settings.autoFetchToken` | all grant types | Toggle. Shows `true`. |
| `auth_auto_refresh` | `auth.settings.autoRefreshToken` | all grant types | Toggle. Shows `true`. |
| `auth_sign_in_parameters` | `auth.additionalParameters.authorizationRequest` | Authorization Code | List with the place `query` |
| `auth_token_parameters` | `auth.additionalParameters.accessTokenRequest` | all grant types | List with `body`, `header`, `query` |
| `auth_refresh_parameters` | `auth.additionalParameters.refreshTokenRequest` | all grant types | List with `body`, `header`, `query` |

- The three lists have `entry_toggle: false` and `credential_names: true`.
- "All grant types" means the three supported values of `auth.flow`. With `implicit`, only the type and the grant type
  are visible.
- `defaults_tabs` returns this tab. At the collection level, the editor does not offer `inherit`.
