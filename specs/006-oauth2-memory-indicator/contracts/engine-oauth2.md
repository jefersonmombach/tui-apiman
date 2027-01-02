# Contract: OAuth 2.0 in `apiman-engine` and `apiman-cli`

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Module `oauth2`

```rust
/// Gets an authorization code from a user.
pub trait OAuth2InteractiveAuthorizer: Send + Sync {
    fn authorize<'a>(&'a self, request: &'a SignInRequest)
        -> BoxFuture<'a, Result<AuthorizationCode, EngineError>>;
}

/// Returns `error.oauth2.sign_in_required` immediately. It is the default.
pub struct NonInteractiveAuthorizer;

impl SignInRequest {
    /// The full address for the browser. It can contain a secret.
    pub fn address(&self) -> &str;
    /// The address for the screen. It masks only the secrets.
    pub fn masked_address(&self) -> String;
    pub fn callback(&self) -> &CallbackAddress;
    /// The text of the callback address.
    pub fn callback_address(&self) -> &str;
    /// Checks the query of a callback. Only this function and `accept_pasted` create a code.
    pub fn accept_callback(&self, query: &str) -> Result<AuthorizationCode, EngineError>;
    pub fn accept_pasted(&self, text: &str) -> Result<AuthorizationCode, EngineError>;
}

#[derive(Clone, Default)]
pub struct TokenStore { /* private */ }
impl TokenStore {
    pub fn state(&self, key: &TokenKey) -> TokenSnapshot;
    pub fn access_token(&self, key: &TokenKey) -> Option<Arc<str>>;
    pub fn clear(&self, key: &TokenKey);
    pub fn clear_all(&self);
}
/// The state, the scope, and the presence of a refresh token. It contains no token. The scope is
/// masked, but the caller must sanitize it before it is shown.
pub struct TokenSnapshot { /* public fields */ }
```

`AuthorizationCode`, `TokenKey`, and `SignInRequest` show no secret in their `Debug` form.

## Runner

```rust
impl CollectionRunner {
    pub fn with_authorizer(self, authorizer: Arc<dyn OAuth2InteractiveAuthorizer>) -> Self;

    /// The effective authorization of one item. It reads files and makes no network call.
    pub fn authorization(&self, item: AuthItem<'_>, options: &RunOptions, session: &RunSession)
        -> Result<AuthView, EngineError>;

    /// Gets or refreshes the token of one item, for an explicit action of the user.
    pub async fn token_action(&self, item: AuthItem<'_>, action: TokenAction, options: &RunOptions,
        control: &RunControl, session: &RunSession) -> Result<TokenOutcome, EngineError>;

    /// The masks of a session with the secrets of one open item and of its parents.
    pub fn item_redactor(&self, collection: &Collection, item: Option<AuthItem<'_>>, options: &RunOptions,
        session: &RunSession) -> Result<Redactor, EngineError>;
}

pub enum AuthItem<'a> {
    Request { collection: &'a Collection, id: ItemId, document: &'a RequestDocument },
    Folder { collection: &'a Collection, id: ItemId, document: &'a DefaultsDocument },
    Collection { collection: &'a Collection, document: &'a DefaultsDocument },
}
pub struct AuthView {
    /// The item that has the configuration. `None` means the item itself.
    pub inherited_from: Option<String>,
    /// `None` when the effective authorization is not OAuth 2.0 or is not valid.
    pub key: Option<TokenKey>,
    pub problem: Option<Message>,
}
pub enum TokenAction { Get, Refresh }
pub struct TokenOutcome { pub warnings: Vec<Message> }

impl RunSession { pub fn tokens(&self) -> &TokenStore; }
pub struct RunOptions { /* existing fields */ pub always_fetch_tokens: bool }

pub trait StepObserver: Send {
    /* existing functions */
    /// Called before the send of a step that uses an OAuth 2.0 token.
    fn token_attached(&mut self, _index: usize) {}
}
```

A cancelled token action returns `error.oauth2.sign_in_cancelled`.

`RunSession::clear` also deletes all tokens. An earlier copy of the store handle then contains no token.

## Step sequence

Steps 1 to 5 and 7 to 10 of the [engine API](../../001-core-engine-foundation/contracts/engine-api.md#step-sequence)
stay the same. These steps come between steps 5 and 6:

1. Read the effective authentication section. Continue with step 6 if its type is not `oauth2`.
2. Resolve the section in strict mode and validate it.
3. If this run has an error for the same `TokenKey`, use this error.
4. Wait for the lock of the entry, and follow the token decision in the data model.
5. Add the new secrets to the redactor.
6. Replace the section as [token-calls.md](./token-calls.md#token-attachment) describes.

- The cancel token of the run stops a token call and a sign-in. The step then has the status `cancelled`.
- `duration_ms` of the response does not include these steps. A token call is not a step of the report (FR-024).
- If the registry has no HTTP executor, the step fails with `error.engine.unregistered_protocol`.
- `run_request` uses the same sequence with an empty token store.
- A step without a token sends no request. Its status is `error`, and `stop_on_failure` applies.

## Run command

| Topic | Rule |
|-------|------|
| Authorizer | The CLI does not set one, so the default applies. |
| `always_fetch_tokens` | `true` |
| Token store | Empty at the start of each run |
| New flags | None |
| Exit codes | A failed token call and a necessary sign-in give exit code 1. |
| Output | Errors and warnings use the existing report fields. The JSON schema does not change. |
| Warnings | They go to stderr after the run, as the other step warnings do. |

`apiman-cli` needs no change outside `run.rs`, where it sets `always_fetch_tokens`.
