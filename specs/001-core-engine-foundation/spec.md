# Feature Specification: Core and Engine Foundation

**Feature Branch**: `001-core-engine-foundation`

**Created**: 2026-12-29

**Status**: Draft

**Input**: User description: "Specify the first feature for tui-apiman: the foundation of the Cargo
workspace with apiman-core and apiman-engine."

## Overview

This feature defines the core library crate and the headless execution crate. It covers protocol
traits, OpenCollection YAML storage, bounded response storage, secret redaction, and the i18n layer.
It also covers the execution engine. Automated tests and the future TUI use this engine to run
requests.

### In Scope

- The root `Cargo.toml` file with workspace settings and the release profile
- The `apiman-core` crate with domain models, traits, storage, redaction, and i18n
- The `apiman-engine` crate with `ExecutorRegistry`, the sequential runner, assertions, and reports
- Unit tests and integration tests that use a fake `ProtocolExecutor`

### Out of Scope

- `apiman-proto-http` and all other network protocol crates
- `apiman-tui`, terminal screens, mouse input, and keyboard shortcuts
- `apiman-cli`, CLI flags, exit codes, and installer scripts
- Git CLI commands
- The legacy `.bru` file format
- Request scripting and script runtimes

## Clarifications

### Session 2026-12-29

- Q: When the application saves a request file that contains hand-written YAML comments, what should happen to those comments? → A: The writer returns a structured error if the save deletes comments, unless the caller explicitly permits the loss.
- Q: If a request file changes on disk after the application opens it, what should happen when the application saves its own version? → A: The writer detects the change and returns a structured conflict error. The caller can reload the file or explicitly overwrite it.
- Q: A response above the RAM limit is on disk. How should the engine evaluate assertions and captures that read its body? → A: Each body assertion and body capture fails with a clear "body exceeds the RAM limit" error. Other assertions run normally.
- Q: When a caller cancels a collection run that is in progress, what should the engine do with the active request and the report? → A: The engine stops the active request immediately. It returns a partial report that marks the run as cancelled and the remaining steps as skipped.
- Q: Should the redactor mask very short `.env` values, such as `1`, `dev`, or `8080`, everywhere they appear in logs and reports? → A: The redactor masks `.env` values of 6 or more characters. It always masks non-empty values of `secret: true` variables, whatever their length.
- Q: Which section is first in `opencollection.yml`? → A: The `opencollection` version field is first and `info` is second. Bruno uses the same order. The `info` section stays first in request files and folder files.
- Q: What should happen when a file contains a field that the official schema does not define? → A: The parser accepts the file and records a warning. The writer keeps the field. Invalid YAML and a known field with an incorrect type stay errors.
- Q: Should the resolver support `{{process.env.NAME}}`? → A: Yes. It uses the `.env` value of `NAME`. FR-093 controls access to the process environment.
- Q: Does a request without the `auth` field inherit authentication? → A: No. Only `auth: inherit` inherits. A request without `auth` sends no credentials.
- Q: Which `.env` file applies when no environment supplies `dotEnvFilePath`? → A: The `.env` file in the collection root directory applies, if it exists. If it does not exist, the run continues without `.env` values.
- Q: How does the loader use a `dotEnvFilePath` value? → A: A relative path starts at the collection root directory. A missing file gives a structured not-found error, because the user selected that file. Changed on 2027-01-01 by feature 007: see the exception in FR-118.
- Q: Can a collection read a process environment variable when it declares the name with `secret: true`? → A: Only if the caller also permits that name. A hostile collection can contain its own environment files, so the flag alone gives no protection.
- Q: Does the redactor mask caller overrides? → A: Yes. It always masks an override for a variable with the `secret: true` flag. It masks other override values of 6 or more characters.
- Q: Which timeout applies when only the run has a timeout? → A: The run timeout applies. The default of 30 seconds applies only when the request and the run have no timeout.
- Q: What should the writer do with a new value for a `secret: true` variable? → A: It returns a structured error. The file stays intact.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Build an Isolated Workspace (Priority: P1)

