# Research: OAuth 2.0 Authorization and Memory Indicator

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2027-01-01

This document records each technical decision, the reason, and the rejected alternatives. No clarification stays
open.

## Evidence

One throwaway prototype ran on Linux with the Rust 1.88 toolchain. The repository does not contain the prototype.

| Check | Result |
|-------|--------|
| `sha2` and `base64` give the challenge of RFC 7636, Appendix B. | Yes |
| 32 random bytes give a verifier of 43 characters. | Yes |
| Time to read and parse `/proc/self/status` | 15 µs |
| `VmRSS`, `statm`, and `smaps_rollup` with 300 MiB in use | 304 MiB in each source |
| A listener with a silent connection and an unrelated request still receives the callback. | Yes |
| A second bind of the same port fails, and the port is free after the end. | Yes, for both |
| `127.0.0.1` and `::1` can use the same port at the same time. | Yes |

The official schema gave these results for the authentication section:

| Content | Valid |
|---------|-------|
| The three grant types with all fields of FR-005 and FR-006, and `auth: inherit` | Yes |
| `type: oauth2` without `flow` | **No** |
| A `prefix` key in `tokenConfig` | **No** |
| `header` and `query` together in `tokenConfig.placement` | **No** |
| `disabled: true` in an extra parameter | **No** |
| A `callbackUrl` that stays after a change to Client Credentials | **No** |
| A `username` that stays after a change from `basic` to `bearer` | **No** |
| `extensions` in a request file or a folder file | **No** |
| `extensions` in `opencollection.yml` | Yes |

These facts come from the code of features 001 to 005:

- The key list in `yaml/schema.rs` already contains all OAuth 2.0 keys. A file with OAuth 2.0 loads without a warning.
- The engine replaces `auth: inherit` before it resolves the variables.
- The executor already sends the type `apikey` in a header or in a query pair. It removes this header after a redirect
  to a different server.
- The workspace editor has no value `inherit` in the list of authentication types.
- A test rejects the word `http` and the text `auth.` in the source of `apiman-tui`.
- Below 60 columns, the workspace shows only the resize message. The F1 control does not appear there.

## R1. Authorization model in `apiman-core`

- **Decision**: A new module `auth` reads a typed `OAuth2Config` from the authentication node. The document tree stays
  the source of truth. `to_node` creates a node with the key order of the schema table.
- **Decision**: `AuthConfig` has the values `None`, `Inherit`, `OAuth2`, and `Other`. `Other` contains the type name of
  `basic`, `bearer`, `apikey`, and all unsupported types.
- **Rationale**: The editor changes single nodes, so a save changes only the edited values. Unsupported values stay in
  the tree unchanged (FR-015).
- **Alternatives considered**:
  - Typed values for `Basic` and `Bearer`: They would repeat the rules of `apiman-proto-http`.
  - `OAuth2Config` as the source of truth: A save would lose unknown values.

## R2. Extra parameters

- **Decision**: `ExtraParameter` has a name, a value, and a place. Each call type has a `Vec` in file order.
- **Rationale**: The schema stores a list, and each entry has a place. The order of the file must stay stable.
- **Decision**: A sign-in parameter permits only the place `query`. A different place in a file gives an error that
  names the parameter.
- **Rationale**: A browser opens an address. It cannot send an additional header or a body.
- **Alternatives considered**: `BTreeMap` loses the place, the order, and repeated names.

## R3. Custom token prefix

- **Decision**: `opencollection.yml` contains a map of prefixes at `extensions.tui-apiman.oauth2.tokenPrefixes`. The
  key is the relative path of the item that has the configuration. The key `.` is the collection.
- **Rationale**: Only the collection file permits the key `extensions`. The map supports a different prefix for each
  request and folder.
