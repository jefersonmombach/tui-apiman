---

description: "Task list for the HTTP protocol crate"
---

# Tasks: HTTP Protocol Crate

**Input**: Design documents from `/specs/002-proto-http/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/](./contracts/)

**Tests**: The specification requires automated tests (FR-060, SC-003 to SC-016). This list contains them.

**Organization**: Each user story has one phase. Each phase ends with a checkpoint.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: The task can run in parallel with adjacent `[P]` tasks. It changes different files.
- **[Story]**: The user story of the task, for example `[US1]`.
- The text `data-model.md` identifies [data-model.md](./data-model.md). It is the source for field rules.
- The text `R1` to `R14` identifies a decision in [research.md](./research.md).
- The text "the crate" identifies `crates/apiman-proto-http`.

## Rules for Every Task

- Section XI of the constitution applies to each task. Run these commands before you complete a task (FR-008, SC-001,
  SC-002, SC-003, SC-014):
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- A task that adds code also adds unit tests in the same source file.
- An integration test task comes after the code that it tests. A commit with failing tests would break section XI.
- If a later task uses an internal item first, mark the item with `#[cfg_attr(not(test), expect(dead_code))]`. The later
  task removes the mark. A plain `#[expect(dead_code)]` fails `clippy --all-targets`, because the unit tests use the item.
- Add each dependency in the task that uses it first. Put the version in `[workspace.dependencies]` and only the
  features of the plan in the crate (FR-002, FR-006). Then run `cargo +1.88 check --workspace --all-targets --locked`.
- Write all text in English (FR-007). Put user-facing text only in `crates/apiman-core/i18n/en.yml`.
- Do not change `crates/apiman-core/src` or `crates/apiman-engine/src`.
- Do not call `tokio::spawn` in `crates/apiman-proto-http/src` (R2).
- Do not write to stdout or stderr, and do not send telemetry data (FR-057, FR-058).
- Bind each test server to the loopback interface and port 0. Use no other network.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Create the crate and its module files.

- [X] T001 Add `crates/apiman-proto-http` to `members` in `Cargo.toml`, and add `apiman-proto-http` to `[workspace.dependencies]`. Create `crates/apiman-proto-http/Cargo.toml` with the shared package fields, the workspace lints, and the `apiman-core` dependency. Commit the changed `Cargo.lock` (FR-001, FR-002).
- [X] T002 Declare all modules from the plan tree as private modules in `crates/apiman-proto-http/src/lib.rs`. Create each module file with one module comment. Depends on T001.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Add the error keys that all modules use.

- [X] T003 [P] Implement the error constructors in `crates/apiman-proto-http/src/error.rs`. Add one function for each key in `contracts/error-keys.md`, with exactly the arguments of that table. Add the public constant `HTTP_ERROR_KEYS`. No function accepts a library error, a full URL, or a header value (FR-053 to FR-056, R13). Export the constant from `src/lib.rs`.
- [X] T004 [P] Write the English text for each `error.http.*` key and each `ui.http.*` key in `crates/apiman-core/i18n/en.yml`. Use the keys in `contracts/error-keys.md` and `contracts/http-api.md`. Use only the arguments of those contracts as `{name}` texts (FR-059).

**Checkpoint**: The crate compiles. The existing catalog tests of `apiman-core` pass.

---

## Phase 3: User Story 1 - Build HTTP Support in Isolation (Priority: P1) 🎯 MVP

**Goal**: The crate builds alone, tests protect its boundaries, and the UI descriptor is complete.

**Independent Test**: Run `cargo test -p apiman-proto-http --test boundaries --test i18n`. Examine
`cargo tree -p apiman-proto-http --edges normal`.

### Implementation for User Story 1

- [X] T005 [P] [US1] Implement `HttpUiDescriptor` in `crates/apiman-proto-http/src/ui.rs` with the tabs, fields, and editor hints of `contracts/http-api.md`. Use exactly the field names of that contract. Add the public constant `HTTP_UI_KEYS`. A unit test compares the constant with the keys of the descriptor. Export both items from `src/lib.rs` (FR-011, FR-012, FR-013).
- [X] T006 [P] [US1] Write `crates/apiman-proto-http/tests/boundaries.rs` with the method of `crates/apiman-engine/tests/boundaries.rs`. Reject direct dependencies that are not in the plan table. Reject `openssl`, `openssl-sys`, `native-tls`, TUI crates, `apiman-engine`, and other `apiman-proto-*` crates in the full tree. Permit `openssl-probe`. Reject the Tokio features `full`, `process`, `rt-multi-thread`, and `signal` (FR-002 to FR-006, SC-004).
- [X] T007 [US1] Write `crates/apiman-proto-http/tests/i18n.rs`. Confirm that `I18nCatalog::english()` contains each key of `HTTP_ERROR_KEYS` and `HTTP_UI_KEYS`. Confirm that each `error.http.*` and `ui.http.*` key of `en.yml` is in one of these lists (FR-060). Depends on T003, T004, and T005.