As a developer, I want a workspace with `apiman-core` and `apiman-engine` so that future crates stay
isolated.

**Why this priority**: All other stories need the two crates. The crate boundaries are hard to correct
later.

**Independent Test**: Build the workspace and examine the dependency list of each crate.

**Acceptance Scenarios**:

1. **Given** a clean repository, **When** a developer runs `cargo test --workspace`, **Then** all tests
   pass.
2. **Given** the Cargo metadata for `apiman-core`, **When** a developer examines the dependencies,
   **Then** the list contains no network, protocol, or TUI crates.
3. **Given** the Cargo metadata for `apiman-engine`, **When** a developer examines the dependencies,
   **Then** the list contains no TUI or protocol crates.

---

### User Story 2 - Implement Protocol Traits Without Core Changes (Priority: P1)

As a protocol author, I want shared traits in `apiman-core` so that I can add protocols without core
edits.

**Why this priority**: The traits are the contract between the engine and all future protocol crates.

**Independent Test**: Write a fake protocol in a test crate and register it. Do not change
`apiman-core`.

**Acceptance Scenarios**:

1. **Given** a test crate with a fake `ProtocolExecutor`, **When** the developer registers it in
   `ExecutorRegistry`, **Then** the registration succeeds.
2. **Given** a `ProtocolUiDescriptor` for a fake protocol, **When** a caller reads the descriptor,
   **Then** it exposes metadata without terminal code.
3. **Given** a custom `ProtocolKind` identifier, **When** the developer registers an executor for it,
   **Then** `apiman-core` needs no edits.

---

### User Story 3 - Load Collections Lazily and Write YAML Safely (Priority: P2)

As a user, I want fast startup and atomic writes so that collections stay valid in Git.

**Why this priority**: Collection files are the single source of truth. Lost or damaged files cause
direct harm to users.

**Independent Test**: Scan, open, and write a sample collection on disk. This test needs no engine.

**Acceptance Scenarios**:

1. **Given** a collection with 500 YAML files, **When** the loader scans it, **Then** the loader reads
   zero request bodies.
2. **Given** an index item, **When** the caller opens it, **Then** the loader parses only that file.
3. **Given** an atomic write, **When** the write stops before the rename, **Then** the original YAML
   file stays intact.
4. **Given** two identical models, **When** the writer writes both, **Then** both YAML outputs contain
   identical bytes.
5. **Given** a request file with sections that this feature does not use, **When** the caller edits and
   writes it, **Then** the writer keeps those sections.
6. **Given** a YAML file with comments, **When** the caller writes it without permission for comment loss,
   **Then** the writer returns a `CoreError`. The file stays intact.
7. **Given** a file that changed on disk after the loader opened it, **When** the caller writes it,
   **Then** the writer returns a conflict `CoreError` and the file stays intact.
8. **Given** a file with an unknown schema field, **When** the caller opens and writes it, **Then** the loader
   records a warning. The writer keeps the field.

---

### User Story 4 - Redact Secrets and Sanitize Untrusted Text (Priority: P2)

As a user, I want automatic secret redaction so that logs and reports do not expose credentials.

**Why this priority**: CI systems often store reports where many people can read them.

**Independent Test**: Send sample headers, secret values, and escape codes to the redactor and the
sanitizer. Examine the output.

**Acceptance Scenarios**:

1. **Given** sensitive headers in a response, **When** the engine creates a report, **Then** the engine
   masks their values.
2. **Given** the `skip_all_headers` option, **When** the engine creates a report, **Then** the engine
   omits all headers.
3. **Given** ANSI escape sequences in untrusted text, **When** the sanitizer runs, **Then** it escapes
   those sequences.
4. **Given** a secret value in an assertion result, **When** the engine creates a report, **Then** the
   report shows `[REDACTED]`.

---

### User Story 5 - Resolve User-Facing Text Through i18n (Priority: P2)

As a contributor, I want a small i18n layer so that user-facing text lives outside Rust logic.

**Why this priority**: Every error needs a translation key. It is expensive to add keys later.

**Independent Test**: Look up keys in the English catalog and in a test catalog. This test needs no
other story.

