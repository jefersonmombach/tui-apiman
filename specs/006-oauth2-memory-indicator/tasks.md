---

description: "Task list for OAuth 2.0 authorization and the memory indicator"
---

# Tasks: OAuth 2.0 Authorization and Memory Indicator

**Input**: Design documents from `/specs/006-oauth2-memory-indicator/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/](./contracts/)

**Tests**: The specification requires automated tests (SC-002 to SC-014). This list contains them.

**Organization**: Each user story has one phase. The two P1 stories come first. The three P2 stories follow
their dependencies. The headless runs come later than in the plan, because they need the refresh of User Story 3. Each
phase ends with a checkpoint.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: The task can run in parallel with adjacent `[P]` tasks. It changes different files.
- **[Story]**: The user story of the task, for example `[US1]`.
- The text `data-model.md` identifies [data-model.md](./data-model.md). It is the source for field rules.
- The text `R1` to `R20` identifies a decision in [research.md](./research.md).
- The names `collection-file.md`, `token-calls.md`, `core-auth.md`, `engine-oauth2.md`, `workspace-ui.md`, and
  `i18n-keys.md` identify files in [contracts/](./contracts/).
- **Maintainer**: The user must do or approve the task.

## Rules for Every Task

- Section XI of the constitution applies to each task. Run the "Quality checks" of [quickstart.md](./quickstart.md)
  before you complete a task. The `--ignored` tests and the license check are necessary only in the last phase.
- A task that adds code also adds unit tests in the same source file.
- An integration test task comes after the code that it tests. A commit with failing tests would break section XI.
- If a later task uses an internal item first, mark the item with `#[cfg_attr(not(test), expect(dead_code))]`. The later
  task removes the mark.
- Add each dependency in the task that uses it first. Put the version in `[workspace.dependencies]`. Then run
  `cargo +1.88 check --workspace --all-targets --locked`, and commit `Cargo.lock`.
- Obey the "Design Rules" of the plan. Add each secret to the redactor before its first use (R19).
- Add each new text to `en.yml`, `pt-BR.yml`, and `es.yml` in `crates/apiman-core/i18n/` in the same task (FR-079).
- Do not write a protocol name or a payload path in `crates/apiman-tui/src`. This rule includes comments and the word
  `http`. A test enforces it.
- A task that adds an action also adds its row to the key table and its `tui.action.*` text.
- `update()` does no input or output. `render()` reads no file and starts no task.
- Do not use `unsafe` code or the `print` macros.
- Change an existing test only if SC-014 permits it. T001 extends this list.
- Mark a test with a time limit with `#[ignore]`.
- No automated test opens a browser or uses a network other than the loopback interface.
- If a task changes a contract, update the contract in the same commit.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Correct one conflict in the specification, and create the module files. No behavior changes.

- [X] T001 **Maintainer**: Extend the list of SC-014 in `specs/006-oauth2-memory-indicator/spec.md` after the approval of the user. The contracts need two more kinds of test changes:
  - The test `exactly_three_fields_are_secret` in `crates/apiman-proto-http/src/ui.rs`, because `core-auth.md` adds two secret fields.
  - Tests that only need a new struct field or a new parameter to compile. Their expected results stay the same. Examples are the callers of `Collection::delete`.
  - Add a row S4 to "Specification Updates" in `specs/006-oauth2-memory-indicator/plan.md`.
- [ ] T002 Create the new module files of the plan tree in `specs/006-oauth2-memory-indicator/plan.md`. Each file has one module comment. Declare these modules:
  - `crates/apiman-core/src/auth/mod.rs`, `pkce.rs`, `callback.rs`, and `address.rs` in the same directory, `crates/apiman-core/src/collection/defaults.rs`, and `crates/apiman-core/src/collection/prefixes.rs`
  - `crates/apiman-engine/src/oauth2/mod.rs`, and `store.rs`, `call.rs`, and `sign_in.rs` in the same directory
  - `crates/apiman-tui/src/memory.rs`, `browser.rs`, `tasks/sign_in.rs`, `app/token.rs`, `app/sign_in.rs`, `render/token.rs`, and `render/sign_in.rs`

**Checkpoint**: All builds succeed, and all existing tests pass without a change.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Add the formats, the masks, the limits, the metadata, and the token store that several stories need.

**⚠️ CRITICAL**: No token can exist before this phase is complete. The redactor functions come before the first token.

- [ ] T003 Add `AuthError` with `key()`, `args()`, and `KEYS` to `crates/apiman-core/src/auth/mod.rs`. In `crates/apiman-core/src/error.rs`, add `CoreError::Auth`, `CoreError::BodyTooLarge`, and the error for `error.write.prefix_needs_collection`. Add all errors and both warnings of `i18n-keys.md` to the three catalogs. Extend `crates/apiman-core/tests/i18n.rs` with `AuthError::KEYS`. Depends on T002.
- [ ] T004 [P] Implement `encode`, `add_query`, `query_pairs`, and `remove_query` in `crates/apiman-core/src/auth/address.rs` (`core-auth.md`). Existing parameters and the fragment of an address stay correct. Depends on T002.
- [ ] T005 [P] Add `Redactor::add_header` and `credential_values` to `crates/apiman-core/src/redact.rs` with the credential names of `core-auth.md` (R19, FR-064 to FR-066). Test form text, JSON text, and addresses. Depends on T002.
- [ ] T006 Implement the authorization model in `crates/apiman-core/src/auth/mod.rs` (R1, R2, FR-003 to FR-006). Depends on T003.
  - Add `AuthConfig` with the values `AuthConfig.None`, `AuthConfig.Inherit`, `AuthConfig.OAuth2`, and `AuthConfig.Other`. Add `OAuth2Config`, `ExtraParameter`, and the enumerations `OAuth2GrantType`, `OAuth2CredentialsPlacement`, `OAuth2TokenPlacement`, `PkceMethod`, and `ParameterPlace` with the values in `data-model.md`.
  - Follow `OAuth2Config.grant`, `OAuth2Config.authorization_url`, `OAuth2Config.token_url`, `OAuth2Config.refresh_url`, `OAuth2Config.callback_url`, `OAuth2Config.client_id`, `OAuth2Config.client_secret`, and `OAuth2Config.credentials_placement` in `data-model.md`.
  - Follow `OAuth2Config.username`, `OAuth2Config.password`, `OAuth2Config.scope`, `OAuth2Config.state`, `OAuth2Config.pkce`, `OAuth2Config.sign_in_parameters`, `OAuth2Config.token_parameters`, and `OAuth2Config.refresh_parameters` in `data-model.md`.
  - Follow `OAuth2Config.token_id`, `OAuth2Config.token_placement`, `OAuth2Config.auto_fetch`, and `OAuth2Config.auto_refresh` in `data-model.md`.
  - Implement `from_node`, `to_node`, `validate`, and `is_secret_parameter` with the signatures of `core-auth.md`. Use the tables "Validation" and "Secret parameters" in `data-model.md` and the table "Reserved names" in `token-calls.md` (FR-014, FR-015, FR-019).
  - Each type with a secret has a `Debug` form without the secret.
