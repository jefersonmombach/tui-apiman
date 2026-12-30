---

description: "Task list for the core and engine foundation"
---

# Tasks: Core and Engine Foundation

**Input**: Design documents from `/specs/001-core-engine-foundation/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/](./contracts/)

**Tests**: The specification requires automated tests (FR-035, FR-067, SC-003 to SC-014). This list contains
them.

**Organization**: Each user story has one phase. Each phase ends with a checkpoint.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: The task can run in parallel with adjacent `[P]` tasks. It changes different files.
- **[Story]**: The user story of the task, for example `[US1]`.
- The text `data-model.md` identifies [data-model.md](./data-model.md). It is the source for field rules.
- The text `R1` to `R18` identifies a decision in [research.md](./research.md).

## Rules for Every Task

- Section XI of the constitution applies to each task. Run these commands before you complete a task (SC-001,
  SC-002, SC-003):
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- A task that adds code also adds unit tests in the same source file.
- An integration test task comes after the code that it tests. A commit with failing tests would break
  section XI.
- If a later task uses an internal item first, mark the item with `#[expect(dead_code)]`. The later task
  removes the mark.
- Write all text in English (FR-008). Put user-facing text only in `crates/apiman-core/i18n/en.yml` (FR-057).
- Do not use the network in a test.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Create the workspace and the module files.

- [X] T001 Create `.gitignore` with `/target`. Create `.gitattributes` with `* text=auto eol=lf`, so that fixture bytes are equal on all platforms.
- [X] T002 Create the workspace in `Cargo.toml`, `crates/apiman-core/Cargo.toml`, and `crates/apiman-engine/Cargo.toml`, with an empty `src/lib.rs` in each crate. Set resolver 3, edition 2024, and `rust-version = "1.88"` (R1). Declare the dependencies from the plan table in `[workspace.dependencies]`. Use `jsonschema` without default features (R16). Give Tokio only the `time`, `sync`, and `macros` features at run time (R8, FR-006). Deny `unsafe_code`, `clippy::print_stdout`, and `clippy::print_stderr` in `[workspace.lints]`. Each crate inherits these lints. Commit `Cargo.lock`. Run `cargo +1.88 check --workspace --all-targets --locked` and correct each version that needs a newer compiler, also for test dependencies (FR-001, FR-002, FR-007, FR-009).
- [X] T003 [P] Declare all modules from the plan tree in `crates/apiman-core/src/lib.rs`. Add a `limits` module at `crates/apiman-core/src/limits.rs`. Create each module file with one module comment, and declare the submodules in `yaml/mod.rs`, `collection/mod.rs`, and `variables/mod.rs`.
- [X] T004 [P] Declare all modules from the plan tree in `crates/apiman-engine/src/lib.rs`. Create each module file with one module comment, and declare the submodules in `crates/apiman-engine/src/report/mod.rs`.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Add the types that more than one story uses. The i18n catalog also needs the YAML parser (R13).

**⚠️ CRITICAL**: User Stories 2 to 6 need this phase. User Story 1 needs only Phase 1.

- [X] T005 [P] Define each limit from the "Input limits" table in `data-model.md` as a named constant in `crates/apiman-core/src/limits.rs`.
- [X] T006 [P] Implement `CoreError` in `crates/apiman-core/src/error.rs` with the variants, keys, and arguments from the table in `contracts/core-api.md`. `Display` shows only the key. Add a `KEYS` constant that lists all static keys. Use an exhaustive `match` in `key()`. Add `FileWarning` with `key()` and `args()` in the same file (FR-066).
- [X] T007 [P] Write the English text for every key in `crates/apiman-core/i18n/en.yml`. Include the `CoreError` keys from `contracts/core-api.md`. Include the `EngineError` keys and the four warning keys from `contracts/engine-api.md`. Use a flat map and `{name}` arguments (R13).
- [X] T008 [P] Implement the `Node` tree in `crates/apiman-core/src/yaml/mod.rs` as `data-model.md` defines for `Node`. Add typed scalar reads (YAML 1.2 core schema), key lookup, path lookup, and ordered insert. Plain scalars keep their source text (R3).
- [X] T009 Implement the event parser in `crates/apiman-core/src/yaml/parse.rs` with `granit-parser` (R2). Return the `Node` tree and the comment count. Expand aliases into copies. Reject duplicate keys, complex keys, custom tags, and more than one document. Apply the limits from T005 to size, depth, and node count. Test an alias bomb and deep nesting (FR-047, FR-089). Depends on T005, T006, and T008.
- [X] T010 [P] Define the `Variable` and `Environment` types in `crates/apiman-core/src/variables/environment.rs`. Follow these fields in `data-model.md`: `Variable.name`, `Variable.value`, `Variable.secret`, `Variable.disabled`, and the content of `Environment`. Add the client certificates of the environment. Write a manual `Debug` that shows `[REDACTED]` for values.
- [X] T011 Implement `PathAccess` in `crates/apiman-core/src/collection/mod.rs`. It makes a path canonical and returns `CoreError::OutsideCollection` for a path outside the root, unless the caller permits the path. It is empty by default (FR-088). Depends on T006.