**Acceptance Scenarios**:

1. **Given** a key that a secondary locale lacks, **When** a caller looks up the key, **Then** the
   lookup returns the English (`en`) text.
2. **Given** a valid static key, **When** a caller looks up the key, **Then** the lookup returns
   borrowed text (`&str`) without heap allocation.

---

### User Story 6 - Run Multi-Step Collections Headlessly (Priority: P3)

As a test engineer, I want `apiman-engine` to run collections so that other applications can embed API
tests.

**Why this priority**: This story gives the main result of the feature. It is last because it needs
the other five stories.

**Independent Test**: Run a sample collection with a fake `ProtocolExecutor`. Validate the two report
formats.

**Acceptance Scenarios**:

1. **Given** a fake `ProtocolExecutor`, **When** the engine runs a collection, **Then** the engine runs
   the steps in order.
2. **Given** a variable that the engine captures in step 1, **When** step 2 runs, **Then** the resolver
   inserts that value.
3. **Given** assertions on status, header, body, and time, **When** a step completes, **Then** the
   engine records pass or fail results.
4. **Given** a completed run, **When** the caller exports the report, **Then** the engine produces valid
   JSON and valid JUnit XML.
5. **Given** a failed step and `stop_on_failure` set to true, **When** the engine records the failure,
   **Then** the engine does not run the remaining steps.
6. **Given** a response body on disk, **When** the engine evaluates the step, **Then** body assertions
   fail with a RAM limit error. Other assertions run normally.
7. **Given** a run in progress, **When** the caller cancels it, **Then** the engine stops the active
   request and returns a partial report with cancelled status.

### Edge Cases

Collection files:

- **Empty collection directory**: The lazy loader returns an empty index with no error.
- **Invalid YAML file or incorrect type in a known field**: The parser returns a `CoreError` with the
  file path and an i18n key.
- **Unknown schema field**: The parser accepts the file and records a warning. The writer keeps the
  field.
- **Request file deleted after the scan**: The loader returns a structured not-found `CoreError` when
  the caller opens the item.
- **Repeated writes or concurrent writes**: Each atomic write uses a unique temporary file name.
- **Temporary file from an interrupted write**: The startup scan ignores the file.
- **One damaged file in a collection**: The scan records an error for that item and continues.
- **Link to a location outside the collection**: The loader does not follow the link.
- **YAML comments in the target file**: The writer returns a `CoreError` unless the caller permits the
  comment loss.
- **File changed or deleted on disk after the caller opened it**: The writer returns a conflict
  `CoreError` unless the caller permits the overwrite.

Responses and variables:

- **Response size equal to the RAM limit**: `ResponseBody` keeps the bytes in RAM.
- **Response size 1 byte above the RAM limit**: `ResponseBody` writes the bytes to disk.
- **Body assertion or body capture for a response on disk**: The engine records a failure with a RAM limit
  error. It does not load the body into RAM.
- **Same variable in the collection and the `.env` file**: The resolver uses the `.env` value. The
  redactor applies FR-052 to this value.
- **Short `.env` value such as `1` or `8080`**: The redactor does not mask the value unless the variable
  has the `secret: true` flag.
- **Empty secret value**: The redactor ignores the value and does not change the text.
- **Variables that refer to each other in a loop**: The resolver returns a structured `CoreError`.
- **Variable token inside a captured response value**: The resolver keeps the token as plain text.
- **Secret variable that the caller does not permit**: The resolver uses only the `.env` value. If that value
  is missing, strict mode returns a `CoreError` with the variable name.

Security and i18n:

- **Mixed-case sensitive header such as `aUtHoRiZaTiOn`**: The redactor masks the value.
- **ANSI clear-screen codes in YAML or response text**: The sanitizer escapes the codes.
- **Unknown locale code such as `zz`**: `I18nCatalog` uses English (`en`).

Collection runs:

- **Empty folder in a collection**: `CollectionRunner` completes the folder with zero counts and pass
  status.
- **Cancellation before the first step**: `CollectionRunner` returns a cancelled report and marks all
  steps as skipped.