- [ ] T007 Add `OAuth2Token` to `crates/apiman-core/src/auth/mod.rs`. Follow `OAuth2Token.access_token`, `OAuth2Token.token_type`, `OAuth2Token.refresh_token`, `OAuth2Token.scope`, `OAuth2Token.obtained_at`, and `OAuth2Token.expires_at` in `data-model.md`. Add no conversion to a `Node` (FR-030, FR-067). Depends on T006.
- [ ] T008 [P] Add `ExecutionContext.body_limit` to `crates/apiman-core/src/protocol.rs`, and obey it in `ResponseBodyWriter` in `crates/apiman-core/src/response.rs` (R6, FR-022). Stop the transfer at the limit in `crates/apiman-proto-http/src/executor.rs`. Write no byte to disk before the error. Set `None` in `crates/apiman-engine/src/runner.rs` and in the contexts of the existing tests. Extend `crates/apiman-core/tests/response_body.rs` and `crates/apiman-proto-http/tests/responses.rs`. Depends on T003.
- [ ] T009 Add the metadata of `core-auth.md` to `crates/apiman-core/src/protocol.rs`: `DefaultValue`, `WholeValue`, `FieldStore`, the new fields of `FieldDescriptor`, `TabDescriptor.authorization`, and `ProtocolUiDescriptor::defaults_tabs` (R14). Set neutral values in `crates/apiman-proto-http/src/ui.rs`, `crates/apiman-engine/tests/registry.rs`, and `crates/apiman-tui/tests/support/fake.rs`. Depends on T008.
- [ ] T010 Implement the token store in `crates/apiman-engine/src/oauth2/store.rs` (R8, R9, FR-030 to FR-033, FR-043). Depends on T007.
  - Follow `TokenKey.environment`, `TokenKey.config`, `TokenStore.entries`, and `TokenStore.secrets` in `data-model.md`.
  - Follow `TokenState.None`, `TokenState.Active`, and `TokenState.Expired` in `data-model.md`. Use the constant `EXPIRY_MARGIN`.
  - Implement `state`, `access_token`, `clear`, `clear_all`, and `TokenSnapshot` with the signatures of `engine-oauth2.md`. `TokenSnapshot` and each `Debug` form contain no token.
  - Read the current time only with `tokio::time::Instant::now().into_std()` (R9). Test with the paused clock of Tokio. Test that a token call that ends after a clear action stores no token that a later request can find.
- [ ] T011 Add the store to `RunSession` in `crates/apiman-engine/src/session.rs`, with `tokens()`. `RunSession::clear` must call `clear_all` on the shared handle before it replaces the value, so that an earlier copy of the handle is also empty (FR-039). Extend `crates/apiman-engine/tests/session.rs`. Depends on T010.
- [ ] T012 [P] Add a 2-second timer to `turns` in `crates/apiman-tui/src/runtime.rs`, which sends a new action `Tick` to `update()` in `crates/apiman-tui/src/app/update.rs` (R16, R17). A tick causes a draw only if `update()` reports a change. The test `no_frame_is_drawn_for_ten_seconds_without_an_event` must pass without a change. Do not log a tick. Depends on T002.
- [ ] T013 [P] Write `crates/apiman-core/tests/auth.rs`, and extend `crates/apiman-core/tests/schema.rs` and `crates/apiman-core/tests/redaction.rs`. Depends on T007 and T005.
  - Each grant type with all fields of FR-005 and FR-006 is valid against the official schema (FR-007). Test also `auth: inherit`.
  - An Implicit grant type, an identity token source, and an unknown value stay unchanged after a save, and `validate` names the value (FR-015).
  - Each row of the table "Validation" in `data-model.md` gives its error key.

**Checkpoint**: `cargo test -p apiman-core --test auth` passes. The program has no new visible behavior.

---

## Phase 3: User Story 1 - Configure OAuth 2.0 and Fetch a Token in the Workspace (Priority: P1) 🎯 MVP

**Goal**: A user configures Client Credentials or Password Credentials on a request, gets a token, and sends the request
with the token.

**Independent Test**: Configure a request with Client Credentials against a local mock identity provider. Get a token,
send the request, and examine the request that the mock server receives.

The settings of folders and collections come in Phase 5, together with the inheritance. Until Phase 7, an
Authorization Code configuration gives `error.oauth2.sign_in_required`.

### Token Engine