**Checkpoint**: The parser reads `en.yml` in a unit test. All story phases can use the shared types.

---

## Phase 3: User Story 1 - Build an Isolated Workspace (Priority: P1) 🎯 MVP

**Goal**: The two crates build, and tests protect the crate boundaries.

**Independent Test**: Run `cargo test --workspace --test boundaries`. Examine `cargo tree` for each crate.

- [X] T012 [P] [US1] Add `[profile.release]` with `lto = true`, `codegen-units = 1`, and `strip = true` in `Cargo.toml`. Run `cargo build --release --workspace` (FR-003).
- [X] T013 [P] [US1] Write `crates/apiman-core/tests/boundaries.rs`. Run `cargo tree -p apiman-core --edges normal --prefix none --offline --locked` with the `CARGO` variable. Compare the direct dependencies with the plan table. Reject network, protocol, TUI, and async runtime crates in the full tree (FR-004, SC-004).
- [X] T014 [P] [US1] Write `crates/apiman-engine/tests/boundaries.rs` with the same method. Reject TUI crates and `apiman-proto-*` crates (FR-005, SC-005). Run `cargo tree` with `--edges normal,features`. Confirm that the `net`, `rt`, `process`, and `full` Tokio features are off (FR-006).

**Checkpoint**: User Story 1 is complete. The quality checks pass for both crates.

---

## Phase 4: User Story 2 - Implement Protocol Traits Without Core Changes (Priority: P1)

**Goal**: A protocol author can write and register an executor without core edits.

**Independent Test**: Run `cargo test -p apiman-engine --test registry`. A fake protocol registers and runs.

### Implementation for User Story 2

- [X] T015 [US2] Implement `ProtocolKind` in `crates/apiman-core/src/protocol.rs`. Follow the `ProtocolKind` rules in `data-model.md`. An invalid custom identifier returns `CoreError::InvalidProtocolKind` (FR-010, FR-011).
- [X] T016 [US2] Implement the request types in `crates/apiman-core/src/request.rs`. Depends on T008, T010, and T015 (FR-012 to FR-017).
  - Follow these fields in `data-model.md`: `RequestModel.name`, `RequestModel.protocol`, `RequestModel.folder_path`, `RequestModel.headers`, `RequestModel.payload`, `RequestModel.tags`, `RequestModel.variables`, `RequestModel.assertions`, `RequestModel.captures`, and `RequestModel.options`.
  - Follow the defaults of these fields in `data-model.md`: `RequestOptions.timeout`, `RequestOptions.max_redirects`, `RequestOptions.use_system_proxy`, `RequestOptions.use_cookie_jar`, `RequestOptions.ca_path`, `RequestOptions.use_default_trust_store`, `RequestOptions.client_certificates`, and `RequestOptions.allow_insecure_tls`.
  - Follow these fields in `data-model.md`: `Assertion.expression`, `Assertion.operator`, `Assertion.value`, `Assertion.disabled`, `Capture.variable`, `Capture.expression`, `Capture.disabled`, `Header.name`, `Header.value`, `Header.disabled`, and the content of `ClientCertificate`.
  - Hide the certificate passphrase, the header values, and the payload in `Debug` output.
- [X] T017 [P] [US2] Implement `ResponseBodyWriter`, `ResponseBody`, and `ResponseModel` in `crates/apiman-core/src/response.rs` with the signatures from `contracts/core-api.md`. Follow the `ResponseBody` state rules in `data-model.md` and R9. Follow these fields in `data-model.md`: `ResponseModel.status`, `ResponseModel.headers`, `ResponseModel.elapsed`, `ResponseModel.byte_size`, and `ResponseModel.body` (FR-018, FR-024 to FR-027, FR-090, FR-091). Depends on T006.
- [X] T018 [US2] Add `BoxFuture`, `ProtocolExecutor`, `ExecutionContext`, `ProtocolUiDescriptor`, `TabDescriptor`, `FieldDescriptor`, and `EditorHint` to `crates/apiman-core/src/protocol.rs`. Use the signatures from `contracts/core-api.md` and R7. Write the executor rules from the contract as API documentation, with the drop rule and the FR-115 rule (FR-019 to FR-023). Depends on T016 and T017.
- [X] T019 [P] [US2] Implement `EngineError` in `crates/apiman-engine/src/error.rs` with the variants and keys from the table in `contracts/engine-api.md`. Add a `KEYS` constant and an exhaustive `match`, as in T006 (FR-066).
- [X] T020 [US2] Implement `ExecutorRegistry` in `crates/apiman-engine/src/registry.rs` with the signatures from `contracts/engine-api.md`. A missing kind returns `UnregisteredProtocol`. A second registration returns `DuplicateProtocol` (FR-068 to FR-070). Depends on T018 and T019.