- **Unregistered protocol in a collection**: `CollectionRunner` records an error and checks
  `stop_on_failure`.
- **Request file that contains a script**: `CollectionRunner` does not run the script. It records a
  warning for the step.
- **Unknown assertion operator**: The engine records a failed assertion.
- **Unicode text in reports**: The JSON and JUnit XML exporters produce valid escaped UTF-8.

## Requirements *(mandatory)*

### Functional Requirements

#### Workspace and Crate Boundaries

- **FR-001**: The repository MUST be a Cargo workspace.
- **FR-002**: The workspace MUST include `crates/apiman-core` and `crates/apiman-engine` as members.
- **FR-003**: The release profile MUST set `lto = true`, `codegen-units = 1`, and `strip = true`.
- **FR-004**: `apiman-core` MUST NOT depend on network crates, protocol crates, or TUI crates.
- **FR-005**: `apiman-engine` MUST NOT depend on TUI crates or concrete protocol crates.
- **FR-006**: `apiman-engine` MUST enable only the minimal required Tokio features.
- **FR-007**: Both crates MUST prefer pure-Rust crates over C libraries.
- **FR-008**: All repository text MUST be in English, except inside the i18n translation directory.
- **FR-009**: Both crates MUST pass `cargo fmt --check` and
  `cargo clippy --all-targets -- -D warnings`.

#### Protocol Traits and Descriptors (`apiman-core`)

- **FR-010**: `ProtocolKind` MUST supply built-in identifiers for `http`, `graphql`, `grpc`, and
  `websocket`.
- **FR-011**: `ProtocolKind` MUST accept custom identifiers without edits to core enum variants.
- **FR-012**: `RequestModel` MUST contain the name, protocol identifier, folder path, headers, payload,
  and tags.
- **FR-013**: `RequestModel` MUST also contain assertions, variable captures, and `RequestOptions`.
- **FR-014**: `RequestOptions` MUST contain the timeout limit, redirect limit, proxy toggle, and cookie
  jar toggle.
- **FR-015**: `RequestOptions` MUST also contain these TLS fields:
  - Custom CA path
  - Trust store toggle
  - mTLS certificate fields
  - Opt-in toggle for insecure TLS
- **FR-016**: `RequestOptions` MUST enable TLS verification and system proxy use by default.
- **FR-017**: `RequestOptions` MUST set a default limit of 5 redirects. If the request and the run have no
  timeout, the engine MUST use a timeout of 30 seconds.
- **FR-018**: `ResponseModel` MUST contain the status code, headers, elapsed time, byte size, and
  `ResponseBody`.
- **FR-019**: The `ProtocolExecutor` trait MUST have `Send` and `Sync` bounds.
- **FR-020**: Each `ProtocolExecutor` MUST return its `ProtocolKind`. It MUST run one `RequestModel`
  after variable substitution.
- **FR-021**: `ProtocolExecutor` MUST return a `ResponseModel` or a structured `CoreError`.
- **FR-022**: The `ProtocolUiDescriptor` trait MUST supply tab metadata, field definitions, and editor
  hints.
- **FR-023**: `ProtocolUiDescriptor` MUST NOT contain terminal rendering code or TUI library types.

#### Bounded Response Storage and Variable Substitution (`apiman-core`)

- **FR-024**: `ResponseBody` MUST have a configurable RAM limit. The default limit MUST be 10 MiB.
- **FR-025**: `ResponseBody` MUST keep the bytes in RAM when the byte size is at or below the RAM limit.
- **FR-026**: `ResponseBody` MUST write the bytes to a temporary file when the byte size exceeds the RAM
  limit.
- **FR-027**: `ResponseBody` MUST delete the temporary file when the caller drops the handle.
- **FR-028**: The variable resolver MUST replace `{{variable_name}}` tokens before a request runs.
- **FR-029**: The variable resolver MUST use the first value that it finds in this order:
  1. Runtime variables: captured values first, then caller overrides
  2. Request variables, then folder variables
  3. Active environment
  4. `.env` values
  5. Collection defaults