**Checkpoint**: User Story 1 is complete. The crate builds alone and has no forbidden dependency.

---

## Phase 4: User Story 2 - Run HTTP Methods and Payloads (Priority: P1)

**Goal**: `HttpExecutor` sends each method, body type, and supported authentication type over plain HTTP.

**Independent Test**: Run `cargo test -p apiman-proto-http --test requests --test auth --test files`.

### Request checks

- [X] T008 [P] [US2] Implement the URL sequence of `contracts/http-payload.md` in `crates/apiman-proto-http/src/target.rs` (R8). Follow `HttpRequest.url` in `data-model.md`. Match each URL pair with only one enabled entry. Add a function that compares two origins (FR-017, FR-018, FR-064, FR-065, FR-075, FR-092, FR-093).
- [X] T009 [P] [US2] Implement `basic`, `bearer`, and `apikey` in `crates/apiman-proto-http/src/auth.rs` with the "Authentication" table of `contracts/http-payload.md`. Return a header or a query pair. Mark the header value as sensitive for `hyper`. Use the default and the errors of that section for `placement` and `key`. Reject each other type (FR-061, FR-062, FR-083 to FR-086).
- [X] T010 [P] [US2] Implement the file access in `crates/apiman-proto-http/src/files.rs` with the "File paths" table of `contracts/http-payload.md` (R9). Follow `HttpExecutor.permitted_paths` in `data-model.md`. With a collection, use `PathAccess::check` of `apiman-core`. Without a collection, accept only the permitted paths, because `PathAccess::check` always permits its root. Accept only regular files. Check the file type first, because an open call on a named pipe can block. Then open the file one time, so that an unreadable file gives an error before the connect step. Return the resolved path and the size as `UploadFile` (FR-028, FR-069, FR-070).
- [X] T011 [US2] Implement `BodyPlan` in `crates/apiman-proto-http/src/body.rs` with all variants and lengths of `BodyPlan` in `data-model.md`. Read the body types of `contracts/http-payload.md`, with the variant selection and the default content types (FR-022 to FR-026, FR-063, FR-066 to FR-068). Depends on T010.
  - Escape quotes and line breaks in multipart names and file names.
  - Follow the boundary rules in R10. Create the boundary from random bytes without a new dependency, for example with `std::hash::RandomState`.
- [X] T012 [US2] Add the upload stream to `crates/apiman-proto-http/src/body.rs`. It reads files with `tokio::fs` in 64 KiB chunks and sends exactly the planned length. A smaller file gives `error.http.upload_changed`. A plan can create many streams (FR-027, FR-067, R10). Depends on T011.
- [X] T013 [US2] Implement `HttpRequest` and `RequestHeader` in `crates/apiman-proto-http/src/payload.rs`. Follow `HttpRequest.method`, `HttpRequest.headers`, `HttpRequest.body`, and the origin rule of `RequestHeader` in `data-model.md`. Do steps 1 to 5 of the "Header rules" in `contracts/http-payload.md`. Report an invalid header name only with its position (FR-015, FR-016, FR-019, FR-023, FR-063, FR-066, FR-080, FR-087, FR-090, FR-091, FR-094). Write a manual `Debug` that hides the URL, header values, and body. Depends on T008, T009, and T011.

### Connection and executor