### Tests for User Story 2

- [X] T021 [P] [US2] Write `crates/apiman-core/tests/response_body.rs`. Test sizes at the limit, 1 byte above the limit, and with many chunks. Test file deletion on drop, the selected directory, and mode `0600` on Unix (SC-010).
- [X] T022 [P] [US2] Write a fake `ProtocolExecutor` in `crates/apiman-engine/tests/support/mod.rs`. It returns scripted responses, records each received request, and can wait without an end. For an unsupported authentication type, it returns `CoreError::Protocol` and records no sent request (FR-115). Write `crates/apiman-engine/tests/registry.rs` with a custom `ProtocolKind`, a fake descriptor, a duplicate registration, and a missing kind.

**Checkpoint**: A fake protocol registers. `apiman-core` needs no edits for it.

---

## Phase 5: User Story 3 - Load Collections Lazily and Write YAML Safely (Priority: P2)

**Goal**: The loader scans quickly, opens one file at a time, and never damages a file.

**Independent Test**: Run `cargo test -p apiman-core --test scan --test write --test schema`.

### Fixtures for User Story 3

- [X] T023 [P] [US3] Download the official schema to `crates/apiman-core/tests/fixtures/opencollection.schema.json`. R16 gives the repository, commit, and file. Verify the SHA-256 value from R16 before you commit the file. Record the source, commit, and checksum in `crates/apiman-core/tests/fixtures/README.md`.
- [X] T024 [P] [US3] Create sample collections in `crates/apiman-core/tests/fixtures/`. The `sample/` collection contains no comments and no unknown fields. It has the four built-in protocols, nested folders, two environments, and every section that this feature does not use. The `unknown-fields/` collection has unknown fields at several depths. The `comments/` collection has comments. Use the Bruno layout from the assumptions in `spec.md`.

### Implementation for User Story 3

- [X] T025 [US3] Write the static key table in `crates/apiman-core/src/yaml/schema.rs` (R4). Use the "Canonical key order" table in `data-model.md` for the listed mappings. Use the schema order for other mappings. Accept the keys of all `oneOf` variants. Treat `extensions` as free-form data. Add a function that finds unknown keys and returns one `FileWarning` with the file path and field path for each key (FR-113). Depends on T009 and T023.
- [X] T026 [US3] Implement the emitter in `crates/apiman-core/src/yaml/emit.rs` with the rules in R5. Sort keys with the table from T025. Put unknown keys last, in source order. A write and a new parse give an equal tree (FR-040, FR-041, FR-086, FR-114). Depends on T025.
- [X] T027 [US3] Add the environment file reader to `crates/apiman-core/src/variables/environment.rs`. Convert a `Node` tree into the `Environment` type. Follow `Variable.value` in `data-model.md` for variants and `Variable.secret` in `data-model.md` for missing values. Return `warning.environment_option_unsupported` for `extends` and `externalSecrets` (R18). Depends on T010 and T025.
- [X] T028 [P] [US3] Implement the lazy scan in `crates/apiman-core/src/collection/scan.rs`. Follow the scan rules in `data-model.md` and these fields: `Collection.root` and `Collection.items` in `data-model.md`, and the content of `IndexItem` in `data-model.md`. Read each file as a stream and stop at the end of `info`. Discard sections that come first. Do not follow directory links. Accept a file link only when the target is inside the collection. Apply the directory depth limit. Test the byte count with a counting reader: at most one 1 KiB block after `info` (FR-033, FR-034, FR-036, FR-037, FR-087, FR-088, FR-098). Depends on T005, T009, T011, and T015.
- [X] T029 [US3] Implement the read side of `RequestDocument` in `crates/apiman-core/src/collection/document.rs`. Depends on T016 and T025.
  - Follow these fields in `data-model.md`: `RequestDocument.path`, `RequestDocument.tree`, `RequestDocument.model`, `RequestDocument.warnings`, and `RequestDocument.fingerprint`.
  - Create the typed view for all four protocols. For gRPC, use the `metadata` key as `RequestModel.headers` in `data-model.md` requires. An incorrect type in a known field returns `CoreError::InvalidField`.
  - Read captures from `set-variable` actions, as the `Capture` section in `data-model.md` defines.
  - Add a public `tree()` function. The engine uses it to find scripts, unsupported actions, and missing settings.
  - Add the `Defaults` type from `contracts/core-api.md` for `opencollection.yml` and `folder.yml`: headers, authentication, variables, settings, proxy toggle, and client certificates.