- [ ] T014 [P] [US1] Create the token request in `crates/apiman-engine/src/oauth2/call.rs` for Client Credentials and Password Credentials (R5, FR-016 to FR-018, FR-021). Follow the sections "Token call" and "Request options" of `token-calls.md`. Use a `RequestModel` and no HTTP crate. Encode both client values for a form before the header, and add the encoded forms to the mask (FR-065). Test the exact body, the header, and each place of an extra parameter. Depends on T010 and T004.
- [ ] T015 [P] [US1] Read and write the prefix map in `crates/apiman-core/src/collection/prefixes.rs` with the rules "Token prefix" of `collection-file.md` (R3, FR-008, FR-026). Follow `TokenPrefixes` in `data-model.md`. Add `Defaults.token_prefixes` in `crates/apiman-core/src/collection/document.rs`. Add `Collection::save_with_prefix` for a `RequestDocument`, which checks and prepares both files before the first rename. Follow the rules for `opencollection.yml` in `core-auth.md`: a new read, and a separate `WriteOptions`. Without a collection file, a custom prefix gives `error.write.prefix_needs_collection` and writes nothing. Extend `crates/apiman-core/tests/write.rs`, also with a collection file that changed after the scan, and with comments in only one of the two files. Depends on T003.
- [ ] T016 [US1] Keep the prefix map correct in `rename` and `delete` in `crates/apiman-core/src/collection/manage.rs` with the rules of `core-auth.md` (R3, FR-008). Add the new key before a rename, and remove the old key after it. Include the content of a folder. Update the callers in `crates/apiman-tui/src/tasks/files.rs` and `crates/apiman-tui/src/app/manage.rs`. A `CommentLoss` error opens the existing comment dialog, which names the file. Extend `crates/apiman-core/tests/manage.rs` with a rename and a delete of a request and of a folder. Without an entry in the map, they do not write the collection file. Depends on T015.
- [ ] T017 [US1] Read the token response in `crates/apiman-engine/src/oauth2/call.rs` with the sequence "Response" of `token-calls.md` (R5, R9, FR-020, FR-022, FR-029). Depends on T014 and T005.
  - Add the access token and the refresh token to the store secrets and to the redactor before any other use.
  - Send the provider text through the mask by value, `credential_values`, and the sanitizer, in this sequence (FR-069). Limit it to 256 characters.
  - Give `warning.oauth2.insecure_address` for an address without encryption on a different computer (FR-023).
  - Give `error.oauth2.token_timeout` when the time limit ends.
- [ ] T018 [US1] Return the source of the effective authorization from `crates/apiman-engine/src/inherit.rs`: the item path and its prefix from `Defaults.token_prefixes`. An inherited configuration uses the key of its source. Keep the existing rule for `inherit` unchanged. Depends on T015.
- [ ] T019 [US1] Add the token steps to `execute` in `crates/apiman-engine/src/runner.rs`, between steps 5 and 6 of "Step sequence" in `engine-oauth2.md` (R7, R8, FR-019, FR-024, FR-025, FR-027, FR-034, FR-037). Depends on T017, T018, and T011.
  - Put the steps in `crates/apiman-engine/src/oauth2/mod.rs`, and call them from the runner.
  - Resolve the section in strict mode. Hold the lock of the entry during the token call.
  - Use an active token. In all other states, get a new token if `auto_fetch` is on. If it is off, give `error.oauth2.no_token`.
  - Replace the section as "Token attachment" in `token-calls.md` describes. Before a query placement, remove the pairs with the same name.
  - Add the name of the token header with `Redactor::add_header`. Call the new function `StepObserver::token_attached` in `crates/apiman-engine/src/session.rs`.
  - The cancel token stops a token call, and the step gets the status `cancelled`. `run_request` uses an empty store.
  - A token call needs the HTTP executor. If the registry does not have it, the step fails with `error.engine.unregistered_protocol`.
- [ ] T020 [US1] Add `AuthItem::Request`, `AuthView`, `TokenAction::Get`, `TokenOutcome`, `CollectionRunner::authorization`, and `CollectionRunner::token_action` to `crates/apiman-engine/src/runner.rs` with the signatures of `engine-oauth2.md` (FR-040). `authorization` makes no network call. A "get" action that fails or that the user cancels does not change the store. Depends on T019.
- [ ] T021 [P] [US1] Write `crates/apiman-engine/tests/oauth2.rs` with a fake executor that counts token calls (R20). Add the fake to `crates/apiman-engine/tests/support/mod.rs`. Test the token steps, `auto_fetch` off, each validation error with zero network calls, a cancel, the report without the token call (FR-024), and a failed "get" action. Depends on T020.
- [ ] T022 [P] [US1] Write `crates/apiman-proto-http/tests/oauth2.rs` with a mock identity provider on the existing mock server (R20, SC-002). Depends on T019.
  - Test Client Credentials and Password Credentials, both credential places, no secret, and extra parameters.
  - Test a redirect of the token address, 1 MiB and more of data with no temporary file, and a private certificate authority.
  - Test the header with a custom prefix and no prefix, a custom header name, and the query parameter. Test that a header with the same name is replaced.
  - Name the tests for FR-028 with the word `redirect`. After a redirect to a different server, the token is absent for each placement.

### Editor and Token Section

- [ ] T023 [P] [US1] Add the fields of the table in `core-auth.md` to the tab `auth` in `crates/apiman-proto-http/src/ui.rs`, with `authorization: true` and the labels `ui.http.field.auth_*` (FR-010, FR-012, FR-013, FR-049). Update the test of the secret fields as T001 permits. The executor continues to reject the type `oauth2`. Depends on T009.
- [ ] T024 [US1] Support the new metadata in `crates/apiman-tui/src/app/editor.rs` and `crates/apiman-tui/src/render/editor.rs` (R14, FR-009, FR-010). Extend `crates/apiman-tui/tests/support/fake.rs` with fields that use this metadata. Depends on T009.
  - Show a default value with the mark `(default)` only while `excludes` has no value. A toggle with the shown default `true` changes to `false` first.
  - After a change of a choice, move the values of hidden fields to the drafts, and write the `Written` defaults. The values come back with the old choice. The test `a_hidden_value_stays_in_the_request` must pass without a change.
  - Setting a field removes the value at its `excludes` path. A `whole_value` option replaces the full section.
  - Hide the enable control for `entry_toggle: false`. Keep a `FieldStore::TokenPrefix` value outside the document, show `(none)` for an empty prefix, and restore the default with `Backspace`.