- [X] T014 [P] [US2] Implement the DNS and TCP steps in `crates/apiman-proto-http/src/connect.rs` with the connector of `hyper-util`. Use a resolver with its own error type. A DNS failure and a connect failure then give different keys (FR-053, FR-054, R1). Make the resolver replaceable inside the crate. A unit test uses a resolver that always fails, and confirms `error.http.dns` and its arguments. No test does a real DNS lookup.
- [X] T015 [P] [US2] Implement `IdleConnection` and the pool in `crates/apiman-proto-http/src/pool.rs` (R2). Follow `HttpExecutor.pool`, `Route.origin`, and the "One connection" transitions in `data-model.md`. The caller future drives the `hyper` connection during the request and the response body. Before reuse, poll the connection one time and discard it if it is not ready. Repeat a request one time only when `hyper` did not start to write it (FR-037, FR-052).
- [X] T016 [US2] Implement `HttpExecutor` in `crates/apiman-proto-http/src/executor.rs` with the constructors of `contracts/http-api.md`. Reject another `ProtocolKind`. Do all request checks before the connect step. Do step 7 of the "Header rules" in `contracts/http-payload.md`. Reject an `https` URL with `error.http.tls` until T028 adds TLS, so that no HTTPS request goes out as plain text. Write each response frame to `ResponseBodyWriter` with the RAM limit and the temporary directory of the context. Return a 3xx response without a redirect. Export the type from `src/lib.rs` (FR-009, FR-010, FR-014, FR-020, FR-021, FR-029, FR-030, FR-033, FR-036, R12). Depends on T013, T014, and T015.

### Tests for User Story 2

- [X] T017 [US2] Write the mock server in `crates/apiman-proto-http/tests/support/mod.rs` with `hyper` server features (R14). It records the method, target, headers, and body of each request. It counts connections. It returns scripted responses. Add a raw TCP mode for damaged, slow, and partial responses. Add a helper that creates a `RequestModel` from YAML text. Depends on T016.
- [X] T018 [P] [US2] Write `crates/apiman-proto-http/tests/requests.rs` (SC-005, SC-006, SC-016). Depends on T017. Test these items:
  - The seven standard methods, one custom method, and an invalid method
  - Each body type, each default content type, the caller content type, and the variant selection
  - A streamed multipart file, an empty file, and disabled entries
  - Query parameters, path parameters, and duplicate query pairs
  - URLs without a scheme, with `ftp://`, and with credentials
  - Path parameters with the values `.` and `..`
  - A closed loopback port, which gives `error.http.connect`
  - The `Host` header, and the removal of caller `Content-Length`, `Transfer-Encoding`, and `Proxy-Authorization` headers
  - The default `User-Agent` header, the caller value, and no other added headers
  - One connection for sequential requests, and a new connection after the server closes it
  - A response that arrives before the upload ends
- [X] T019 [P] [US2] Write `crates/apiman-proto-http/tests/auth.rs`. Test the three types, empty fields, and the replacement of a caller header. Test both `apikey` locations, the default location, and an invalid `placement`. Confirm that an unsupported type and an empty token send no request (SC-015). Depends on T017.
- [X] T020 [P] [US2] Write `crates/apiman-proto-http/tests/files.rs`. Test paths with `..`, links, permitted paths, a missing file, an unreadable file, and a directory. Do the unreadable file test only on Unix. Skip it if the current user can still open the file, for example as root. Test a request without a collection, also for a file in the current directory. Confirm that each error sends no request (SC-013). Depends on T017.

**Checkpoint**: User Story 2 is complete. The executor sends all payload types over plain HTTP.

---

## Phase 5: User Story 3 - Stream Large Responses With Bounded RAM (Priority: P2)

**Goal**: Large responses go to disk. A timeout or a dropped future releases all resources.

**Independent Test**: Run `cargo test -p apiman-proto-http --test responses --test cancel`.

### Implementation for User Story 3

- [X] T021 [US3] Add the deadline to `crates/apiman-proto-http/src/executor.rs`. Follow `HttpRequest.timeout` in `data-model.md`. One deadline covers all steps of the "One request" list in `data-model.md`. Map an error during the response body to `error.http.transport` (FR-031, FR-049, FR-053, FR-082).

### Tests for User Story 3

- [X] T022 [P] [US3] Write `crates/apiman-proto-http/tests/responses.rs` (SC-007). Depends on T021. Test these items:
  - Bodies of 1 byte below, equal to, and 1 byte above the RAM limit (FR-032)
  - A chunked response without `Content-Length`, with the exact byte count (FR-035)
  - HEAD, 204, and 304 responses with zero bytes and no temporary file (FR-034)
  - Repeated `Set-Cookie` headers, lowercase names, binary bytes, and a `gzip` body without decompression
  - A server that disconnects during the body, with an empty temporary directory after the error
  - The deletion of the temporary file after a drop of `ResponseBody`