- [X] T030 [US3] Implement `Collection` in `crates/apiman-core/src/collection/mod.rs` with the signatures from `contracts/core-api.md`. Follow `Collection.cache` in `data-model.md` and the item states. A deleted file returns `CoreError::NotFound`. Add `defaults` and `folder_defaults`, which parse a file on the first call and return its errors. Find an environment by its file name. Return a warning for the explicit proxy configuration (R18). An unknown environment returns `CoreError::UnknownEnvironment` (FR-038, FR-039). Depends on T027, T028, and T029.
- [X] T031 [US3] Add `new` and `set_model` to `crates/apiman-core/src/collection/document.rs`. Merge only the model fields that changed into the tree. Do not add default settings that the file lacks. Do not write the fields that have the source "Run time only" in the `RequestOptions` table of `data-model.md`. Keep all unused sections and unsupported actions (FR-084, FR-085, FR-114). Depends on T029.
- [X] T032 [P] [US3] Implement `prepare` and `commit` in `crates/apiman-core/src/collection/write.rs` with the steps in R6. Use a unique `.apiman-*.tmp` file in the target directory, `sync_all`, and a rename. Check the fingerprint and then the comments immediately before the rename. A new file must not replace an existing target. Keep the permissions of the old file. A drop of the prepared write deletes the temporary file (FR-042 to FR-046, FR-103 to FR-105). Depends on T009 and T026.
- [X] T033 [US3] Add `save` to `crates/apiman-core/src/collection/document.rs` with `WriteOptions` and `WriteOutcome` from `contracts/core-api.md`. Follow the result table of `RequestDocument` in `data-model.md`. A custom `ProtocolKind` returns `CoreError::UnsupportedProtocol`. A new or changed value of a `secret: true` variable returns `CoreError::SecretValue`, and the error does not contain the value (FR-120). After a write, set a new value for `RequestDocument.fingerprint` in `data-model.md`. Depends on T031 and T032.

### Tests for User Story 3

- [X] T034 [P] [US3] Write `crates/apiman-core/tests/scan.rs`. Create 500 request files with large bodies and invalid YAML after `info`. The scan returns 500 items without an error, which proves that it reads no bodies (SC-006). Test an empty directory, a damaged `info` section, a `.bru` file, a temporary file, an outside link, sort order, a deleted file, `open`, and `unload`. Test `defaults`, `folder_defaults`, and `environment` with a damaged file, a missing file, and a name with a path separator.
- [X] T035 [P] [US3] Write `crates/apiman-core/tests/schema.rs`. Verify the checksum of the schema copy. Compare the key table from T025 with the schema. Validate each written `sample/` file against the schema definition for its type (FR-035, SC-009). Edit one header, save the file, and prove that every unused section stays equal (SC-014).
- [X] T036 [P] [US3] Write `crates/apiman-core/tests/write.rs`. Test identical bytes across repeated writes (SC-007). Drop a prepared write before `commit` and prove that the target and the directory stay clean (SC-008). Test comment loss, a changed target, a deleted target, and both permissions in `WriteOptions`. Test an unchanged model, an existing target for a new file, file permissions, and unknown fields. Test that a write with a new secret value fails and the file stays intact (FR-120).

**Checkpoint**: The loader and the writer work on a real directory without the engine.

---

## Phase 6: User Story 4 - Redact Secrets and Sanitize Untrusted Text (Priority: P2)

**Goal**: Secrets and control codes cannot reach a log or a report. Variables resolve in a safe order.

**Independent Test**: Run `cargo test -p apiman-core --test redaction --test variables`.

### Implementation for User Story 4

- [X] T037 [P] [US4] Implement `sanitize` and `sanitize_multiline` in `crates/apiman-core/src/sanitize.rs`. Escape C0, DEL, C1, and Unicode direction overrides as `\u{1b}`. Return borrowed text when nothing changes (R12, FR-055).
- [X] T038 [P] [US4] Implement `Redactor` in `crates/apiman-core/src/redact.rs`. Follow the "Redaction rules" section in `data-model.md` and R12. Add a constructor that accepts custom header names, secret values, and length-limited values. Add a function that adds a captured value later. Add the percent-encoded form and the escaped JSON form of each value. Use one `aho-corasick` pass and merge the matches that overlap (FR-048 to FR-053, FR-119).
- [X] T039 [P] [US4] Implement the `.env` parser in `crates/apiman-core/src/variables/dotenv.rs` (R11). Support comments, quotes, and the `export` prefix. Do not expand variables. Check the path with `PathAccess` and apply the size limit. The `DotenvSyntax` error contains only the path and the line number. Implement `load_dotenv` from `contracts/core-api.md` in the same file. Without a `dotEnvFilePath`, it uses the `.env` file in the collection root directory, if it exists. It resolves a relative `dotEnvFilePath` from the same directory and returns `CoreError::NotFound` for a missing file. `DotenvValues` hides its values in `Debug` output (FR-030, FR-088, FR-117, FR-118). Depends on T005, T010, and T011.
- [X] T040 [US4] Implement `VariableScopes` and `resolve` in `crates/apiman-core/src/variables/mod.rs`. Follow the scope table in `data-model.md` and R10. Follow `Variable.disabled` and `Variable.secret` in `data-model.md`. Add a constructor, a function that stores a captured value, and a function that returns the secret values for the redactor. These values include the caller overrides, as the "Redaction rules" section in `data-model.md` defines. Accept the permitted process variable names and a lookup function for the process environment. The function lets tests run without global state. A name without permission never reaches this function. Support `{{process.env.NAME}}` (FR-028, FR-029, FR-031, FR-032, FR-092, FR-093, FR-116). Depends on T010 and T039.
- [X] T041 [US4] Add `resolve_request` to `crates/apiman-core/src/variables/mod.rs`. Replace tokens in header names, header values, payload text, and assertion values. Also replace tokens in the passphrase and the file paths of each client certificate. Do not change mapping keys or expressions. Depends on T016 and T040.