- [ ] T025 [US1] Save a changed prefix with `save_with_prefix` in `crates/apiman-tui/src/tasks/files.rs` and `crates/apiman-tui/src/app/save.rs` (FR-008). A change of only the prefix also marks the request as modified. Keep the permissions of the two files separate. The comment dialog names the file. A conflict of the collection file shows its path and keeps the edits, as each other error does. Extend `crates/apiman-tui/tests/save.rs`. Depends on T024 and T016.
- [ ] T026 [US1] Add the background tasks for `authorization` and `token_action` to `crates/apiman-tui/src/tasks/engine.rs`, with their effects and messages in `crates/apiman-tui/src/app/action.rs` and `crates/apiman-tui/src/runtime.rs` (R16, FR-044). Add a `TaskKind` for each task in `crates/apiman-tui/src/app/state.rs`, so that an old answer has no effect. `stop_work` cancels a token action. Depends on T020 and T024.
- [ ] T027 [US1] Implement the token section in `crates/apiman-tui/src/app/token.rs` (FR-040, FR-041, FR-044, FR-045). Follow "Token section" in `data-model.md`. Depends on T026 and T012.
  - Keep a copy of the store handle in `AppState`, because the engine thread has the session during a run. Show, copy, and clear then also work during a run.
  - After a run, take the handle of the returned session. If the run ends without its session, call `clear_all` on the old handle, and take the handle of the new session.
  - Calculate the view again after an open, an edit of the authorization, a save, a reload, and a change of the environment.
  - Show the state, the remaining time in minutes, the scope, the presence of a refresh token, and the masked token. A configuration problem replaces the state.
  - The scope is text from the identity provider. Send it through the mask and `crates/apiman-tui/src/text.rs` before it is shown (FR-069).
  - The action `Tick` updates the remaining time. A draw follows only when the text changes.
  - Keep the warnings of `TokenOutcome.warnings` and the step warnings of the group `warning.oauth2.*` in the state, as "Token warnings" in `workspace-ui.md` describes (FR-020, FR-023).
  - Implement get and clear. Show the error of a failed action in the status bar. Add the refused actions of "Operations at the same time" in `workspace-ui.md` to `Work` and `refusal` in `crates/apiman-tui/src/app/state.rs`. `Ctrl+C` cancels a token action.
  - Build the session redactor again after each token call.
- [ ] T028 [US1] Draw the token section in `crates/apiman-tui/src/render/token.rs`, and connect it in `crates/apiman-tui/src/render/editor.rs` ("Authorization tab" of `workspace-ui.md`). Add `HitTarget::TokenButton` to `crates/apiman-tui/src/render/layout.rs`, its clicks to `crates/apiman-tui/src/input/mouse.rs`, the keys `t` and `x` to `crates/apiman-tui/src/input/keys.rs`, and the hints to `crates/apiman-tui/src/render/hints.rs`. On a different tab, these keys have no effect. Draw the token warnings of the selected result in `crates/apiman-tui/src/render/response.rs` (FR-023). Depends on T027.
- [ ] T029 [US1] Show the access token with `F7`, and copy it with `y`, in `crates/apiman-tui/src/app/copy.rs` and `crates/apiman-tui/src/app/token.rs` (FR-042). The rules of feature 004 for masked values apply: a different item or a second press hides the token again. Depends on T028.
- [ ] T030 [US1] Write `crates/apiman-tui/tests/authorization.rs`. Do the four acceptance scenarios of User Story 1 with the keyboard and with the mouse. Test the fields of each grant type, a change of the grant type and back, default values, a cancel of a token call, and each refused action. Test that both token warnings are visible after a token action, a send, and a run (FR-023). Depends on T029 and T025.

**Checkpoint**: User Story 1 works for requests. `cargo test --workspace` passes. Do not use real credentials before
Phase 4 is complete.

---

## Phase 4: User Story 5 - Keep Secrets and Tokens Safe Everywhere (Priority: P1) 🎯 MVP

**Goal**: No file, log, report, or default screen contains an OAuth 2.0 secret. Phases 2 and 3 already mask each value
before its first use. This phase adds the remaining rules and the proof.

**Independent Test**: Use known test values for each secret and token. Save, send, and run with them. Then search all
files, logs, reports, and screens for these values.

- [ ] T031 [P] [US5] Extend `CollectionRunner::redactor` and the step secrets in `crates/apiman-engine/src/runner.rs` (R19, FR-064 to FR-066). Add all values of `TokenStore.secrets`, the secrets of an inherited configuration, and the token header name. Add also the secret extra parameters and the parameters with a value from a secret variable. Depends on T020.
- [ ] T032 [P] [US5] Apply the literal-secret rule to lists with `credential_names: true` in `crates/apiman-tui/src/app/save.rs`. Use `is_secret_parameter` (FR-068). A harmless name with a literal value stays visible and is saved. Mask the value of a secret parameter in `crates/apiman-tui/src/render/editor.rs` and in `crates/apiman-tui/src/app/copy.rs`. Depends on T029.
- [ ] T033 [P] [US5] Find the literal values of the new secret fields and of secret parameters in `crates/apiman-tui/src/app/secrets.rs`. The Git panel then masks them also for items that are not open. Take the names from the descriptors. Depends on T029.
- [ ] T034 [P] [US5] In `crates/apiman-tui/src/runtime.rs`, log only the action and the error key of a token call (FR-070). Log no address, no provider text, and no response data. Depends on T029.
- [ ] T035 [P] [US5] Extend `crates/apiman-engine/tests/redaction.rs`. Each value of FR-064 and its encoded forms are absent from events, errors, captures, and both report formats. Use a server that sends the credentials and the token back. Depends on T031.
- [ ] T036 [P] [US5] Extend `crates/apiman-proto-http/tests/redaction.rs`. An identity provider error that contains a credential or an unknown `access_token` value is masked. An error with a request address masks the query token. Depends on T031.
- [ ] T037 [P] [US5] Extend `crates/apiman-cli/tests/redaction.rs`. Run a Client Credentials collection with each reporter and with `--output`. Search both streams, the report file, and the temporary directory for each known value (SC-008). Depends on T031.
- [ ] T038 [US5] Extend `crates/apiman-tui/tests/safety.rs` (SC-008, SC-009, FR-067, FR-069). Depends on T031, T032, T033, and T034.
  - Get a token, save, send, and run. Search the collection directory, the log file, the cache directory, and each screen for each known value.
  - Give hostile provider text with control characters and escape sequences in the error, the description, and the `scope` of a token. The screen contains none of them.
  - A literal client secret, a literal password, and a literal secret parameter stop the save and keep the file unchanged.