- **Consequences**:
  - A save with a changed prefix reads the collection file again and prepares both files. It then renames the collection
    file and the edited file. Each file has its own write permissions.
  - `rename` adds the new key before the rename, and it removes the old key after it. `delete` removes the keys.
  - A rename with a different tool loses the prefix. The request then uses `Bearer`.
  - A folder without `opencollection.yml` cannot have a custom prefix. A save shows an error.
- **Alternatives considered**:
  - The prefix in the header name, for example `Authorization: JWT`: Other tools would send an incorrect header.
  - One prefix for the full collection: Two configurations could not have different prefixes.

## R4. Random values and PKCE

- **Decision**: `apiman-core` uses `getrandom` 0.4, `sha2` 0.11, and `base64` 0.23. A verifier and a state value
  contain 32 random bytes as URL-safe Base64 without padding.
- **Rationale**: All three crates use Rust only, and they support Rust 1.88. `getrandom` and `base64` are already in
  the lock file. 32 bytes are the recommendation of RFC 7636.
- **Alternatives considered**:
  - `ring` contains C code, and the core has no TLS crate.
  - `rand` adds more crates for the same system call.
  - `fastrand` is not a secure source.

## R5. Token calls

- **Decision**: The engine creates a `RequestModel` with the HTTP protocol and sends it with `ExecutorRegistry`. The
  contract [token-calls.md](./contracts/token-calls.md) gives the content.
- **Decision**: Each token call has these options:
  - The certificates, the proxy setting, the TLS settings, and the timeout of the request
  - The redirect limit 0, so that the executor returns the 3xx response (FR-021)
  - No cookie jar, so that cookies of the identity provider stay separate
- **Decision**: The authorization header uses the type `basic` of the executor. The engine first encodes the client
  identifier and the secret for a form, as RFC 6749, section 2.3.1, requires.
- **Decision**: A configuration without a client secret always sends `client_id` in the body.
- **Rationale**: One network path gives the same behavior for a token call and a request. `derived_secrets` already
  supplies the encoded credentials to the mask.
- **Alternatives considered**: The crate `oauth2` needs its own HTTP client interface and adds many crates.

## R6. Size limit of a token response

- **Decision**: `ExecutionContext` gets the field `body_limit: Option<u64>`. `ResponseBodyWriter` returns
  `CoreError::BodyTooLarge` above this limit. A token call uses 1 MiB for `body_limit` and for `ram_limit`.
- **Rationale**: Without this field, the executor writes a large body to a temporary file. FR-022 does not permit that.
- **Alternatives considered**: A check after the call is too late, because the file exists then.

## R7. Token attachment

- **Decision**: The engine replaces the OAuth 2.0 node with an `apikey` node directly before it calls the executor. The
  node contains the header name or the query name, the place, and the value with the prefix.
- **Rationale**: The executor already replaces a header with the same name, marks it as sensitive, and protects it after
  a redirect. FR-028 needs no new code.
- **Decision**: For a query parameter, the engine first removes the pairs with the same name from the URL and from
  `params`.
- **Decision**: The engine accepts only access tokens with the characters `0x20` to `0x7E`. RFC 6749 permits only these
  characters. FR-029 is thus satisfied.
- **Alternatives considered**: A change of the header list would repeat the redirect rules in the engine.

## R8. Token store

- **Decision**: `TokenStore` is a shared handle in `RunSession`. `TokenKey` contains the environment name and the full
  resolved `OAuth2Config`, which includes the cache identifier. The comparison uses all values, not a hash.
- **Rationale**: FR-032 does not permit a shared token for two different configurations with the same identifier. A hash
  alone could give the same value for two configurations.
- **Decision**: Each entry has its own asynchronous lock. A second caller waits for the active token call and then uses
  its result.
- **Decision**: A clear action removes the entry from the map. An active token call then writes its result into the
  removed entry. No later request can find it (FR-043).
- **Decision**: The store remembers each secret text that it received, until the session ends. The mask thus continues
  to cover an old token in an old response.

## R9. Expiry