### Tests for User Story 4

- [X] T042 [P] [US4] Write `crates/apiman-core/tests/redaction.rs`. Test each default header with mixed case and custom headers. Test overlapping secrets, a short secret with the `secret: true` flag, `.env` values of 5 and 6 characters, an empty secret, and clear-screen codes. Test the percent-encoded form and the escaped JSON form of a secret.
- [X] T043 [P] [US4] Write `crates/apiman-core/tests/variables.rs`. Test each adjacent pair in the scope order. Test a loop, the expansion limit, strict and non-strict modes, a disabled variable, and a token inside a captured value. Test that a process variable needs both the `secret: true` flag and the permission of the caller. Test the `ProcessVariableNotPermitted` error. Test `load_dotenv` with the default file, without a file, with a relative path, with a missing path, and with an outside path.

**Checkpoint**: The redactor, sanitizer, and resolver work without the engine. T062 tests redaction in reports.

---

## Phase 7: User Story 5 - Resolve User-Facing Text Through i18n (Priority: P2)

**Goal**: Every key resolves to English text, and a lookup does not allocate.

**Independent Test**: Run `cargo test -p apiman-core --test i18n --test i18n_alloc`.

- [X] T044 [US5] Implement `I18nCatalog` and `LocaleSource` in `crates/apiman-core/src/i18n.rs` with the signatures from `contracts/core-api.md`. Follow the `I18nCatalog` rules in `data-model.md`. Embed `i18n/en.yml` with `include_str!` and parse it with the parser from T009. Do not use argument text as a new template in `format` (FR-058 to FR-065).
- [X] T045 [P] [US5] Write `crates/apiman-core/tests/i18n.rs`. Use a small secondary catalog in the test. Test the fallback to English, the fallback to the key, an unknown locale `zz`, and argument text that contains `{name}`. Prove that the source gets no call for `en`. Prove that the catalog contains each key in `CoreError::KEYS` and the four warning keys (FR-067).
- [X] T046 [P] [US5] Write `crates/apiman-core/tests/i18n_alloc.rs` with a counting global allocator. Permit `unsafe_code` only in this file. Keep one test in the file, so that no other test allocates. Prove zero allocations for a hit, an English fallback, and a missing key (SC-012).
- [X] T047 [P] [US5] Add a unit test to `crates/apiman-engine/src/error.rs`. It proves that the English catalog contains each key in `EngineError::KEYS` (FR-067). Depends on T019 and T044.

**Checkpoint**: Each error and warning has English text.

---

## Phase 8: User Story 6 - Run Multi-Step Collections Headlessly (Priority: P3)

**Goal**: An application runs a collection with a library call and gets a redacted report.

**Independent Test**: Run `cargo test -p apiman-engine`. A fake executor runs a collection with many steps.

### Implementation for User Story 6