**Checkpoint**: The two P1 stories are complete. This is the MVP.

---

## Phase 5: User Story 3 - Reuse and Refresh Tokens Automatically Across Requests (Priority: P2)

**Goal**: A configuration on a folder or a collection supplies one token to all requests that inherit it. The
application refreshes the token automatically.

**Independent Test**: Put the configuration on a collection with three requests that inherit it. Send all requests and
count the token calls. Then let the token expire and send one request again.

### Files and Engine

- [ ] T039 [P] [US3] Implement `DefaultsDocument` in `crates/apiman-core/src/collection/defaults.rs`, and add `Collection::open_defaults` to `crates/apiman-core/src/collection/mod.rs` with the signatures of `core-auth.md` (R15, FR-001). Follow `DefaultsDocument.owner`, `DefaultsDocument.tree`, `DefaultsDocument.saved_tree`, and `DefaultsDocument.fingerprint` in `data-model.md`, and the rules for a missing file there. Extend `Collection::save_with_prefix` to this type. A save of the collection settings with a prefix writes `opencollection.yml` one time. Depends on T015.
- [ ] T040 [US3] Write `crates/apiman-core/tests/defaults.rs`. Test schema validity, comments, a conflict, missing files, and unknown keys in `extensions`. Depends on T039.
- [ ] T041 [P] [US3] Add the refresh call to `crates/apiman-engine/src/oauth2/call.rs`. Complete the token decision in `crates/apiman-engine/src/oauth2/mod.rs` with the tables "Token decision for one request" and "Result of a token call" in `data-model.md` (FR-035, FR-036, FR-038). Add `TokenAction::Refresh` to `crates/apiman-engine/src/runner.rs`. Without a refresh token, it gives `error.oauth2.no_refresh_token`. Depends on T031.
- [ ] T042 [US3] Add `AuthItem::Folder` and `AuthItem::Collection` to `crates/apiman-engine/src/runner.rs`, and set `AuthView.inherited_from` (FR-002, FR-011). The unsaved content of the open document applies. Depends on T041 and T039.
- [ ] T043 [US3] Extend `crates/apiman-engine/tests/oauth2.rs` with the paused clock. Depends on T042.
  - A run of 100 requests that inherit one configuration makes one token call (SC-005). Concurrent callers of one key also make one call.
  - An expired token with a refresh token always succeeds (SC-006). Test a new refresh token, no new refresh token, and a rejected refresh token.
  - A token that expires in less than 10 seconds serves the request that got it (R9).
  - A different resolved configuration, cache identifier, or environment uses a different token (FR-031, FR-032).
  - A clear action removes both tokens. A 401 response changes nothing and makes no token call (FR-080).

### Settings of Folders and Collections

- [ ] T044 [P] [US3] Return the tab `auth` from `defaults_tabs` in `crates/apiman-proto-http/src/ui.rs`. Depends on T023.
- [ ] T045 [US3] Change `crates/apiman-tui/src/app/editor.rs`, `edits.rs`, `save.rs`, and `copy.rs` in the same directory, so that the open item can have a `RequestDocument` or a `DefaultsDocument`. This task adds no function for the user. All tests pass without a change of an expected result. Commit it separately. Depends on T038 and T039.
- [ ] T046 [US3] Open and save the settings of a folder and of the collection (R15, FR-001, FR-009, FR-068). Follow "Settings of a folder or a collection" in `workspace-ui.md`. Depends on T045 and T044.
  - Add the keys `e` and `E` to `crates/apiman-tui/src/input/keys.rs` and the hints to `crates/apiman-tui/src/render/hints.rs`.
  - Add the open job and the save job to `crates/apiman-tui/src/tasks/files.rs`. Scan the collection again after a save.
  - Show the name of the item as the title in `crates/apiman-tui/src/render/mod.rs`. The collection does not offer `inherit`.
  - Discard, the prompt for unsaved edits, the conflict dialog, the check for literal secrets, and the prefix work as for a request. `F5` shows a notice.
- [ ] T047 [US3] In `crates/apiman-tui/src/app/token.rs` and `crates/apiman-tui/src/render/token.rs`, show the parent that supplies the configuration, and permit the token actions on folders and collections (FR-011, FR-040). Depends on T046 and T042.
- [ ] T048 [US3] Add the key `r`, the button, and the hint for the refresh to the files of T028 (FR-040). Record `token_attached` in the observer in `crates/apiman-tui/src/tasks/engine.rs` and in `crates/apiman-tui/src/app/responses.rs`. Show `tui.notice.token_rejected` after a 401 response in `crates/apiman-tui/src/render/response.rs` (FR-080). Depends on T047.
- [ ] T049 [US3] Extend `crates/apiman-tui/tests/authorization.rs`. Do the independent test of this story and its four acceptance scenarios. Test also a change of the environment, a different collection, an exit, and the 401 hint (FR-039). Test a literal secret on a folder and on the collection, and a custom prefix without a collection file (FR-008). Depends on T048.

**Checkpoint**: One configuration on a collection serves all its requests, and an expired token needs no user action.

---

## Phase 6: User Story 4 - Run OAuth 2.0 Collections Headlessly in Automated Tests (Priority: P2)

**Goal**: The run command gets tokens without a prompt. A failed token call fails each affected
request with exit code 1.

**Independent Test**: Run a collection without a terminal against a mock identity provider and a mock API. Use a private
certificate authority and a proxy. Examine the token calls, the requests, and the exit code.