- **Decision**: The expiry time is a monotonic `Instant`. The margin is the constant `EXPIRY_MARGIN` of 10 seconds
  (FR-033). Tests use the paused clock of Tokio.
- **Decision**: The fields are `std::time::Instant`, because `apiman-core` has no Tokio. The engine reads the
  current time only with `tokio::time::Instant::now().into_std()`. The standard clock ignores the
  paused clock of the tests.
- **Decision**: The request that caused a token call always uses the new token, also when the token expires in less than
  10 seconds. This rule prevents an endless sequence of token calls.
- **Decision**: `expires_in` can be a number or a text with a number. A different value means "no expiry time".
- **Alternatives considered**: The system clock can change during a session, and the remaining time would be incorrect.

## R10. Failed token calls in one run

- **Decision**: Each call of `run_in_session` has a map from `TokenKey` to the first error. A later step with the same
  key gets this error and makes no call (FR-061). A new run starts with an empty map.
- **Decision**: A failed refresh deletes the token and continues with the rule of automatic fetch. Only the error of the
  last attempt goes into the map.
- **Decision**: The error keeps its own key, for example `error.http.connect`. The step also gets the warning
  `warning.oauth2.token_call_failed`, so that the user knows which call failed.

## R11. Sign-in

- **Decision**: The engine creates the state value, the PKCE verifier, and the sign-in address. The trait
  `OAuth2InteractiveAuthorizer` only returns an `AuthorizationCode`. Only `SignInRequest` can create this value, and it
  checks the state value first.
- **Rationale**: An implementation of the trait cannot skip the state check (FR-052).
- **Decision**: The trait returns `BoxFuture`, as `ProtocolExecutor` does. No crate for asynchronous traits is
  necessary.
- **Decision**: `NonInteractiveAuthorizer` is the default of `CollectionRunner`. It returns an error immediately.
- **Decision**: A callback with an incorrect state value shows a security error, and the sign-in continues to wait.
- **Rationale**: Each local program can send a request to the port. Such a request must not stop a correct sign-in.

## R12. Callback listener

- **Decision**: `apiman-tui` owns the sockets. Pure functions in `apiman-core` read the request line and create the
  response bytes.
- **Rationale**: The constitution permits no protocol logic in `apiman-tui`, and a test enforces this rule.
- **Decision**: The address must use `http` and one of the hosts `127.0.0.1`, `::1`, or `localhost`. All other addresses
  use only the pasted callback.
- **Decision**: For `localhost`, the listener binds `127.0.0.1` and `::1`. One successful bind is sufficient.
- **Rationale**: Some systems try the IPv6 address first.
- **Decision**: Each connection has its own task, 5 seconds, and a limit of 8 KiB. The listener accepts at most 16
  connections at the same time.
- **Rationale**: Browsers open additional connections without a request. A listener that reads one connection at a time
  would wait for them.
- **Alternatives considered**: The server feature of `hyper` would add a protocol crate to `apiman-tui`.

## R13. Browser start

| System | Condition | Program |
|--------|-----------|---------|
| Linux | `DISPLAY` or `WAYLAND_DISPLAY` is set, and the session is not remote. | `xdg-open <address>` |
| macOS | The session is not remote. | `open <address>` |
| Windows | The session is not remote. | `rundll32 url.dll,FileProtocolHandler <address>` |

- **Decision**: `SSH_CONNECTION` or `SSH_TTY` shows a remote session, as the clipboard already does.
- **Decision**: The program gets no standard streams. A separate thread waits for its end, so that the exit of the
  workspace does not wait for the browser.
- **Rationale**: Without a display, `xdg-open` can start a text browser in the same terminal and damage the screen.
- **Alternatives considered**: `cmd /C start` reads the character `&` as the end of a command. Each sign-in address
  contains this character, and an untrusted address could start a program.

## R14. Editor metadata