- **FR-030**: `apiman-core` MUST read local `.env` files that stay outside Git version control.
- **FR-031**: `apiman-core` MUST read secret values from the process environment variables that the caller
  permits.
- **FR-032**: In strict mode, the resolver MUST return a structured `CoreError` with an i18n key for an
  undefined variable.

#### OpenCollection YAML, Lazy Loading, and Atomic Writes (`apiman-core`)

- **FR-033**: `apiman-core` MUST use OpenCollection YAML files (`opencollection.yml` and `*.yml`) as the
  canonical disk format.
- **FR-034**: `apiman-core` MUST NOT parse or write the legacy `.bru` file format.
- **FR-035**: Tests MUST validate the YAML parser and writer against the official JSON Schema for
  OpenCollection.
- **FR-036**: The lazy index MUST read only directory entries and basic metadata at startup. Basic
  metadata is the `info` section of each file.
- **FR-037**: The startup scan MUST NOT parse or keep request headers, request bodies, or assertions.
- **FR-038**: The loader MUST read and parse a full request file only when the caller opens that item.
- **FR-039**: Callers MUST be able to unload items from the cache to release RAM.
- **FR-040**: The writer MUST use stable key order and fixed indentation.
- **FR-041**: The writer MUST produce identical YAML bytes across repeated writes of identical models.
- **FR-042**: The writer MUST write every YAML file atomically.
- **FR-043**: The writer MUST first write the updated bytes to a unique temporary file in the same
  directory.
- **FR-044**: The writer MUST then flush the temporary file and rename it over the target file.
- **FR-045**: The writer MUST delete the temporary file if the write step, flush step, or rename step
  fails.
- **FR-046**: The writer MUST keep the original target file intact if any step fails before the rename.

#### Secret Redaction and Untrusted Input Safety (`apiman-core`)

- **FR-047**: `apiman-core` MUST treat collection files, environment files, and response data as
  untrusted input.
- **FR-048**: The redactor MUST mask sensitive header values by default in logs, summaries, and report
  models.
- **FR-049**: The redactor MUST compare sensitive header names without case sensitivity.
- **FR-050**: The redactor MUST mask these headers by default:
  - `Authorization` and `Proxy-Authorization`
  - `Cookie` and `Set-Cookie`
  - `X-API-Key` and `Api-Key`
- **FR-051**: Callers MUST be able to add custom sensitive header names to the redaction rules.
- **FR-052**: The redactor MUST mask each non-empty value of a variable with the `secret: true` flag. It
  MUST also mask each `.env` value and each caller override of 6 or more characters. The flag also applies to
  an override of the same variable.
- **FR-053**: The redactor MUST replace each redacted value with the fixed marker `[REDACTED]`.
- **FR-054**: Reports MUST omit all header names and values when `skip_all_headers` is true.
- **FR-055**: The sanitizer MUST escape ANSI escape sequences and control characters.
- **FR-056**: The sanitizer MUST run before untrusted text enters diagnostic output or report summaries.

#### Internationalization (i18n) Layer (`apiman-core`)

- **FR-057**: All user-facing text MUST be in locale files inside a dedicated i18n directory.
- **FR-058**: English (`en`) MUST be the primary locale and the mandatory fallback locale.
- **FR-059**: The library MUST embed the English catalog at compile time. The library MUST NOT need
  external files for English text.
- **FR-060**: The library MUST load a non-English catalog only when a caller selects that locale.
- **FR-061**: `I18nCatalog` MUST map a static key to borrowed text (`&str`).
- **FR-062**: A standard key lookup without arguments MUST NOT allocate heap memory.
- **FR-063**: A separate format helper MUST process messages that take dynamic arguments.
- **FR-064**: The lookup MUST return the English text when the selected locale lacks the key.
- **FR-065**: The lookup MUST return the key itself only when English also lacks the key.
- **FR-066**: Every `CoreError` and `EngineError` variant MUST map to a translation key instead of
  literal text.
- **FR-067**: Tests MUST verify that all required translation keys exist in the `en` catalog.

#### Headless Execution Engine (`apiman-engine`)