- [ ] T050 [US4] Add `RunOptions.always_fetch_tokens` to `crates/apiman-engine/src/options.rs`, and give it priority over `auto_fetch` in `crates/apiman-engine/src/oauth2/mod.rs` (FR-057). Set it to `true` only in `crates/apiman-cli/src/run.rs`. Depends on T041.
- [ ] T051 [US4] Keep the first error of each `TokenKey` for one run in `crates/apiman-engine/src/runner.rs` (R10, FR-061, FR-062). A later step with the same key gets the same error and makes no call. Add the warning `warning.oauth2.token_call_failed` to the step. A new run starts with an empty map, and `stop_on_failure` applies. Extend `crates/apiman-engine/tests/oauth2.rs`, also for a folder run and for requests with a different configuration. Depends on T050.
- [ ] T052 [US4] Write `crates/apiman-cli/tests/oauth2.rs`, and add it to `crates/apiman-cli/Cargo.toml` with the required feature `http` (FR-057 to FR-063). Add the mock identity provider to `crates/apiman-cli/tests/support/mod.rs`. Depends on T051.
  - Client Credentials and Password Credentials on a collection make one token call, also with automatic fetch off.
  - The system proxy and the flags `--cacert`, `--insecure`, `--no-proxy`, `--timeout`, `--client-cert`, and `--client-key` apply to the token call (FR-018). The flag `--max-redirects` has no effect on it.
  - Authorization Code fails in less than 1 second with exit code 1, and the error names the grant type (SC-007). Mark this test with `#[ignore]`, and add a test without a time limit. The command opens no port and reads no input.
  - A failed token call gives exit code 1, one error for each affected step, and a report that is valid against the schema of feature 001. A token call is not a step.
  - The stop-on-failure option ends the run after the first affected step.

**Checkpoint**: The headless preset passes all tests of this story. The JSON report schema did not change.

---

## Phase 7: User Story 2 - Sign In With Authorization Code and PKCE Locally or Over SSH (Priority: P2)

**Goal**: A user signs in with the browser, or with a pasted callback address in a remote session.

**Independent Test**: Use a local mock identity provider. Complete one sign-in with the automatic callback and one with
a pasted callback address. Then send a callback with a wrong state value.

### Core and Engine

- [ ] T053 [P] [US2] Implement `random_text` and `challenge` in `crates/apiman-core/src/auth/pkce.rs` (R4, FR-051, FR-053). Add `getrandom` 0.4, `sha2` 0.11 without default features, and `base64` to `Cargo.toml` and `crates/apiman-core/Cargo.toml`. Update the list in `crates/apiman-core/tests/boundaries.rs`. Test the example of RFC 7636, Appendix B. Depends on T003.
- [ ] T054 [P] [US2] Implement `DEFAULT_CALLBACK`, `parse_address`, `read_request`, and `page` in `crates/apiman-core/src/auth/callback.rs` with the section "Callback" of `token-calls.md` (R12, FR-049, FR-055). `parse_address` gives `Local` only for the three loopback hosts of R12. `page` escapes its text and contains no part of the request. Test incomplete, long, and damaged requests. Depends on T004 and T003.
- [ ] T055 [US2] Implement `OAuth2InteractiveAuthorizer`, `NonInteractiveAuthorizer`, `SignInRequest`, and `AuthorizationCode` in `crates/apiman-engine/src/oauth2/sign_in.rs` (R11, FR-048, FR-050 to FR-053). Depends on T053, T054, and T051.
  - Follow `SignInRequest.address`, `SignInRequest.callback`, `SignInRequest.state`, and `SignInRequest.verifier` in `data-model.md`.
  - Create the address with "Sign-in address" in `token-calls.md`. Accept only addresses that start with `http://` or `https://`.
  - Only `accept_callback` and `accept_pasted` create a code. Each callback address with a missing or different state value gives `error.oauth2.state_mismatch`. A pasted code without an address is accepted.
- [ ] T056 [US2] Add the code exchange to `crates/apiman-engine/src/oauth2/call.rs`, and add `CollectionRunner::with_authorizer` to `crates/apiman-engine/src/runner.rs`. Use the same `redirect_uri` text as in the sign-in address. Add the verifier and the code to the mask before their first use. The state value is not a secret, and the dialog must show it (FR-047). A failed or cancelled sign-in goes into the error map of T051. Get the code again after a rejected refresh. Depends on T055.
- [ ] T057 [P] [US2] Extend `crates/apiman-engine/tests/oauth2.rs` with a scripted authorizer. Test the default authorizer, and a wrong state value with zero token calls (SC-004). Test a fixed state value, the method `plain`, no PKCE, a cancel, and no second sign-in in one run (FR-061). Depends on T056.
- [ ] T058 [P] [US2] Extend `crates/apiman-proto-http/tests/oauth2.rs` with an Authorization Code flow. The mock checks the PKCE challenge, the `redirect_uri`, and the client credentials (SC-002). Depends on T056.

### Workspace

- [ ] T059 [P] [US2] Implement the browser start as a trait and its system version in `crates/apiman-tui/src/browser.rs` with the table of R13 (FR-046, FR-048). Give the address as one argument and never use a shell. The program gets no standard streams, and a blocking task waits for its end. Test the selection as a pure function of the system and the environment. Depends on T002.
- [ ] T060 [US2] Implement the authorizer and the callback listener in `crates/apiman-tui/src/tasks/sign_in.rs` (R12, FR-049, FR-054, FR-056). Add the Tokio features `net` and `io-util` to `crates/apiman-tui/Cargo.toml`. Depends on T056 and T059.
  - Bind only loopback addresses. For `localhost`, bind both addresses, and continue if one succeeds.
  - Give each connection its own task with the limits of R12. Answer with the bytes of `callback::page`.
  - A wrong state value shows an error, and the wait continues. A port in use or an external address permits only the paste.
  - Close the port after the correct callback, a cancel, an error of the identity provider, or 5 minutes. Permit one active sign-in.
