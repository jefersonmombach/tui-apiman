# Data Model: OAuth 2.0 Authorization and Memory Indicator

**Plan**: [plan.md](./plan.md) | **Research**: [research.md](./research.md)

All types with secret values have a `Debug` form without these values.

## `apiman-core`: `auth`

### AuthConfig

| Value | Meaning |
|-------|---------|
| `None` | The item has no authentication section. It sends no credentials. |
| `Inherit` | The text `inherit`. The nearest parent supplies the configuration. |
| `OAuth2(OAuth2Config)` | A supported OAuth 2.0 configuration |
| `Other(String)` | A different type. The executor accepts or rejects it. |

### OAuth2Config

| Field | Type | Default | Key in the file |
|-------|------|---------|-----------------|
| `grant` | `OAuth2GrantType` | none | `flow` |
| `authorization_url` | `String` | empty | `authorizationUrl` |
| `token_url` | `String` | empty | `accessTokenUrl` |
| `refresh_url` | `Option<String>` | `token_url` | `refreshTokenUrl` |
| `callback_url` | `Option<String>` | `http://127.0.0.1:8765/callback` | `callbackUrl` |
| `client_id` | `String` | empty | `credentials.clientId` |
| `client_secret` | `Option<String>` | none | `credentials.clientSecret` |
| `credentials_placement` | `OAuth2CredentialsPlacement` | `BasicAuthHeader` | `credentials.placement` |
| `username`, `password` | `Option<String>` | none | `resourceOwner.*` |
| `scope` | `Option<String>` | none | `scope` |
| `state` | `Option<String>` | a random value | `state` |
| `pkce` | `Option<PkceMethod>` | `Some(S256)` | `pkce.disabled`, `pkce.method` |
| `sign_in_parameters` | `Vec<ExtraParameter>` | empty | `additionalParameters.authorizationRequest` |
| `token_parameters` | `Vec<ExtraParameter>` | empty | `additionalParameters.accessTokenRequest` |
| `refresh_parameters` | `Vec<ExtraParameter>` | empty | `additionalParameters.refreshTokenRequest` |
| `token_id` | `Option<String>` | none | `tokenConfig.id` |
| `token_placement` | `OAuth2TokenPlacement` | `Header` with `Authorization` and `Bearer` | `tokenConfig.placement` |
| `auto_fetch` | `bool` | `true` | `settings.autoFetchToken` |
| `auto_refresh` | `bool` | `true` | `settings.autoRefreshToken` |

The prefix of `token_placement` comes from the prefix map, not from this section.

| Enumeration | Values in the file |
|-------------|--------------------|
| `OAuth2GrantType` | `authorization_code`, `client_credentials`, `resource_owner_password_credentials` |
| `OAuth2CredentialsPlacement` | `basic_auth_header`, `body` |
| `OAuth2TokenPlacement` | `Header { name, prefix }`, `QueryParam { name }` |
| `PkceMethod` | `S256`, `plain` |
| `ParameterPlace` | `header`, `query`, `body` |

An empty text counts as an absent value. An entry without a place uses `body` for a token call and `query` for a
sign-in.

### Validation

The engine does these checks after the resolution of the variables and before a network call:

| Rule | Error |
|------|-------|
| `flow: implicit` | `error.oauth2.unsupported_grant` |
| `tokenConfig.source: id_token` | `error.oauth2.unsupported_source` |
| A value has an incorrect type or is not in its enumeration. | `error.oauth2.invalid_field` |
| A necessary field is empty. | `error.oauth2.missing_field` |
| A variable has no value. | `error.variable.undefined` |
| An address does not start with `http://` or `https://`, or has a control character. | `error.oauth2.invalid_address` |
| An extra parameter has a reserved name. | `error.oauth2.reserved_parameter` |
| A sign-in parameter has a place other than `query`. | `error.oauth2.parameter_place` |

Necessary fields:

| Grant type | Fields |
|------------|--------|
| All | `accessTokenUrl`, `credentials.clientId` |
| Authorization Code | `authorizationUrl` |
| Password Credentials | `resourceOwner.username`, `resourceOwner.password` |

The resolution is always strict, also when the run permits undefined variables.

### Secret parameters

`is_secret_parameter(name)` is true in each of these cases. The comparison ignores upper case and lower case.