- **Decision**: `FieldDescriptor` and `TabDescriptor` get the additions in
  [core-auth.md](./contracts/core-auth.md#protocol-metadata). They describe the value `inherit`, default values, fields
  that exclude each other, and credential names.
- **Decision**: `ProtocolUiDescriptor::defaults_tabs` supplies the tabs for a folder and a collection.
- **Decision**: After a change of a choice, the editor moves the values of hidden fields to the drafts. The values come
  back with the old choice.
- **Rationale**: The official schema rejects fields of a different grant type (FR-007). This rule also corrects the
  change from `basic` to `bearer`.
- **Alternatives considered**: OAuth 2.0 fields in the source of `apiman-tui` would break the boundary test.

## R15. Settings of folders and collections

- **Decision**: `DefaultsDocument` opens `folder.yml` or `opencollection.yml`. It has the same functions as
  `RequestDocument`: read a field, change a field, discard, and save with all write checks.
- **Decision**: After a save, the workspace scans the collection again, because the collection caches the defaults.
- **Alternatives considered**: Only the external text editor. FR-009 requires an editor in the workspace.

## R16. Token state on the screen

- **Decision**: A task calculates the source and the `TokenKey` of the open item, because this step reads `.env` files.
  `update()` then reads the state from the store.
- **Decision**: The remaining time has minutes as its smallest unit. The timer of the memory indicator updates the
  text, and a draw follows only when the text changes.
- **Rationale**: A display with seconds would draw one frame each second without an operation.

## R17. Memory use

- **Decision**: On Linux, the reader uses the line `VmRSS` of `/proc/self/status`. On macOS and Windows, it uses the
  crate `memory-stats` 1.2. A different system gives no value.
- **Rationale**: `VmRSS` is in kB. `statm` needs the page size, which is not 4 KiB on all ARM systems.
- **Rationale**: The workspace denies `unsafe` code. `memory-stats` contains the two necessary system calls and adds
  no other new crate. The Linux build does not contain it.
- **Decision**: The loop reads the value every 2 seconds on the user interface thread. A read takes 15 µs on Linux.
- **Alternatives considered**: `sysinfo` is much larger.

## R18. Position of the indicator

- **Decision**: The indicator is at the right end of the status bar. The key row with `F1 Help` is directly above it
  (FR-072). Its click area does not change.
- **Decision**: The full form is `MEM 12 MB`, and the short form is `12 MB`. The TLS warning and the names come first.
  The message gets the remaining columns.
- **Decision**: The draw writes borrowed text directly into the frame buffer. It allocates no memory.
- **Decision**: Below 60 columns, the two last rows show the F1 control and the indicator below the resize message. The
  help overlay also opens there.
- **Rationale**: SC-012 starts at 20 columns. Without this change, the F1 control is not visible below 60 columns.

## R19. Masks

- **Decision**: The mask by value stays the main protection. The engine adds each new secret before its first use:
  - The client secret, the password, and the encoded credentials
  - The access token, the refresh token, the authorization code, and the PKCE verifier
  - The extra parameters of FR-064
- **Decision**: A second function masks the values of credential names in form text, JSON text, and addresses. It is for
  the error description of an identity provider, which can contain an unknown credential.
- **Decision**: The name of the configured token header becomes a sensitive header name for the run.
- **Decision**: Logs contain only the action and the error key of a token call (FR-070).
- **Decision**: The sign-in dialog shows the address through the mask. The copy action gives the real address, as
  FR-080 of feature 004 requires.
- **Decision**: The state value is not a secret of FR-064. The engine does not add it to the mask, so the dialog shows
  it. With the PKCE method `plain`, the address contains the PKCE secret, and the mask covers that part.

## R20. Tests

- **Decision**: The mock identity provider is a handler for the mock servers that exist in `apiman-proto-http` and
  `apiman-cli`. It counts token calls and checks the PKCE challenge.
- **Decision**: The browser start and the memory reader are traits in `apiman-tui`. No automated test opens a browser.
- **Decision**: The `apiman-engine` tests use a fake executor. They thus prove that the engine needs no HTTP crate.