- [ ] T061 [US2] Implement the state of the dialog in `crates/apiman-tui/src/app/sign_in.rs`, and add its overlay to `crates/apiman-tui/src/app/state.rs` and its actions to `crates/apiman-tui/src/app/update.rs` (FR-044, FR-047, FR-050). Depends on T060.
  - Follow `SignInAttempt.address`, `SignInAttempt.listening`, `SignInAttempt.input`, `SignInAttempt.error`, `SignInAttempt.answers`, and `SignInAttempt.cancel` in `data-model.md`, and the state transitions there.
  - Show the address through the mask, which covers only the secrets of FR-064. Copy the full address with the clipboard mode of feature 004, also over SSH (R19).
  - Reject an incorrect paste in the dialog, and keep it open. `Esc` cancels only the sign-in.
- [ ] T062 [US2] Draw the dialog in `crates/apiman-tui/src/render/sign_in.rs` with "Sign-in dialog" in `workspace-ui.md`. Add the keys `F3`, `Enter`, `Esc`, `Up`, and `Down` to `crates/apiman-tui/src/input/keys.rs`, the buttons to `crates/apiman-tui/src/input/mouse.rs`, and the texts `tui.sign_in.*`. The pasted text is masked. Depends on T061.
- [ ] T063 [US2] Give the authorizer to each send, run, and token action in `crates/apiman-tui/src/tasks/engine.rs` and `crates/apiman-tui/src/runtime.rs` (FR-045). `stop_work` cancels an active sign-in and waits until the port is closed. `Ctrl+C` also cancels the run. Depends on T062.
- [ ] T064 [US2] Write `crates/apiman-tui/tests/sign_in.rs` with a fake browser and a mock client on the loopback interface (SC-003, SC-004, FR-054). Depends on T063.
  - Do the four acceptance scenarios of User Story 2. Do the automatic callback with `127.0.0.1`, `::1`, and `localhost`.
  - Test a silent connection, an unrelated request, a wrong state value, a port in use, an external address, a denied access, and the time limit.
  - After each end of a sign-in, a new bind of the port succeeds.
- [ ] T065 [US2] Extend `crates/apiman-tui/tests/safety.rs` with the authorization code, the PKCE verifier, the pasted address, and a hostile reason for a denied access. The browser page contains no part of the request (SC-008, SC-009, FR-055). Depends on T064.

**Checkpoint**: All three grant types work in the workspace (SC-002). The headless build contains no listener.

---

## Phase 8: User Story 6 - Monitor Live Memory Use in the Status Bar (Priority: P3)

**Goal**: The status bar shows the memory use in megabytes, and `F1 Help` stays visible in each window width.

**Independent Test**: Open the workspace and compare the indicator with the value of the operating system. Load a large
response, and then make the window narrow.

This story needs only T012. It can start after Phase 2.

- [ ] T066 [US6] Implement the memory reader as a trait and its system version in `crates/apiman-tui/src/memory.rs` (R17, FR-071, FR-078). Parse `VmRSS` on Linux. Add `memory-stats` 1.2 to `Cargo.toml` and to `crates/apiman-tui/Cargo.toml` only for macOS and Windows. Update the list in `crates/apiman-tui/tests/boundaries.rs` for these systems. Add `memory-stats` to the rejected crates of the headless presets in `crates/apiman-cli/tests/boundaries.rs`. Depends on T012.
- [ ] T067 [US6] Add the indicator to `crates/apiman-tui/src/memory.rs`, `crates/apiman-tui/src/app/state.rs`, and the timer in `crates/apiman-tui/src/runtime.rs` (FR-073 to FR-075). Follow `MemoryIndicator.megabytes`, `MemoryIndicator.full`, and `MemoryIndicator.short` in `data-model.md`. Read the value one time at the start. Put the reader in `LoopContext`. The tests in `crates/apiman-tui/tests/support/mod.rs` use a reader without a value, so that their screens do not change. Depends on T066.
- [ ] T068 [US6] Draw the indicator at the right end of the row in `crates/apiman-tui/src/render/status_bar.rs` with the sequence "Status bar" of `workspace-ui.md` (R18, FR-072, FR-076, FR-077). Write borrowed text directly into the buffer. The message gets the remaining columns. Add no click target. Depends on T067.
- [ ] T069 [US6] Change the small window in `crates/apiman-tui/src/render/mod.rs` and `crates/apiman-tui/src/render/hints.rs` (FR-081). Below 60 columns or 16 rows, show `F1 Help` and the indicator in the two last rows, below the resize message. This rule needs 3 or more rows. The help overlay opens also at this size. Update `a_small_screen_shows_only_the_resize_message` in the same file and `a_screen_below_60_columns_shows_only_the_resize_message` in `crates/apiman-tui/tests/layout.rs`. Depends on T068.
- [ ] T070 [US6] Write `crates/apiman-tui/tests/memory.rs`, and extend `crates/apiman-tui/tests/frames.rs`. Depends on T069.
  - In each width from 20 to 200 columns, `F1 Help` is visible, a click on it opens the help, and the indicator is complete or absent (SC-012). Test also the TLS warning, a long message, and no color.
  - The same number causes zero draws, and a different number causes one draw in less than 3 seconds (SC-011, SC-013). Use the paused clock and a scripted reader.
  - The draw of the indicator allocates no memory. Use `allocations` of `crates/apiman-tui/tests/support/mod.rs`.
  - The system reader gives a value on Linux, macOS, and Windows. On Linux, it differs by at most 5 percent from `/proc/self/smaps_rollup`.

**Checkpoint**: The indicator works without an OAuth 2.0 configuration.

---

## Phase 9: Polish & Cross-Cutting Concerns

**Purpose**: Prove the languages, the time limits, and the release conditions of the full feature.