- [X] T023 [P] [US3] Write `crates/apiman-proto-http/tests/cancel.rs`. Depends on T021. Test a slow response head, a slow body, and a connect timeout. Drop the future during a download and during an upload to a server that does not read. Confirm that the server sees a closed socket and that the temporary directory is empty (FR-037, FR-049, R2). Keep each wait below 2 seconds.

**Checkpoint**: User Story 3 is complete. No test leaves a socket or a temporary file.

---

## Phase 6: User Story 4 - Apply Corporate TLS, mTLS, and Proxy Rules (Priority: P2)

**Goal**: Requests use custom CAs, client certificates, and system proxies.

**Independent Test**: Run `cargo test -p apiman-proto-http --test tls --test proxy`.

### Implementation for User Story 4

- [X] T024 [US4] Implement the trust rules in `crates/apiman-proto-http/src/tls.rs` with `rustls`, the explicit `ring` provider, and `rustls-native-certs` (R3, R4). Load the default store only at the first HTTPS request. Add the custom CA, the "custom CA only" mode, and the insecure toggle. A missing or invalid CA file and an empty root list give the errors of `contracts/error-keys.md`. With the insecure toggle, permit an empty root list, but still reject an invalid CA file. Do not apply the collection path rule to the CA file (FR-005, FR-038 to FR-041, FR-043, FR-071).
- [X] T025 [US4] Add the client certificates to `crates/apiman-proto-http/src/tls.rs` (R5). Select the first certificate that matches the host, with the `domain` rules of FR-078. Use `files.rs` for both paths. Reject a PKCS#12 file and an encrypted key only when the certificate is the selected one (FR-042, FR-043, FR-069, FR-070, FR-078, FR-079). Depends on T024.
- [X] T026 [US4] Add the configuration cache to `crates/apiman-proto-http/src/tls.rs`. Follow `SettingsKey` and `HttpExecutor.tls_cache` in `data-model.md` (FR-052). Depends on T025.
- [X] T027 [P] [US4] Implement the proxy rules in `crates/apiman-proto-http/src/connect.rs` with the matcher of `hyper-util` (R6). Follow `HttpExecutor.proxy_rules` in `data-model.md`. Read the uppercase and lowercase variables one time. Check the raw values before you create the matcher, because the matcher silently ignores an invalid value. Reject an invalid variable, a SOCKS proxy, and an `https://` proxy only when `use_system_proxy` is on (FR-044, FR-045, FR-096). This task can run in parallel with T024 to T026.
- [X] T028 [US4] Add the TLS handshake, the absolute URL form, and the `CONNECT` tunnel to `crates/apiman-proto-http/src/connect.rs`. Follow `Route.proxy` and `Route.settings` in `data-model.md`. Do step 8 of the "Header rules" in `contracts/http-payload.md`. Remove the `https` rejection of T016. Divide certificate errors, other TLS errors, and proxy errors into their keys. Connect the new steps in `src/executor.rs` and `src/pool.rs` (FR-053, FR-080). Depends on T026 and T027.

### Tests for User Story 4

- [X] T029 [US4] Add test certificates with `rcgen` to `crates/apiman-proto-http/tests/support/mod.rs`. Add an HTTPS server, an mTLS server, and a recording proxy with `CONNECT` support. Add a helper that runs one test in a child process with other environment variables (R6, R14). Depends on T028.
- [X] T030 [P] [US4] Write `crates/apiman-proto-http/tests/tls.rs` (SC-008). Depends on T029. Test these items:
  - The default rejection, the custom CA, and the insecure toggle
  - Missing and invalid CA files, and no trust store, each with and without the insecure toggle
  - An invalid CA file for an HTTP target, which has no effect
  - The "custom CA only" mode. A child process uses `SSL_CERT_FILE` to put a test CA into the default store.
  - mTLS success, exact and wildcard domains, and no certificate for another host
  - A PKCS#12 file, an encrypted key, and a certificate path outside the collection
  - A PKCS#12 file for another host, which has no effect
  - One connection for equal settings, and different connections for different settings
- [X] T031 [P] [US4] Write `crates/apiman-proto-http/tests/proxy.rs` with child processes (SC-009). Depends on T029. Test HTTP and HTTPS targets, `ALL_PROXY`, `NO_PROXY`, lowercase names, and proxy use off. Test an invalid variable, a SOCKS proxy, and an `https://` proxy. Confirm that these three errors open no direct connection. Confirm that the target never receives `Proxy-Authorization`, also when the caller supplies that header. Confirm that errors contain no proxy password (FR-080, FR-081, FR-096).