- [X] T048 [P] [US6] Implement `CancelToken` in `crates/apiman-engine/src/cancel.rs` with `tokio::sync::watch` (R8). Add an internal future that completes after a cancellation, also when the cancellation came first (FR-109).
- [X] T049 [P] [US6] Implement `RunOptions` and `RunTarget` in `crates/apiman-engine/src/options.rs`. Follow the defaults of these fields in `data-model.md`: `RunOptions.environment`, `RunOptions.overrides`, `RunOptions.process_variables`, `RunOptions.stop_on_failure`, `RunOptions.timeout`, `RunOptions.ram_limit`, `RunOptions.strict_variables`, `RunOptions.skip_all_headers`, `RunOptions.sensitive_headers`, `RunOptions.temp_dir`, `RunOptions.tls`, and `RunOptions.use_cookie_jar`. Hide the override values in `Debug` output (FR-072).
- [X] T050 [P] [US6] Implement the path language in `crates/apiman-engine/src/expression.rs` with the grammar in `contracts/assertion-expressions.md`. Parse the JSON body at most one time for each step. A body on disk returns `BodyExceedsRamLimit`, and the code does not call `reader()`. Add the conversion of a value to captured text (FR-075, FR-106 to FR-108).
- [X] T051 [US6] Implement the operators in `crates/apiman-engine/src/assertion.rs` with the rules in `contracts/assertion-expressions.md`. Convert the expected text, compare header text, and use `regex-lite` for `matches`. Follow `Assertion.operator` and `Assertion.disabled` in `data-model.md`. Each failure contains an i18n key (FR-076, FR-101, FR-102). Depends on T050.
- [X] T052 [P] [US6] Implement the report types in `crates/apiman-engine/src/report/mod.rs`. Depends on T037 and T038 (FR-054, FR-056, FR-078, FR-079, FR-094, FR-095).
  - Follow these fields in `data-model.md`: `RunReport.schema_version`, `RunReport.name`, `RunReport.status`, `RunReport.started_at`, `RunReport.duration_ms`, `RunReport.summary`, `RunReport.warnings`, and `RunReport.steps`.
  - Follow these fields in `data-model.md`: `StepResult.name`, `StepResult.path`, `StepResult.protocol`, `StepResult.status`, `StepResult.response`, `StepResult.assertions`, `StepResult.captures`, `StepResult.warnings`, `StepResult.error`, and the content of `Summary`.
  - Follow these fields in `data-model.md`: `ResponseSummary.status_code`, `ResponseSummary.duration_ms`, `ResponseSummary.byte_size`, `ResponseSummary.headers`, and `ResponseSummary.body_on_disk`.
  - Follow these fields in `data-model.md`: `AssertionResult.expression`, `AssertionResult.operator`, `AssertionResult.expected`, `AssertionResult.actual`, `AssertionResult.passed`, `AssertionResult.error`, `CaptureResult.variable`, `CaptureResult.passed`, and `CaptureResult.error`.
  - Redact each text field after a step, also the error arguments. Keep up to 4,096 characters of `AssertionResult.actual`, as `data-model.md` defines.
  - Add a final pass that redacts, sanitizes, and then shortens `AssertionResult.actual` in `data-model.md` (R12). Events use a copy with the same three steps.
  - Calculate the run status and the summary with the "Status rules" section in `data-model.md`.
- [X] T053 [US6] Implement `RunEvent` in `crates/apiman-engine/src/event.rs` with the variants from `contracts/engine-api.md` (FR-083). Depends on T052.
- [X] T054 [P] [US6] Implement inheritance in `crates/apiman-engine/src/inherit.rs` with the table in `contracts/engine-api.md` and R17. Use the defaults from T030. Read the raw `settings` node with `RequestDocument::tree()`, because `RequestOptions` cannot show that a field is missing. Only `auth: inherit` inherits. Set `RequestOptions.use_system_proxy` and `RequestOptions.client_certificates` from `data-model.md` with the same table (FR-014, FR-015, FR-099).
- [X] T055 [P] [US6] Implement `to_json` in `crates/apiman-engine/src/report/json.rs` with the rules in `contracts/report-formats.md` and `contracts/run-report.schema.json` (FR-080). Depends on T044 and T052.
- [X] T056 [P] [US6] Implement `to_junit_xml` in `crates/apiman-engine/src/report/junit.rs` with the table in `contracts/report-formats.md`. Escape XML text and attributes. Remove characters that XML 1.0 forbids (R15, FR-081). Depends on T044 and T052.
- [X] T057 [US6] Implement `RunControl`, `SingleRun`, and `run_request` in `crates/apiman-engine/src/runner.rs`. Do steps 4 to 9 of the step sequence in `contracts/engine-api.md`. Give `RunOptions.ram_limit` and `RunOptions.temp_dir` from `data-model.md` to the executor. Copy `RunOptions.tls` and `RunOptions.use_cookie_jar` from `data-model.md` into the request options. Calculate the timeout as `RunOptions.timeout` in `data-model.md` requires, and write it to the request options. Drop the request future after a timeout or a cancellation. A timeout gives a step with the status `error`. Add the resolved certificate passphrases to the redactor. Add each captured value to the scopes and to the redactor (FR-017, FR-073, FR-074, FR-096, FR-097, FR-110). Depends on T020, T041, T048, T049, T051, and T053.
- [X] T058 [US6] Implement `run` in `crates/apiman-engine/src/runner.rs`. Do the full step sequence in `contracts/engine-api.md` for a collection, a folder, or a request, in index order. Load the environment one time, and load the `.env` values one time with `load_dotenv` from T039. Build `VariableScopes` from the captured values, overrides, request, folders, environment, `.env` values, and collection. An error from the collection file, the environment file, or `load_dotenv` stops the run before the first step. `run` returns this error in `EngineError::Core` (FR-118). A damaged `folder.yml` gives the status `error` to each step in that folder. Open each file immediately before its step, and unload it after the step if the caller did not open it earlier. A damaged file or a missing executor gives a step with the status `error`. Mark the remaining steps as `skipped` after a cancellation or `stop_on_failure`. Return `EngineError` only when the run cannot start (FR-071, FR-077, FR-098, FR-111, FR-112). Depends on T030, T039, T054, and T057.
- [X] T059 [US6] Record warnings in `crates/apiman-engine/src/runner.rs`. Copy the warnings of the collection, folder, and environment files into `RunReport.warnings` in `data-model.md`. Copy the request file warnings into `StepResult.warnings` in `data-model.md`. Add `warning.script_not_run` and `warning.action_unsupported` from the document tree (FR-100). Depends on T058.