- [ ] T071 [P] Add the authorization tab of each grant type, the settings of a folder, the token section, and the sign-in dialog to `crates/apiman-tui/tests/support/places.rs`. `crates/apiman-tui/tests/i18n.rs` then examines them in three languages. Correct each text that does not fit (FR-079). Depends on T065 and T070.
- [ ] T072 [P] Extend `crates/apiman-tui/tests/keyboard.rs` and `crates/apiman-tui/tests/mouse.rs`, so that the lists of actions include each new action (FR-009). Depends on T065.
- [ ] T073 [P] Add tests with `#[ignore]` to `crates/apiman-tui/tests/frames.rs`. A key and a click show their effect in less than 100 milliseconds during a token call, a sign-in, and a memory measurement (SC-010). Depends on T065 and T070.
- [ ] T074 [P] Update `README.md` (plan, "Risks"). Describe the three grant types, the settings keys `e` and `E`, the token actions, the sign-in over SSH, and the default callback address. Describe the headless rules, the custom prefix and its limit after a rename with a different tool, and the memory indicator. Correct the text about the smallest window size. Depends on T065.
- [ ] T075 Run all commands in "Quality checks" and "Builds and boundaries" of `specs/006-oauth2-memory-indicator/quickstart.md`, also with the Rust 1.88 toolchain. Run `scripts/check-license.sh` for the new crates, and compare the results with SC-014. Depends on T071, T072, T073, and T074.
- [ ] T076 **Maintainer**: Do "Headless run" and "Manual scenarios" of `specs/006-oauth2-memory-indicator/quickstart.md` on Linux with an account at an identity provider (SC-001). Record each difference as a new task in `specs/006-oauth2-memory-indicator/tasks.md`. Depends on T075.
- [ ] T077 **Maintainer**: Do the sign-in scenario and the memory scenario of `specs/006-oauth2-memory-indicator/quickstart.md` on macOS and Windows before the release (SC-011, and "Risks" in the plan). Depends on T075.

---

## Dependencies & Execution Order

### Phase Dependencies

```text
Phase 1 --> Phase 2 --> Phase 3 US1 --> Phase 4 US5 --> Phase 5 US3 --> Phase 6 US4 --> Phase 7 US2 --+
                |                                                                                     |
                +--> Phase 8 US6 ---------------------------------------------------------------------+--> Phase 9
```

### User Story Dependencies

- **US1 (P1)**: It needs Phase 2. It supplies the token engine, the editor fields, and the token section.
- **US5 (P1)**: It needs US1, because its tests need a real token. Its basic masks are part of Phases 2 and 3.
- **US3 (P2)**: It needs US1 and US5. The settings of folders and collections must have the literal-secret rule.
- **US4 (P2)**: It needs T041 of US3. It does not need the workspace tasks T045 to T049.
- **US2 (P2)**: It needs the token section of US1 and the error map T051 of US4. T053, T054, and T059 can start earlier.
- **US6 (P3)**: It needs only T012. It has no relation to OAuth 2.0.

### Within Each User Story

- Do the tasks in ID order. A `Depends on` note gives the exact prerequisites.
- T003, T006, T007, T010, and T011 are the longest chain in Phase 2.
- T014, T017, T019, T020, T026, T027, T028, T029, and T030 are the longest chain in US1.
- T039, T045, T046, T047, T048, and T049 are the longest chain in US3.
- T055, T056, T060, T061, T062, T063, T064, and T065 are the longest chain in US2.

### Parallel Opportunities

- Phase 2: T004 and T005 with T003. T008 can run with T006. T012 can run at any time.
- US1: T014, T015, and T023. T024 can run with the engine tasks. Then T021 and T022.
- US5: T031, T032, T033, and T034. Then T035, T036, and T037.
- US3: T039, T041, and T044
- US4: This story has no parallel group. The full story can run in parallel with T045 to T049.
- US2: T053, T054, and T059. Then T057 and T058.
- US6: The full story can run in parallel with Phases 3 to 7.
- Phase 9: T071, T072, T073, and T074
- Some parallel tasks also change the catalogs, the key table, `Cargo.toml`, `Cargo.lock`, `runtime.rs`, or `state.rs`.
  Merge these small changes one at a time.

---

## Parallel Examples

```bash
# Phase 2, after T002
Task: "T003 Add AuthError and the error keys"
Task: "T004 Implement crates/apiman-core/src/auth/address.rs"
Task: "T005 Extend crates/apiman-core/src/redact.rs"
Task: "T012 Add the 2-second timer to crates/apiman-tui/src/runtime.rs"

# User Story 1, after Phase 2
Task: "T014 Create the token request in crates/apiman-engine/src/oauth2/call.rs"
Task: "T015 Implement crates/apiman-core/src/collection/prefixes.rs"
Task: "T023 Add the fields to crates/apiman-proto-http/src/ui.rs"

# User Story 5, after T031
Task: "T035 Extend crates/apiman-engine/tests/redaction.rs"
Task: "T036 Extend crates/apiman-proto-http/tests/redaction.rs"
Task: "T037 Extend crates/apiman-cli/tests/redaction.rs"

# User Story 3, after User Story 5
Task: "T039 Implement crates/apiman-core/src/collection/defaults.rs"
Task: "T041 Add the refresh call to crates/apiman-engine/src/oauth2/call.rs"
Task: "T044 Return the tab from defaults_tabs in crates/apiman-proto-http/src/ui.rs"

# User Story 2
Task: "T053 Implement crates/apiman-core/src/auth/pkce.rs"
Task: "T054 Implement crates/apiman-core/src/auth/callback.rs"
Task: "T059 Implement crates/apiman-tui/src/browser.rs"
```

User Stories 4 and 6 have no parallel group inside the story.

---

## Implementation Strategy

### MVP First

1. Complete Phases 1 and 2. The program has no new visible behavior.
2. Complete Phase 3. Users can get a token for a request and send it (US1).
3. Complete Phase 4. The masks and the literal-secret rules are complete and proved (US5).
4. Stop and run the independent test of both stories. These two P1 stories are the MVP.

Do not release US1 without US5, because users would put real credentials into the feature.

### Incremental Delivery

1. Add US3 for one token for a full collection and for the automatic refresh.
2. Add US4 for the pipelines.
3. Add US2 for the sign-in with the browser.
4. Add US6 for the memory indicator. It can also come earlier.
5. Complete Phase 9 before the merge.

### Parallel Team Strategy

After Phase 2, a second developer can complete US6. The same developer can then do T053, T054, and
T059, because these files need no token engine.