- **FR-068**: `ExecutorRegistry` MUST map each `ProtocolKind` to one `Arc<dyn ProtocolExecutor>`.
- **FR-069**: `ExecutorRegistry` MUST also store an optional `ProtocolUiDescriptor` for each
  `ProtocolKind`.
- **FR-070**: The engine MUST return an `EngineError` when `ExecutorRegistry` lacks the `ProtocolKind`
  of a request.
- **FR-071**: `CollectionRunner` MUST run one request, one folder, or one collection in deterministic
  order.
- **FR-072**: `RunOptions` MUST contain these fields:
  - Active environment
  - Variable overrides
  - `stop_on_failure`
  - Timeout
  - RAM limit
- **FR-073**: The engine MUST substitute variables in `RequestModel` before it calls `ProtocolExecutor`.
- **FR-074**: The engine MUST store the runtime variables that it captures from one step for later steps.
- **FR-075**: The engine MUST evaluate assertions on these response values:
  - Status code
  - Response header
  - Response body value
  - Elapsed time
- **FR-076**: The engine MUST record pass or fail status for each assertion. Each failed assertion MUST
  include an i18n error key.
- **FR-077**: The engine MUST stop after the first failed request, assertion, or capture when
  `stop_on_failure` is true.
- **FR-078**: `RunReport` MUST contain summary counts, step results, assertion results, and elapsed time.
- **FR-079**: The engine MUST apply the redaction rules and `skip_all_headers` before it builds the
  final `RunReport`.
- **FR-080**: The engine MUST export `RunReport` to valid JSON without ANSI codes or terminal control
  codes.
- **FR-081**: The engine MUST export `RunReport` to valid JUnit XML without ANSI codes or terminal
  control codes.
- **FR-082**: `apiman-engine` MUST NOT prompt the user or write to stdout or stderr.
- **FR-083**: The engine MUST send structured progress events through an optional callback or channel.

#### Added Requirements

These requirements were not in the user description. They close gaps between the description, the
constitution, and the official OpenCollection schema.

File safety:

- **FR-084**: The writer MUST keep all valid schema sections that this feature does not use. Examples
  are authentication, scripts, examples, and documentation.
- **FR-085**: The writer MUST NOT write `RequestOptions` fields that the official schema does not
  define.
- **FR-086**: The writer MUST write the `info` section first in request files and folder files. In
  `opencollection.yml`, it MUST write the `opencollection` field first and the `info` section second.
- **FR-087**: The startup scan MUST stop reading a file at the end of the `info` section. If other
  sections come first, the scan MUST discard them.
- **FR-088**: The loader MUST NOT read collection files or `.env` files outside the collection
  directory. A caller can explicitly permit another path.
- **FR-089**: The parser MUST limit nesting depth and alias expansion. It MUST return a `CoreError` when
  a file exceeds a limit.

Data safety:

- **FR-090**: `ResponseBody` MUST accept data in chunks. It MUST NOT hold more bytes in RAM than the RAM
  limit plus one chunk.
- **FR-091**: Only the current user MUST have access to the temporary response file.
- **FR-092**: The resolver MUST NOT expand tokens inside captured values. This rule prevents secret
  theft by a hostile server.
- **FR-093**: The resolver MUST read a process environment variable only when both conditions are true:
  - The active environment declares the variable with the `secret: true` flag.
  - The caller permits the name of the variable. By default, the caller permits no names.
- **FR-094**: The redactor MUST mask secret values in every text field of logs, progress events, and
  reports. It MUST NOT change status codes, counts, or time values. An event
  cannot mask a value that a later step captures. The final report MUST mask it.
- **FR-095**: `RunReport` MUST list the names of captured variables. It MUST NOT contain
  full response bodies. The redactor MUST mask each captured value of 6 or more characters. A shorter captured
  value can stay visible in an assertion result.

Execution:

- **FR-096**: The engine MUST give the RAM limit to `ProtocolExecutor` for each request.
- **FR-097**: The engine MUST enforce the request timeout. If the timeout expires, the engine MUST record
  the step with the `error` status.