### Tests for User Story 6

- [X] T060 [US6] Add a sample collection builder to `crates/apiman-engine/tests/support/mod.rs`. It writes a collection to a temporary directory. The collection has a login step, a step that uses the captured token, and a nested folder. It also has an environment without `dotEnvFilePath` and a `.env` file in the root directory. Depends on T022 and T059.
- [X] T061 [P] [US6] Write `crates/apiman-engine/tests/run.rs` (SC-013). Test step order, a captured value in step 2, all assertion targets, `stop_on_failure`, and the inheritance rules. Test a body on disk, an unregistered protocol, an empty folder, a script warning, an unknown operator, and the event order. Test a run with the default `.env` file and a run without it (FR-117). Test a relative `dotEnvFilePath` and a missing `dotEnvFilePath` target (FR-118). Prove that the executor receives the custom CA, the cookie jar toggle, the proxy toggle, and the client certificates. Test the timeout with a request value, a run value, both values, and no value. Test a damaged `opencollection.yml`, `folder.yml`, and environment file.
- [X] T062 [P] [US6] Write `crates/apiman-engine/tests/redaction.rs` (SC-011). Put secrets in headers, URLs, assertion values, executor errors, and captured values. Prove that the JSON, the XML, and all events contain no secret. Test `skip_all_headers`, custom header names, caller overrides, and a certificate passphrase. Test a secret that crosses character 256 of `actual`. For a value that a later step captures, examine only the JSON and the XML.
- [X] T063 [P] [US6] Write `crates/apiman-engine/tests/cancel.rs` with paused Tokio time. Test a cancellation before the first step, a cancellation during a step, and a timeout. Prove that the engine drops the active future and keeps the completed results.
- [X] T064 [P] [US6] Write `crates/apiman-engine/tests/reports.rs`. Validate the JSON against `specs/001-core-engine-foundation/contracts/run-report.schema.json` with `jsonschema`. Parse the XML with `roxmltree`. Test Unicode text, control codes, each step status, and the count rules in `contracts/report-formats.md`. Test a damaged request file with an unknown protocol.

**Checkpoint**: All six user stories work. Both report formats are valid.

---

## Phase 9: Polish & Cross-Cutting Concerns

**Purpose**: Complete the documentation and verify the full feature.

- [X] T065 [P] Write crate documentation in `crates/apiman-core/src/lib.rs` and `crates/apiman-engine/src/lib.rs`. Add one compiled example that embeds the engine. Do not print from the example (FR-082).
- [X] T066 [P] Update `README.md` with the project purpose, the two crates, the required Rust version, and the quality commands. Use ASD-STE100 rules.
- [X] T067 [P] Add an ignored timing test to `crates/apiman-core/tests/scan.rs`. It scans 500 files of 200 KB each. Run it in a release build and confirm a time of less than 100 ms.
- [X] T068 Run `cargo +1.88 test --workspace --locked`. Correct each dependency version in `Cargo.toml` that needs a newer compiler.
- [X] T069 Do all steps in `specs/001-core-engine-foundation/quickstart.md`, with the manual write check. Correct each difference between the result and the guide.

---

## Dependencies & Execution Order

### Phase Dependencies

```text
Phase 1 Setup
├── Phase 3 US1
└── Phase 2 Foundational
    ├── Phase 7 US5 (T047 also needs T019 from US2)
    └── Phase 4 US2
        ├── Phase 5 US3
        └── Phase 6 US4
US2 + US3 + US4 + US5 --> Phase 8 US6 --> Phase 9 Polish
```

### User Story Dependencies

- **US1 (P1)**: It needs only Phase 1.
- **US2 (P1)**: It needs Phase 2.
- **US3 (P2)**: It needs Phase 2, and T015 and T016 from US2.
- **US4 (P2)**: It needs Phase 2, and T016 from US2. It does not need US3.
- **US5 (P2)**: It needs Phase 2. Only T047 needs US2.
- **US6 (P3)**: It needs all other stories, as the specification states.