**Checkpoint**: User Story 4 is complete. HTTPS works with safe defaults.

---

## Phase 7: User Story 5 - Protect Credentials and Handle Errors Safely (Priority: P2)

**Goal**: Redirects and errors never leak credentials.

**Independent Test**: Run `cargo test -p apiman-proto-http --test redirects --test redaction`.

### Implementation for User Story 5

- [X] T032 [P] [US5] Implement the redirect rules in `crates/apiman-proto-http/src/redirect.rs` with the "Redirect rules" of `data-model.md` (R7). Return the next method, URL, header list, and body decision. Follow the origin rule of `RequestHeader` in `data-model.md`. Reject an invalid `Location` value and an unsupported scheme. Remove credentials from the new URL (FR-050, FR-051, FR-072 to FR-076, FR-088, FR-092).
- [X] T033 [P] [US5] Implement the cookie jar in `crates/apiman-proto-http/src/cookies.rs` with `cookie_store` without default features (R11). Follow `HttpExecutor.cookies` in `data-model.md`. If a name is in the caller `Cookie` header and in the jar, use the caller value. Hide all values in `Debug` (FR-046 to FR-048, FR-095).
- [X] T034 [US5] Add the redirect loop and the cookies to `crates/apiman-proto-http/src/executor.rs`. Do steps 2 to 7 of the "One request" list in `data-model.md` for each redirect. Select the proxy and the client certificate again. Create a new upload stream. Read at most 64 KiB of the body of a followed redirect (FR-047, FR-050, FR-074, FR-077, FR-078). Depends on T032 and T033.

### Tests for User Story 5

- [X] T035 [P] [US5] Write `crates/apiman-proto-http/tests/redirects.rs` (SC-010). Depends on T034. Test these items:
  - Each status code of the redirect table, with GET, POST, and HEAD
  - A 307 redirect that sends a file again
  - The limits 0 and 1, a loop, a missing `Location`, an invalid `Location`, and a redirect to `ftp://`
  - A cross-origin redirect that removes each header of the "first origin only" list, also a custom `apikey` header
  - A redirect back to the first origin, which does not restore the headers
  - A redirect to a host that does not match the `domain` of the client certificate
  - Cookies on, cookies off, two executors, and a cross-origin redirect with stored cookies
  - A cookie name that occurs in the caller header and in the jar
- [X] T036 [P] [US5] Write `crates/apiman-proto-http/tests/redaction.rs` (SC-011). Depends on T034. Cause each reachable error type with known secret values in the query, headers, URL credentials, and authentication section. The unit test of T014 covers the DNS error. Search the key, the arguments, `Debug`, and the English message for these values (FR-055, FR-056, FR-081, FR-089).

**Checkpoint**: User Story 5 is complete. No test finds a secret value on another origin or in an error.

---

## Phase 8: User Story 6 - Run HTTP Collections Through the Engine (Priority: P3)

**Goal**: `apiman-engine` runs a real HTTP collection and passes variables between its steps.

**Independent Test**: Run `cargo test -p apiman-proto-http --test engine`.

### Tests for User Story 6

- [X] T037 [US6] Create a two-step sample collection in `crates/apiman-proto-http/tests/fixtures/login/`. Step 1 captures a token. Step 2 sends it with `bearer` authentication. Add assertions on the status, a header, the body, and the time.
- [X] T038 [US6] Write `crates/apiman-proto-http/tests/engine.rs` with `apiman-engine` as a dev-dependency (FR-004, SC-012). Register the executor with its descriptor. Confirm that step 2 sends the token. Validate the JSON report against `specs/001-core-engine-foundation/contracts/run-report.schema.json`, and parse the JUnit XML report. Confirm that no report contains the token. Test a failed assertion and a cancelled run. Depends on T037.

**Checkpoint**: All user stories are complete. The mock server closes item D2 of feature 001.

---

## Phase 9: Polish & Cross-Cutting Concerns

**Purpose**: Complete the documentation and verify the full feature.