- The name is `client_assertion`.
- The name contains `secret`, `password`, `token`, or `key`.

### OAuth2Token

| Field | Type |
|-------|------|
| `access_token` | `Arc<str>` |
| `token_type` | `Option<String>` |
| `refresh_token` | `Option<Arc<str>>` |
| `scope` | `Option<String>` |
| `obtained_at` | `Instant` |
| `expires_at` | `Option<Instant>` |

The type has no conversion to a YAML node. The writer accepts only nodes, so a save cannot contain a token.

### TokenPrefixes

A map from an item path to a prefix in `opencollection.yml`. An absent entry means `Bearer`. An empty text means no
prefix. A path uses `/` on all systems.

## `apiman-core`: documents

### DefaultsDocument

| Field | Description |
|-------|-------------|
| `owner` | The collection, or the path of one folder |
| `tree`, `saved_tree` | The current content and the saved content |
| `fingerprint` | The content that the loader read |

- Descriptor paths start at the section `request`.
- A folder without `folder.yml` gets a new file with its name at the first save.
- A folder without `opencollection.yml` gets the same new file that `Collection::create` writes.

## `apiman-engine`

### TokenKey

| Field | Description |
|-------|-------------|
| `environment` | The name of the active environment |
| `config` | The full resolved `OAuth2Config` with the prefix and the cache identifier |

### TokenStore

A handle that all copies share.

| Part | Description |
|------|-------------|
| `entries` | A map from `TokenKey` to an entry with an asynchronous lock and an optional token |
| `secrets` | Each secret text that the store received in this session |

### TokenState

| Value | Condition |
|-------|-----------|
| `None` | The store has no token for the key. |
| `Active { remaining }` | The expiry time is more than 10 seconds away, or the token has no expiry time. |
| `Expired { can_refresh }` | The expiry time is at most 10 seconds away. |

### SignInRequest

| Field | Description |
|-------|-------------|
| `address` | The full sign-in address |
| `callback` | The resolved callback address. It can be local or external. |
| `state` | The expected state value |
| `verifier` | The PKCE secret. It is private to the engine. |

`AuthorizationCode` has no public constructor.

### Token decision for one request

| Token state | `auto_refresh` | Refresh token | Next step |
|-------------|----------------|---------------|-----------|
| Active | any | any | Use the token. |
| Expired | on | yes | Refresh. After a failure, delete the token and use the row "None". |
| Expired | off, or no refresh token | any | Use the row "None". |
| None | any | none | With automatic fetch, get a token. Without it, give `error.oauth2.no_token`. |

`RunOptions::always_fetch_tokens` has priority over `auto_fetch`. Only the run command sets it (FR-057).

### Result of a token call

| Result | Token store |
|--------|-------------|
| A manual "get" action fails or is cancelled. | No change |
| A "get" call succeeds. | The new token replaces the old token. |
| A refresh succeeds without a new refresh token. | The old refresh token stays. |
| A refresh fails, also after a manual action. | The token is deleted. |
| A request with the token gets the status 401. | No change |

## `apiman-tui`

### Sign-in attempt

| Field | Description |
|-------|-------------|
| `address` | The sign-in address for the dialog and the copy action |
| `listening` | Waiting, external address, or port in use |
| `input` | The text field for the pasted text |
| `error` | The last rejected callback or paste |
| `answers` | The channel to the authorizer |
| `cancel` | The cancel token of the attempt |

State transitions:

```text
started -> waiting
waiting -> waiting    a wrong state value, an unrelated request, or an incorrect paste
waiting -> exchange   a callback with the correct state value, or a pasted code
waiting -> failed     an error of the identity provider, Esc, or 5 minutes
exchange -> done      the token call succeeds
exchange -> failed    the token call fails
```

The listener closes when the state `waiting` ends.

### Token panel

The prepared text of the token section: source, state, remaining time, scope, refresh token, and masked token.
`update()` writes the text only when it changes.

### Memory indicator

| Field | Description |
|-------|-------------|
| `megabytes` | The last visible number. `None` hides the indicator. |
| `full`, `short` | The two prepared texts. A change reuses their memory. |

The number is the byte count divided by 1,048,576 and rounded to the nearest whole number.