- **FR-098**: The engine MUST run items in ascending `seq` order. It MUST use the file name when `seq`
  values are equal or missing.
- **FR-099**: The engine MUST apply the default headers and settings of the collection and folders to
  each request. The value nearest to the request MUST have priority. FR-029 controls the priority of
  variables. The engine MUST apply default authentication only to a request with `auth: inherit`.
- **FR-100**: The engine MUST record a warning when a step contains a script or an unsupported action.
- **FR-101**: The engine MUST support these assertion operators: `eq`, `neq`, `gt`, `gte`, `lt`, `lte`,
  `contains`, `notContains`, `matches`, and `isDefined`.
- **FR-102**: The engine MUST record a failed assertion for an unknown operator or an invalid
  expression.

Clarified behavior:

- **FR-103**: The writer MUST return a structured `CoreError` when a write deletes YAML comments from the
  target file. The caller can explicitly permit the comment loss for each write.
- **FR-104**: The writer MUST compare the target file with the content that the loader read. It MUST do
  this check immediately before the rename.
- **FR-105**: The writer MUST return a structured conflict `CoreError` when the target file changed or no
  longer exists. The caller can reload the file or explicitly permit the overwrite.
- **FR-106**: The engine MUST NOT load a response body from disk into RAM to evaluate assertions or
  captures.
- **FR-107**: The engine MUST record a failure for each body assertion and body capture when the body is
  on disk. The i18n error key MUST identify the RAM limit as the cause.
- **FR-108**: The engine MUST evaluate status, header, and time assertions normally when the body is on
  disk.
- **FR-109**: Callers MUST be able to cancel a run that is in progress.
- **FR-110**: After a cancellation, the engine MUST stop the active request immediately. It MUST NOT
  start another step.
- **FR-111**: The engine MUST return a partial `RunReport` after a cancellation. The report MUST keep the
  results of all completed steps.
- **FR-112**: The partial `RunReport` MUST mark the run and the active step as cancelled. It MUST mark the
  remaining steps as skipped.
- **FR-113**: The parser MUST accept a field that the official schema does not define. It MUST record a
  warning with the file path and the field path.
- **FR-114**: The writer MUST keep each unknown field and its value.
- **FR-115**: A `ProtocolExecutor` MUST return a `CoreError` for an authentication type that it does not
  support. It MUST NOT send that request.
- **FR-116**: The resolver MUST replace `{{process.env.NAME}}` with the `.env` value of `NAME`. FR-093
  controls access to the process environment for this form.
- **FR-117**: If the active environment has no `dotEnvFilePath`, or no environment is active, `apiman-core`
  MUST use the `.env` file in the collection root directory. A missing default file MUST NOT cause an error.
- **FR-118**: `apiman-core` MUST resolve a relative `dotEnvFilePath` from the collection root directory. If that
  file does not exist, `apiman-core` MUST return a structured not-found `CoreError`. FR-088 also applies to
  this path. Exception from feature 007 (FR-059): a missing file with the name `.env.<environment>` in the collection
  root directory counts as an empty file. `<environment>` is the name of the active environment.
- **FR-119**: The redactor MUST also mask the percent-encoded form and the escaped JSON form of each secret
  value.
- **FR-120**: The writer MUST NOT add or change the value of a variable with the `secret: true` flag in a file.
  It MUST return a structured `CoreError` for such a write.

### Key Entities

- **ProtocolKind**: The identifier of a protocol. It is built-in or custom.
- **RequestModel**: One request with its protocol identifier, payload, assertions, captures, and
  options.
- **RequestOptions**: The time, redirect, proxy, cookie, and TLS settings of one request.
- **ResponseModel**: The result of one request. It contains one `ResponseBody`.
- **ResponseBody**: The response bytes. It keeps the bytes in RAM or in one temporary file.
- **Collection index**: The tree of folders and request items. Each item contains only basic metadata
  until the caller opens it.