### Within Each User Story

- Do the tasks in ID order. A `Depends on` note gives the exact prerequisites.
- T016 and T018 to T020 are the longest chain in US2.
- T025, T029, T031, and T033 are the longest chain in US3.
- T052, T053, T057, T058, and T059 are the longest chain in US6.

### Parallel Opportunities

- Phase 1: T003 and T004
- Phase 2: T005, T006, T007, T008, and T010. Then T009 and T011.
- US1: All three tasks, also in parallel with Phase 2
- US2: T017 and T019 in parallel with T015 and T016. Then T021 and T022.
- US3: T023 and T024. T028 in parallel with T025 to T027. T032 in parallel with T029 to T031, after T026. Then T034 to T036.
- US4: T037, T038, and T039. Then T042 and T043.
- US5: T045, T046, and T047
- US6: T048, T049, T050, T052, and T054. T055 and T056 after T052. Then T061 to T064.
- After T016, US3, US4, and US5 can continue in parallel.

---

## Parallel Examples

```bash
# User Story 1
Task: "T012 Add the release profile in Cargo.toml"
Task: "T013 Write crates/apiman-core/tests/boundaries.rs"
Task: "T014 Write crates/apiman-engine/tests/boundaries.rs"

# User Story 2, after Phase 2
Task: "T015 and T016: ProtocolKind, then the request types"
Task: "T017 Implement crates/apiman-core/src/response.rs"
Task: "T019 Implement crates/apiman-engine/src/error.rs"

# User Story 3, after T033
Task: "T034 Write crates/apiman-core/tests/scan.rs"
Task: "T035 Write crates/apiman-core/tests/schema.rs"
Task: "T036 Write crates/apiman-core/tests/write.rs"

# User Story 4
Task: "T037 Implement crates/apiman-core/src/sanitize.rs"
Task: "T038 Implement crates/apiman-core/src/redact.rs"
Task: "T039 Implement crates/apiman-core/src/variables/dotenv.rs"

# User Story 5, after T044
Task: "T045 Write crates/apiman-core/tests/i18n.rs"
Task: "T046 Write crates/apiman-core/tests/i18n_alloc.rs"
Task: "T047 Add the key test to crates/apiman-engine/src/error.rs"

# User Story 6, after T060
Task: "T061 Write crates/apiman-engine/tests/run.rs"
Task: "T062 Write crates/apiman-engine/tests/redaction.rs"
Task: "T063 Write crates/apiman-engine/tests/cancel.rs"
Task: "T064 Write crates/apiman-engine/tests/reports.rs"
```

---

## Implementation Strategy

### MVP First

1. Complete Phase 1 and Phase 3. This is the smallest result: an isolated workspace (US1).
2. Complete Phase 2 and Phase 4. Protocol authors can then start their work (US2).
3. Stop and run the independent test of each story.

US1 alone gives no function to a user. US1 and US2 together are the first useful increment.

### Incremental Delivery

1. Add US3. Other code can then load and save collections.
2. Add US4. Text output is then safe.
3. Add US5. Each error then has English text.
4. Add US6. Applications can then run collections and export reports.
5. Complete Phase 9.

### Notes

- Create one commit for each task or for each small group of related tasks.
- Stop at a checkpoint to validate a story.
- If a task needs a public function that the contracts do not contain, update the contract in the same commit.
  T038 and T040 need such functions.

## Phase 10: Convergence

- [X] T070 CRITICAL: Remove the English limit names from the error arguments of `apiman-core`. Examples are `file size`, `directory depth`, `nodes`, and `expansions`. Use a translation key for each limit, and keep the text in `en.yml` per Constitution III and FR-057 (contradicts)
- [X] T071 Record a step with the status `error` for each folder that the scan cannot read or that exceeds the depth limit. The run of such a folder now returns `passed` with zero steps. Add a test to `crates/apiman-engine/tests/run.rs` per FR-071 and FR-078 (partial)
- [X] T072 Put into `RunReport.warnings` only the warnings of the files that apply to the current run. A `Collection` now keeps the warnings of earlier runs, also of other environments. Add a test per data-model: `RunReport` (contradicts)
- [X] T073 Report an incorrect type in the default settings of `folder.yml` or `opencollection.yml` with the path of that file. The error now names the request file. Also reject a protocol section of `settings` that is not a mapping per spec: Edge Cases, incorrect type in a known field (partial)
- [X] T074 Keep the description and the unknown keys of a header, variable, assertion, or capture that the caller renames. A save now drops them. Add a test to `crates/apiman-core/tests/write.rs` per FR-084 and FR-114 (partial)
- [X] T075 Prevent a full response body in `AssertionResult.actual`. A `res.body` assertion now puts a body of 256 characters or less into the report. Omit the value for this target, or amend FR-095 with maintainer approval per FR-095 (contradicts)