- [X] T039 [P] Write the crate documentation in `crates/apiman-proto-http/src/lib.rs`. Add one compiled example that registers the executor. Document the caller rules of `contracts/http-api.md`.
- [X] T040 [P] Update `README.md` with the new crate, its function, and the C compiler that a build from source needs. Remove the statement that the project has no network protocol. Use ASD-STE100 rules.
- [X] T041 In `crates/apiman-proto-http/tests/boundaries.rs`, require that the direct dependencies are equal to the plan table. Remove each unused dependency and feature from `crates/apiman-proto-http/Cargo.toml`. If a dependency is not necessary, also correct `specs/002-proto-http/plan.md` (FR-006).
- [X] T042 Run `cargo +1.88 test --workspace --locked`. Correct each dependency version in `Cargo.toml` that needs a newer compiler.
- [X] T043 Do all steps in `specs/002-proto-http/quickstart.md`, with the offline check. Confirm that no file in `crates/apiman-core/src` or `crates/apiman-engine/src` changed (SC-003, SC-014). Correct each difference between the result and the guide.

---

## Dependencies & Execution Order

### Phase Dependencies

```text
Phase 1 --> Phase 2 --> Phase 3 US1
                   |
                   +--> Phase 4 US2 --> Phase 5 US3 --+
                                   |                  |
                                   +--> Phase 6 US4 --+--> Phase 7 US5 --> Phase 8 US6 --> Phase 9
```

### User Story Dependencies

- **US1 (P1)**: It needs Phase 2.
- **US2 (P1)**: It needs Phase 2. It does not need US1.
- **US3 (P2)**: It needs US2.
- **US4 (P2)**: It needs US2. It does not need US3, but T021 and T028 change `executor.rs`. Do not do them at the same
  time.
- **US5 (P2)**: T032 and T033 need only Phase 2 and T013. T034 to T036 need US3 and US4.
- **US6 (P3)**: It needs US5.

### Within Each User Story

- Do the tasks in ID order. A `Depends on` note gives the exact prerequisites.
- T010, T011, T012, T013, T016, and T017 are the longest chain in US2.
- T024, T025, T026, T028, and T029 are the longest chain in US4.

### Parallel Opportunities

- Phase 2: T003 and T004
- US1: T005 and T006
- US2: T008, T009, T010, T014, and T015. Then T018, T019, and T020.
- US3: T022 and T023
- US4: T027 in parallel with T024 to T026. Then T030 and T031.
- US5: T032 and T033. Then T035 and T036.
- Phase 9: T039 and T040
- The `[P]` tasks also change `Cargo.toml` and `Cargo.lock` when they add a dependency. Merge these small changes one at
  a time.

---

## Parallel Examples

```bash
# User Story 1
Task: "T005 Implement crates/apiman-proto-http/src/ui.rs"
Task: "T006 Write crates/apiman-proto-http/tests/boundaries.rs"

# User Story 2, after Phase 2
Task: "T008 Implement crates/apiman-proto-http/src/target.rs"
Task: "T009 Implement crates/apiman-proto-http/src/auth.rs"
Task: "T010 Implement crates/apiman-proto-http/src/files.rs"
Task: "T014 Implement crates/apiman-proto-http/src/connect.rs"
Task: "T015 Implement crates/apiman-proto-http/src/pool.rs"

# User Story 3, after T021
Task: "T022 Write crates/apiman-proto-http/tests/responses.rs"
Task: "T023 Write crates/apiman-proto-http/tests/cancel.rs"

# User Story 4, after T029
Task: "T030 Write crates/apiman-proto-http/tests/tls.rs"
Task: "T031 Write crates/apiman-proto-http/tests/proxy.rs"

# User Story 5
Task: "T032 Implement crates/apiman-proto-http/src/redirect.rs"
Task: "T033 Implement crates/apiman-proto-http/src/cookies.rs"
```

User Story 6 has no parallel tasks.

---

## Implementation Strategy

### MVP First

1. Complete Phases 1 to 3. This is the smallest result: an isolated crate with its descriptor (US1).
2. Complete Phase 4. The crate then sends real requests over plain HTTP (US2).
3. Stop and run the independent test of each story.

US1 alone sends no request. US1 and US2 together are the first useful increment.

### Incremental Delivery

1. Add US3. The timeout and the cancellation are then safe.
2. Add US4. HTTPS and company networks then work.
3. Add US5. Redirects and cookies then work.
4. Add US6. The full collection run then has a proof.
5. Complete Phase 9.

Do not release the crate before US5 is complete. Before that point, HTTPS, the redirect limit, or the cookie jar is
missing.

### Notes

- Create one commit for each task or for each small group of related tasks.
- Stop at a checkpoint to validate a story.
- If a task changes a contract, update the contract in the same commit.