- **Environment**: A named set of variables. A variable can have the `secret: true` flag.
- **Redaction rules**: The sensitive header names and the secret values that the redactor masks.
- **I18nCatalog**: The map from translation keys to text for one locale.
- **ProtocolExecutor**: The component that runs one request for one protocol.
- **ProtocolUiDescriptor**: The metadata that a future interface uses to show one protocol.
- **ExecutorRegistry**: The map from each `ProtocolKind` to its executor and its optional descriptor.
- **RunOptions**: The settings of one run.
- **RunReport**: The redacted result of one run. It contains step results and assertion results. A
  cancelled run has a partial report.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --check` passes with zero changes needed.
- **SC-002**: `cargo clippy --all-targets -- -D warnings` passes with zero warnings for every workspace
  crate.
- **SC-003**: `cargo test --workspace` passes with zero failed tests.
- **SC-004**: `cargo tree` confirms zero network, protocol, and TUI crates in `apiman-core`.
- **SC-005**: `cargo tree` confirms zero TUI crates and zero concrete protocol crates in
  `apiman-engine`.
- **SC-006**: A startup scan of 500 YAML request files reads zero request bodies.
- **SC-007**: Automated tests prove identical YAML bytes across repeated writes.
- **SC-008**: Automated tests prove that the original YAML file stays intact after a failed atomic
  write.
- **SC-009**: Automated tests validate generated YAML against the official JSON Schema for
  OpenCollection.
- **SC-010**: Automated tests prove the disk write above the RAM limit. They also prove temporary file
  deletion on drop.
- **SC-011**: Automated tests prove redaction of sensitive headers and secret values in JSON and JUnit
  XML reports.
- **SC-012**: Automated tests prove English fallback and zero heap allocation on standard i18n lookup.
- **SC-013**: Integration tests run a multi-step collection with a fake `ProtocolExecutor`. They
  validate both report formats.
- **SC-014**: Automated tests prove that a write keeps every valid section that this feature does not
  use.

## Assumptions

OpenCollection format:

- The tests use a fixed copy of the official schema, version 1.0.0. The tests need no network access.
- The official schema describes one bundled document. The tests validate each separate file against the
  schema definition for its type.
- A collection on disk uses the Bruno layout for OpenCollection:
  - `opencollection.yml` in the root directory
  - One `folder.yml` file in each folder
  - One `.yml` file for each request
  - Environment files in the `environments` directory
- The official schema permits only the four built-in protocol identifiers. Callers use a custom
  `ProtocolKind` only for requests that they build in code.
- The `payload` field contains the protocol section of the request file. For HTTP, this section contains
  the method, URL, parameters, body, and authentication.
- The schema has no fields for the custom CA, the insecure TLS toggle, or the cookie jar toggle. The
  caller supplies these values at run time.
- A file with unknown fields does not pass the official schema. The schema tests use files without unknown
  fields.
- The writer cannot keep YAML comments. FR-103 prevents a silent comment loss.
- The writer does not write a file when the model has no changes.

Variables and secrets:

- The official schema does not store a value for a secret variable. The resolver looks for the value in
  the process environment first, and then in the `.env` file. The first step applies only to names that the
  caller permits (FR-093).
- A `.env` file has no secret flag. For this reason, the redactor masks `.env` values by length
  (FR-052).
- A user who has a short secret in a `.env` file declares that variable with the `secret: true` flag.
- The runner uses strict mode by default. In non-strict mode, the resolver keeps an undefined token
  unchanged.
- Captures use the OpenCollection `set-variable` action after the response. Only the `runtime` scope is
  in scope.

Execution:

- `stop_on_failure` is false by default.
- The `RunOptions` timeout applies to each request, not to the full run. If the request also has a
  timeout, the lower value applies. The default of 30 seconds applies only when both have no timeout.
- The planning phase defines the assertion expression syntax and the report field names.

Project:

- The first catalog contains only English. The tests use a small secondary catalog to prove the fallback.
- The constitution requires `default-members` to contain only `apiman-cli`. This crate does not exist
  yet. The feature that adds `apiman-cli` applies this rule.
- The feature build commands in the constitution also start to apply when the related crates exist.
- This feature does not create CI workflow files. Developers run the quality checks locally until a later
  feature adds CI.
