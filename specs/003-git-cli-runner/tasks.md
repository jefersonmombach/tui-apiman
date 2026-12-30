---

description: "Task list for the Git wrapper and the headless CLI runner"
---

# Tasks: Git Wrapper and Headless CLI Runner

**Input**: Design documents from `/specs/003-git-cli-runner/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/](./contracts/)

**Tests**: The specification requires automated tests (FR-065, SC-004 to SC-018). This list contains them.

**Organization**: Each user story has one phase. The phases follow the implementation order of the plan. Each phase ends
with a checkpoint.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: The task can run in parallel with adjacent `[P]` tasks. It changes different files.
- **[Story]**: The user story of the task, for example `[US1]`.
- The text `data-model.md` identifies [data-model.md](./data-model.md). It is the source for field rules.
- The text `R1` to `R15` identifies a decision in [research.md](./research.md).
- The names `cli.md`, `git-api.md`, `engine-changes.md`, and `i18n-keys.md` identify files in [contracts/](./contracts/).

## Rules for Every Task

- Section XI of the constitution applies to each task. Run these commands before you complete a task (FR-005, FR-008,
  SC-001, SC-002, SC-018):
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo clippy -p apiman-cli --all-targets --no-default-features -- -D warnings`
  - `cargo clippy -p apiman-cli --all-targets --no-default-features --features http -- -D warnings`
  - `cargo test --workspace`
  - `cargo test -p apiman-cli --no-default-features`
- A task that adds code also adds unit tests in the same source file.
- An integration test task comes after the code that it tests. A commit with failing tests would break section XI.
- If a later task uses an internal item first, mark the item with `#[cfg_attr(not(test), expect(dead_code))]`. The later
  task removes the mark.
- Add each dependency in the task that uses it first. Put the version in `[workspace.dependencies]` and only the
  features of the plan in the crate. Then run `cargo +1.88 check --workspace --all-targets --locked`. Commit `Cargo.lock`.
- Write all text in English (FR-007). Put user-facing text only in `crates/apiman-core/i18n/en.yml` (FR-064).
- Do not use `unsafe` code or the `print` macros. Do not send telemetry data (FR-066).
- Do not change the signatures of `ProtocolExecutor` and `ProtocolUiDescriptor` (FR-068).
- Bind each test server to the loopback interface and port 0. Use no other network.
- If a task changes a contract, update the contract in the same commit.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Create the binary crate and its module files.

- [X] T001 In `Cargo.toml`, add `crates/apiman-cli` to `members`, set `default-members = ["crates/apiman-cli"]`, and add `apiman-proto-http` to `[workspace.dependencies]`. Create `crates/apiman-cli/Cargo.toml` with the shared package fields, the workspace lints, and a `[[bin]]` entry with the name `apiman`. Add the features of FR-003, the dependencies `apiman-core` and `apiman-engine`, and the optional dependency `apiman-proto-http`. Create `crates/apiman-cli/src/main.rs` with an empty `main` function (FR-001, FR-002, FR-003, FR-069).
- [X] T002 Declare all modules of the plan tree as private modules in `crates/apiman-cli/src/main.rs`. Create each module file in `crates/apiman-cli/src/` with one module comment. Depends on T001.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Extend `apiman-core` and `apiman-engine` with the new run options. Each default keeps the current behavior.

**⚠️ CRITICAL**: User Stories 2 to 5 need this phase. User Story 1 does not need it.

- [X] T003 [P] Add the type `CallerCertificate` to `crates/apiman-core/src/request.rs`. Follow `CallerCertificate.certificate` and `CallerCertificate.private_key` in `data-model.md`. Add the field `RequestOptions.caller_certificate` with the rule in `data-model.md`. The default is `None`. The resolver in `crates/apiman-core/src/variables/mod.rs` must not replace variables in these paths (R11).
- [X] T004 [P] Add `load_dotenv_file` and `DotenvValues::merge` to `crates/apiman-core/src/variables/dotenv.rs` with the signatures of `engine-changes.md`. Move the read, size, and UTF-8 steps of `load_dotenv` into one private function that both loaders use (FR-034, FR-076).
- [X] T005 [P] Add `Collection::environment_from_file` to `crates/apiman-core/src/collection/mod.rs` with the signature and rules of `engine-changes.md`. Use `write::read_limited`, but do not use `PathAccess`. A missing file gives `error.file.not_found`. A unit test confirms that a path inside the file still obeys the collection rules (R10, FR-082).
- [X] T006 [P] Move `translate` from `crates/apiman-engine/src/report/json.rs` to the public function `Message::translate` in `crates/apiman-engine/src/report/mod.rs`. Use it in `report/json.rs` and `report/junit.rs`. The report text must not change (R12).
- [X] T007 Add the new fields to `crates/apiman-engine/src/options.rs`, also in `Default` and `Debug`. Follow `RunOptions.environment_file`, `RunOptions.dotenv_file`, `RunOptions.max_redirects`, `RunOptions.use_system_proxy`, and `TlsOptions.client_certificate` in `data-model.md` (FR-067). Depends on T003.
- [X] T008 Apply the new options in `crates/apiman-engine/src/inherit.rs` and `crates/apiman-engine/src/runner.rs` with the "Option" table of `engine-changes.md`. The mask for header assertions is not part of this task. T032 adds it. Depends on T004, T005, and T007.
  - In `Inherited::apply`, select the lower redirect limit only when a file sets a limit. Otherwise, use the caller value or the default value (FR-079, R10).
  - In `run_request`, use the lower value of the model and the option.
  - In `Shared::load`, read the caller environment file and then the caller `.env` file. An error prevents the start of the run.
  - Turn off the proxy when the collection or the caller turns it off.
  - Set `caller_certificate` and clear `client_certificates` before the variables are resolved. An undefined variable in an unused certificate thus causes no error (FR-083).
- [X] T009 Extend `crates/apiman-engine/tests/run.rs`. Depends on T008. Test these items:
  - Each default value, which keeps the current behavior
  - The redirect limit with a file value below and above the option, without a file value, and with `followRedirects: false`
  - The redirect limit in `run_request`
  - An environment file and a `.env` file outside the collection, a missing file, and an invalid file
  - The priority of equal names in the two `.env` files, and the redaction of both values
  - The proxy toggle, and the caller certificate that replaces the other certificates

**Checkpoint**: All existing tests pass. An engine caller can use each new option.

---

## Phase 3: User Story 2 - Build the CLI With Isolated Cargo Features (Priority: P1) 🎯 MVP

**Goal**: The `apiman` binary builds with each feature set. It shows help, shows the version, and rejects invalid
arguments.

**Independent Test**: Run `cargo test -p apiman-cli --test boundaries --test usage`. Build each feature set from the
quickstart guide.

### Implementation for User Story 2

- [X] T010 [P] [US2] Implement the registry function in `crates/apiman-cli/src/protocols.rs`. With the `http` feature, register one `HttpExecutor` and `HttpUiDescriptor` with `register_with_descriptor`. Without the feature, return an empty registry. No other source file names a protocol crate (FR-004).
- [X] T011 [P] [US2] Implement the locale selection in `crates/apiman-cli/src/locale.rs` with a `LocaleSource` that has no catalogs (R14). `--locale` has priority over `APIMAN_LOCALE`. The result contains the catalog and tells the caller if the locale has no catalog. Unit tests use a small secondary catalog (FR-063, FR-096).
  - Add the keys of "Usage errors", "Runtime errors", and "Warnings" in `i18n-keys.md` to `crates/apiman-core/i18n/en.yml`, with their English text. Also add the `cli.status.*` keys.
  - Add the constant `KEYS` with these keys, and use `#[cfg(test)]` for it. A unit test compares it in both directions with the `cli.*` keys of `en.yml` (FR-065, SC-012).
- [X] T012 [P] [US2] Implement the flag table and the parser in `crates/apiman-cli/src/args.rs` with `lexopt` (FR-025, R7). Depends on T003.
  - Create one static table with each flag of `cli.md`, its value name, and its help key.
  - Implement `Command` with the variants of `data-model.md`. Obey the "Commands" section of `cli.md` for flag positions, repeated flags, and `--`.
  - Implement `RunCommand` with a `Debug` output that shows no variable values. Follow `RunCommand.target`, `RunCommand.environment`, `RunCommand.variables`, `RunCommand.permitted_variables`, `RunCommand.reporter`, and `RunCommand.output` in `data-model.md`.
  - Follow `RunCommand.dotenv_file`, `RunCommand.ca_path`, and `RunCommand.client_certificate` in `data-model.md`. Follow `RunCommand.ignore_default_trust_store` in `data-model.md`.
  - Follow `RunCommand.timeout_ms`, `RunCommand.max_redirects`, and `RunCommand.max_ram_bytes` in `data-model.md`.
  - Implement `UsageError` with the rule of `data-model.md` and the keys of `i18n-keys.md`. Never show a `lexopt` error (FR-092).
  - Add a first pass that finds only `--locale`. It uses the flag table to skip the values of other flags. It ignores all errors.
  - Unit tests cover each flag and each usage error (FR-028, FR-041, FR-043, FR-074, FR-075, FR-078, FR-080).
- [X] T013 [P] [US2] Implement the main help and the run help in `crates/apiman-cli/src/help.rs` from the flag table. Add the `cli.help.*` texts to `crates/apiman-core/i18n/en.yml`. The main help contains the notice of FR-097. The help of `--var` recommends `--allow-env` or `--env-file`. Extend the key test in `src/locale.rs` with the help keys of the flag table (FR-026, FR-065). Depends on T011 and T012.
- [X] T014 [P] [US2] Implement the stream functions in `crates/apiman-cli/src/console.rs`. One function writes text to stdout. Two functions write an error line and a warning line to stderr with `cli.error.prefix` and `cli.warning.prefix`. Sanitize each argument. Return a write error to the caller, and never cause a panic (FR-050, FR-054). Depends on T011.
- [X] T015 [US2] Implement the call sequence in `crates/apiman-cli/src/app.rs` for `Help`, `Version`, and usage errors. Return the exit code from `src/main.rs`. No subcommand gives the main help and exit code 0 (FR-026, FR-027). A usage error writes its text and `cli.usage.hint` to stderr, with exit code 2 (FR-062). `--quiet` hides the warning about the locale. Until T022 adds the run, a valid `run` command gives `cli.error.runtime` and exit code 1. Depends on T013 and T014.

### Tests for User Story 2

- [X] T016 [P] [US2] Write `crates/apiman-cli/tests/boundaries.rs` with the method of `crates/apiman-engine/tests/boundaries.rs`. Test the trees of `--no-default-features` and `--no-default-features --features http` (SC-003, SC-004, FR-006, FR-010).
  - Reject direct dependencies that are not in the plan table.
  - Reject TUI crates, `openssl`, `openssl-sys`, `native-tls`, `git2`, and `libgit2-sys`. Permit `openssl-probe`.
  - Without features, reject each `apiman-proto-*` crate.
  - Reject the Tokio features `full`, `process`, and `rt-multi-thread`.
- [X] T017 [P] [US2] Create `crates/apiman-cli/tests/support/mod.rs` with a function that starts the real binary. It uses `env!("CARGO_BIN_EXE_apiman")` and null standard input. It removes `NO_COLOR`, `TERM`, `APIMAN_LOCALE`, and the proxy variables from the environment. Then write `crates/apiman-cli/tests/usage.rs`. Depends on T015. Test these items:
  - The help and version commands on stdout with exit code 0, and the notice about the terminal interface
  - Each usage error with exit code 2, an empty stdout, and an error on stderr
  - A `--var` value without an equals sign and an unexpected argument, which never appear in the output
  - `--locale` and `APIMAN_LOCALE` with an unknown locale, their priority, and the unchanged exit code

**Checkpoint**: Scenarios 1 and 2 of User Story 2 are complete. Scenario 3 needs the `run` command. T026 proves it.

---

## Phase 4: User Story 3 - Run Collections Headlessly in CI/CD (Priority: P1)

**Goal**: `apiman run` runs a collection, a folder, or a request file. It writes a report and returns the correct exit
code.

**Independent Test**: Run `cargo test -p apiman-cli --test run --test signals`. Then run
`cargo test -p apiman-cli --no-default-features`.

### Implementation for User Story 3

- [X] T018 [P] [US3] Implement `ResolvedTarget` of `data-model.md` in `crates/apiman-cli/src/target.rs`. Follow the "Target rules" of `cli.md` and R9 (FR-070, FR-071, FR-072).
  - For a file, resolve the links of the parent directory, but not of the file. For a directory, resolve all links.
  - Compare the path relative to the collection root with `IndexItem.path`.
  - If a target file has a scan error, return this error.
  - A directory that is not in the index gives `cli.error.no_requests`. A file that is not in the index gives `cli.error.not_a_request`.
- [X] T019 [P] [US3] Implement the signal thread in `crates/apiman-cli/src/signals.rs` with its own Tokio runtime (R8). Handle the interrupt signal, and also the termination signal on Unix. The first signal calls `CancelToken::cancel`. The second signal calls `std::process::exit(130)`. The start function returns only after the signal handlers are active (FR-094, FR-095).
- [X] T020 [P] [US3] Implement the text report in `crates/apiman-cli/src/report.rs` from `RunReport` with the layout and rules of "Text report" in `cli.md`. Add the `cli.report.*` texts to `crates/apiman-core/i18n/en.yml` and to `KEYS`. Use `Message::translate` for each message. Do not show the message of `error.assertion.failed`, because the assertion lines already show it. Add one function that gives the report text for each value of `--reporter`. It uses `to_json` and `to_junit_xml` of the engine (FR-051, FR-085).
- [X] T021 [US3] Implement the run call in `crates/apiman-cli/src/run.rs`. Depends on T010 and T018 (FR-029, FR-030).
  - Change `RunCommand` into `RunOptions` for `--env`, `--var`, `--env-file`, `--allow-env`, `--stop-on-failure`, `--timeout`, `--max-redirects`, and `--max-ram-bytes` (FR-032 to FR-038, FR-077).
  - Before the target step, check the files of `--env` and `--env-file`. Check the file type first, because an open call on a named pipe can block. Then open the file one time. An error uses `cli.error.flag_file` with the flag name (FR-081).
  - Call `CollectionRunner::run`. An engine error gives exit code 1. A report with zero steps gives `cli.error.no_requests` and no report (FR-073).
- [X] T022 [US3] Connect the `run` command in `crates/apiman-cli/src/app.rs`, and remove the temporary error of T015. Follow the "Check order" of `cli.md`. Depends on T019, T020, and T021.
  - Start the signal thread before the collection scan. Run the engine on a current-thread Tokio runtime with all enabled drivers. End it with `shutdown_background`.
  - Write the report to stdout, also when steps fail. A run that cannot start writes only an error to stderr (FR-053, FR-086).
  - Return exit code 0 only when the report passed and no signal came. A cancelled run also writes `cli.warning.cancelled` (FR-060, FR-061).
  - A failed write to stdout gives exit code 1 without a panic (FR-091).

### Tests for User Story 3

- [X] T023 [US3] Include the mock server of `crates/apiman-proto-http/tests/support/mod.rs` in `crates/apiman-cli/tests/support/mod.rs` with a `#[path]` attribute, only with the `http` feature (R15). Add its test libraries to the `[dev-dependencies]` of `crates/apiman-cli/Cargo.toml`. Add `[[test]]` entries with `required-features = ["http"]` for `run`, `signals`, `output`, `network`, and `redaction` when each file is created. Add a helper that writes a collection to a temporary directory. Depends on T022.
- [X] T024 [P] [US3] Write `crates/apiman-cli/tests/run.rs` (SC-006, SC-014). Depends on T023. Test these items:
  - A collection with a capture, the request order, and exit code 0
  - A failed assertion, a failed capture, a closed port, and a damaged request file, each with exit code 1
  - An unknown flag with exit code 2 and zero server requests
  - A folder target and a file target, with collection defaults, folder defaults, and a target path relative to the working directory
  - A directory without `opencollection.yml`, `folder.yml` as the target, a missing path, and a target without requests
  - `--stop-on-failure`, `--timeout`, `--max-redirects`, and `--max-ram-bytes`
  - `--env` with a name and with a path, `--var` with an equals sign in the value, and `--env-file` priority
  - `--allow-env` with a declared name, without the flag, with an undeclared name, and with a name without a value
  - A CI secret from `--allow-env`, which the server receives and each report format masks
  - A run without a TTY and with null standard input (FR-031)
- [X] T025 [P] [US3] Write `crates/apiman-cli/tests/signals.rs` for Unix only (SC-017). Send each signal with the `kill` command of `sh`. Test the interrupt signal and the termination signal during a slow response. Confirm a valid partial JSON report and exit code 1. For the second signal, use a report that is larger than the pipe buffer and do not read stdout. Confirm exit code 130. Depends on T023.
- [X] T026 [P] [US2] Write `crates/apiman-cli/tests/no_protocols.rs` with `#![cfg(not(feature = "http"))]`. Run an HTTP collection. Confirm the text of `error.engine.unregistered_protocol`, exit code 1, and no panic. Depends on T022.

**Checkpoint**: User Stories 2 and 3 are complete. Pipelines can run collections over HTTP and read the exit code.

---

## Phase 5: User Story 4 - Follow CLIG Streams and Color Rules (Priority: P2)

**Goal**: Scripts get clean reports. Users get progress lines, colors, and output files.

**Independent Test**: Run `cargo test -p apiman-cli --test output`.

### Implementation for User Story 4

- [X] T027 [P] [US4] Add `replace` to `crates/apiman-core/src/collection/write.rs` with the signature and rules of `engine-changes.md`. Use `prepare`, and share the permission step with `PreparedWrite::commit`. Unit tests confirm the permissions of an existing file and an unchanged old file after a failure (R12, FR-052, FR-090).
- [X] T028 [US4] Add the progress lines to `crates/apiman-cli/src/console.rs` with the "Progress" section of `cli.md`. Connect them to `RunControl.events` in `src/run.rs`. After the run, write the warnings of the report and of each step to stderr. `--quiet` hides progress and warnings, but not errors. It does not hide `cli.warning.insecure` (FR-093). Each message is one complete line. Add the `cli.progress.*` texts to `crates/apiman-core/i18n/en.yml` and to `KEYS` (FR-054, FR-055, FR-087).
- [X] T029 [US4] Add the color decision to `crates/apiman-cli/src/console.rs` as a pure function with the conditions of "Color decision" in `data-model.md` (R13). Use it for stdout and stderr separately. Add colors to the status labels in `src/report.rs`, to the progress lines, and to the error and warning prefixes. On Windows, turn on ANSI support with `anstyle-query`. JSON and JUnit XML reports never get colors. Unit tests check each rule, also an empty `NO_COLOR` value (FR-056 to FR-059, FR-088). Depends on T028.
- [X] T030 [US4] Add the output file to `crates/apiman-cli/src/report.rs`, and connect it in `src/app.rs`. Depends on T027 and T029.
  - After the file checks and before the target step, check the path of `--output`. Resolve links first. A missing parent directory or a target that is not a regular file gives an error.
  - Then call `prepare` of `apiman-core` with empty bytes and drop the result. This step finds a directory without write permission (FR-089).
  - After the run, write the report without colors with `replace`. Stdout stays empty. A failed write gives `cli.error.write_report` and exit code 1 (FR-052, FR-088, FR-090).

### Tests for User Story 4

- [X] T031 [US4] Write `crates/apiman-cli/tests/output.rs` (SC-007, SC-008, SC-011). Depends on T030. Test these items:
  - Stdout and stderr for each reporter. Parse the JSON report with the schema of feature 001, and parse the JUnit XML report.
  - Progress only on stderr, `--quiet` with a passed run, and `--quiet` with an error
  - Zero ANSI codes in piped streams
  - On Unix, colors with a pseudo-terminal for stdout and stderr. A control case with `TERM=xterm` contains ANSI codes. The cases `--no-color`, `TERM=dumb`, and `NO_COLOR=1` contain none. An empty `NO_COLOR` value keeps the colors.
  - On Unix, a pseudo-terminal for only one of the two streams. Only this stream contains ANSI codes (FR-088).
  - For these cases, add `rustix` with the feature `pty` to the Unix `[dev-dependencies]` of `crates/apiman-cli/Cargo.toml`.
  - ANSI codes in a request name and in a response value, which the text report shows in escaped form
  - `--output` with a new file, an existing file, a link, and the text reporter
  - `--output` with a missing directory, a directory, and `/dev/null`, with zero server requests
  - A directory that loses its write permission during the run, with an unchanged old file. Do this test only on Unix, and skip it for root.
  - A closed stdout pipe, with exit code 1 and no panic

**Checkpoint**: User Story 4 is complete. A script can parse stdout without a filter.

---

## Phase 6: User Story 5 - Configure TLS, Proxy, and Secrets From CLI Flags (Priority: P2)

**Goal**: The network flags and the secret flags work behind internal gateways.

**Independent Test**: Run `cargo test -p apiman-cli --test network --test redaction`.

### Implementation for User Story 5

- [X] T032 [P] [US5] Extend `skip_all_headers` in `crates/apiman-engine/src/runner.rs`. For each header assertion, mask the expected value, the actual value, and the `pattern` argument. Keep the assertion expression. Test JSON and JUnit XML reports in `crates/apiman-engine/tests/run.rs` (FR-048, FR-098).
- [X] T033 [P] [US5] Use `caller_certificate` in `crates/apiman-proto-http/src/tls.rs` and `crates/apiman-proto-http/src/executor.rs` (R11, FR-083, FR-084).
  - In `tls_config`, select it before the `domain` rule, for each HTTPS step.
  - Read both files directly, without `FileScope`. Accept only regular files. Share the parse and encrypted-key steps with `load_identity`.
  - Put both files into `SettingsKey`. Two different certificates thus never share a connection.
- [X] T034 [US5] Extend `crates/apiman-proto-http/tests/tls.rs`. Depends on T033. Test these items:
  - A caller certificate outside the collection, for a host without a `domain` rule
  - A redirect to a second mTLS server, which also receives the certificate
  - A missing file, an invalid file, and an encrypted key, with the existing error keys
  - A request that uploads the caller key from outside the collection, which gives an error and sends no request (FR-082)
  - The unchanged `domain` rule without a caller certificate
- [X] T035 [US5] Add the remaining flags to `crates/apiman-cli/src/run.rs`. Depends on T021, T032, and T033.
  - Map `--cacert`, `--ignore-default-trust-store`, `--client-cert`, `--client-key`, `--no-proxy`, `--insecure`, `--disable-cookies`, and `--reporter-skip-all-headers` (FR-039, FR-040, FR-042, FR-044 to FR-048).
  - Extend the file check of T021 with the CA file, the certificate, and the key (FR-081).
  - Write `cli.warning.insecure` before the run, also with `--quiet` (FR-055, FR-093).
  - Never add a file from a flag to `PathAccess` or `HttpExecutor::with_permitted_paths` (FR-082).

### Tests for User Story 5

- [X] T036 [P] [US5] Write `crates/apiman-cli/tests/network.rs` (SC-009, SC-013). Depends on T035. Test these items:
  - An untrusted HTTPS server without flags, with `--cacert`, and with `--insecure` and its warning. The warning also appears with `--quiet`.
  - `--ignore-default-trust-store` with a test CA in the default store. Set `SSL_CERT_FILE` for the binary.
  - `--client-cert` and `--client-key` with an mTLS server, and a missing file for each flag with zero server requests
  - Proxy variables with and without `--no-proxy`. The recording proxy shows each use.
  - `--disable-cookies` with a server that sets a cookie
  - A collection that uploads the file of `--client-key`, which gives exit code 1 and zero server requests
- [X] T037 [P] [US5] Write `crates/apiman-cli/tests/redaction.rs` (SC-010). Depends on T030 and T035. Use known secret values in `--allow-env`, `--env-file`, sensitive headers, and a client key. Search stdout, stderr, and the output file for these values with each reporter, for a passed run and a failed run (FR-049). With `--reporter-skip-all-headers`, confirm that the text, JSON, and JUnit XML reports contain no header value. Include a failed header assertion, whose expression stays visible (FR-098).

**Checkpoint**: User Story 5 is complete. Each flag of `cli.md` has its effect.

---

## Phase 7: User Story 1 - Run Git Workflows Through the System Binary (Priority: P2)

**Goal**: `GitClient` supplies status, diff, add, commit, push, and pull for the future TUI.

**Independent Test**: Run `cargo test -p apiman-core --test git --test git_process`. No CLI code is necessary.

### Implementation for User Story 1

- [X] T038 [US1] Create `crates/apiman-core/src/git/mod.rs` and declare the module in `crates/apiman-core/src/lib.rs`. Implement `GitError` in `crates/apiman-core/src/git/error.rs` with the variants and arguments of `data-model.md`. Follow `GitError.command` and `GitError.detail` in `data-model.md`.
  - Add `CoreError::Git` to `crates/apiman-core/src/error.rs`, with the keys of "Git errors" in `i18n-keys.md` in `CoreError::KEYS`. Add the English texts to `crates/apiman-core/i18n/en.yml` (FR-021, FR-022, FR-065).
  - Implement the masks for URLs and the escape step with R6. Mask the full text before you shorten it, so that no part of a secret stays. Unit tests use a password with `/` and `@`, a query text, and `user@host:path` (FR-023, FR-113).
- [X] T039 [P] [US1] Implement the subprocess in `crates/apiman-core/src/git/process.rs` with `std::process::Command` (R1, R2, R3). Depends on T038. Follow `GitClient.timeout` and `GitClient.output_limit` in `data-model.md`, and the transitions of "One Git subprocess" (FR-009, FR-017 to FR-020, FR-024, FR-107 to FR-111).
  - Pass each argument through `Command::arg`. Set and remove the environment variables of R3.
  - After the timeout on Unix, send `SIGTERM` and then `SIGCONT` to the group. Send `SIGKILL` after 2 more seconds. Without `SIGCONT`, a suspended process does no cleanup.
  - Read stdout and stderr in two threads. Above the limit, discard the bytes and let `git` finish.
  - On Unix, start a process group. Use `rustix` only as a Unix dependency of `crates/apiman-core/Cargo.toml` for the group signals. On Windows, run `taskkill` from the system directory.
  - Add `rustix` to the expected list in `crates/apiman-core/tests/boundaries.rs`, on Unix only.
- [X] T040 [P] [US1] Implement `GitStatus`, `GitChange`, and the parser for the porcelain output in `crates/apiman-core/src/git/status.rs`. Depends on T038. Follow `GitStatus.branch`, `GitStatus.staged`, `GitStatus.unstaged`, `GitStatus.untracked`, and `GitStatus.conflicted` in `data-model.md`. Follow `GitChange.path`, `GitChange.kind`, and `GitChange.original_path` in `data-model.md`. With `-z`, the new path comes before the old path. Damaged output gives `UnexpectedOutput`. Unit tests use fixed bytes (FR-013, FR-014, FR-101).
- [X] T041 [US1] Implement `GitClient` in `crates/apiman-core/src/git/mod.rs` with the constructors and `status` of `git-api.md`. Follow `GitClient.target` in `data-model.md`. Do the repository check before each operation, with the failure types of R4. A missing target gives `error.file.not_found`, not `ProgramNotFound`. Add the "Rules for the caller" of `git-api.md` to the documentation (FR-011, FR-012, FR-100, FR-112). Depends on T039 and T040.
- [X] T042 [US1] Add `diff` and `add` to `crates/apiman-core/src/git/mod.rs` with the "Commands" table of `git-api.md` and R5. Depends on T041.
  - Before the first commit, compare with the empty tree. Get its identifier with `hash-object -t tree --stdin`, because standard input is empty.
  - Before an add, remove each path whose deletion is already staged, also the old path of a staged rename. Keep the path when the status lists an untracked file at or below it. An empty list, also after this step, starts no `git add` command.
  - Pass each path after `--` (FR-015, FR-016, FR-099, FR-102, FR-103).
- [X] T043 [US1] Add `commit` to `crates/apiman-core/src/git/mod.rs` with the checks of "Failure order" in `git-api.md`. Find `MERGE_HEAD` with a `git rev-parse` command, so that linked worktrees also work. An active merge can have an empty stage. If a hook fails, return `CommandFailed` (FR-104). Depends on T041.
- [X] T044 [US1] Add `push` and `pull` to `crates/apiman-core/src/git/mod.rs` with the "Commands" and "Failure order" tables of `git-api.md` and R5. Depends on T041.
  - Read the branch and pull settings with one `git config` command. Escape the pattern characters of the branch name. Exit code 1 means "no value". An entry without a value has no newline.
  - Push `HEAD` to exactly the configured remote branch, and never use force (FR-105).
  - Add `--no-rebase` only when the user has no pull setting.
  - After a failed pull, read the status. Conflicted files give `Conflict`, and the merge stays active (FR-106).

### Tests for User Story 1

- [X] T045 [P] [US1] Write `crates/apiman-core/tests/git.rs` with temporary repositories and local bare remotes (SC-005, SC-016). Each test starts itself again as a child process with a separate Git configuration (R15). Depends on T042, T043, and T044. Test these items:
  - Status with staged, unstaged, untracked, renamed, and conflicted files, a detached `HEAD`, and a repository without a commit
  - Diff with staged and unstaged changes, selected paths, no commit, user colors, and an external diff tool
  - Add and commit, a staged deletion in the path list, an empty message, an empty stage, and a commit with conflicted files
  - Add with both paths of a staged rename, and with a path that does not exist, which gives an error
  - Add after `git rm --cached`: the file is staged again. When `.gitignore` excludes the file, the add succeeds and changes nothing.
  - Push and pull, a branch without an upstream, an upstream with a different name, and a pull over local changes
  - A pull conflict, the conflicted paths in the next status, and the commit after the user resolves it
  - Names with spaces, Unicode characters, a leading dash, `[a].yml`, and `*.yml`. On Unix, also test a name that is not UTF-8.
  - A target file, a target outside a repository, a missing target, and a `PATH` without `git`
  - `GIT_DIR` and `GIT_ICASE_PATHSPECS` in the environment
  - A user locale that is not English, with the same failure types
- [X] T046 [P] [US1] Write `crates/apiman-core/tests/git_process.rs` for Unix only, with scripts that have the name `git` (SC-015). Depends on T044. Test these items:
  - A command that hangs with a child process. Confirm the timeout error and that both processes ended.
  - A command that suspends its own process group with `kill -STOP 0`. Its `SIGTERM` trap must run before `SIGKILL`.
  - A command that ignores `SIGTERM`, and a real commit with a slow hook that leaves no `index.lock` file
  - Large output on stdout and stderr at the same time, and output above the limit
  - An empty standard input, `GIT_TERMINAL_PROMPT=0`, and no output of the client on the test streams
  - Error text with ANSI codes, a URL password, and a token, which the error hides

**Checkpoint**: All user stories are complete. The Git tests need no CLI code.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Complete the documentation and verify the full feature.

- [X] T047 [P] Update `README.md`. Add `apiman-cli` to the crate list, the use of `apiman run`, the exit codes, and the build commands for each feature set. Add the quality commands with `--workspace` and the two feature sets. State that the tests need the system `git` program. Remove the statement that no command line program exists. Use ASD-STE100 rules.
- [X] T048 [P] In `crates/apiman-cli/tests/boundaries.rs`, require that the direct dependencies are equal to the plan table, also for the Windows-only dependency. Remove each unused dependency and feature from `crates/apiman-cli/Cargo.toml` and `crates/apiman-core/Cargo.toml` (FR-006, FR-025).
- [X] T049 Run `cargo +1.88 test --workspace --locked`. Correct each dependency version in `Cargo.toml` that needs a newer compiler.
- [X] T050 Do all steps in `specs/003-git-cli-runner/quickstart.md`, with the manual scenarios and the offline check (SC-003, SC-018). Correct each difference between the result and the guide.

---

## Dependencies & Execution Order

### Phase Dependencies

```text
Phase 1 --> Phase 2 --> Phase 3 US2 --> Phase 4 US3 --> Phase 5 US4 --> Phase 6 US5 --+--> Phase 8
                                                                                      |
Phase 7 US1 (no other phase is necessary) --------------------------------------------+
```

### User Story Dependencies

- **US2 (P1)**: It needs Phases 1 and 2. Its scenario 3 needs the `run` command of US3. T026 proves this scenario.
- **US3 (P1)**: It needs US2.
- **US4 (P2)**: It needs US3.
- **US5 (P2)**: It needs US3. Only T037 also needs T030 of US4, because it reads the output file. T032 to T034 need only Phase 2. T028 and T035 change `src/run.rs`. Do not do
  them at the same time.
- **US1 (P2)**: It needs no other phase. A second developer can start it immediately.

### Within Each User Story

- Do the tasks in ID order. A `Depends on` note gives the exact prerequisites.
- T018, T021, T022, T023, and T024 are the longest chain in US3.
- T038, T039, T041, T042, and T045 are the longest chain in US1.

### Parallel Opportunities

- Phase 2: T003, T004, T005, and T006
- US2: T010, T011, and T012. Then T013 and T014. Then T016 and T017.
- US3: T018, T019, and T020. Then T024, T025, and T026.
- US4: T027 in parallel with T028 and T029
- US5: T032 and T033. Then T036 and T037.
- US1: T039 and T040. Then T045 and T046. The full phase can run in parallel with Phases 1 to 6.
- Phase 8: T047 and T048
- Some `[P]` tasks also change `en.yml`, `Cargo.toml`, `Cargo.lock`, or `KEYS`. Merge these small changes one at a time.

---

## Parallel Examples

```bash
# Phase 2
Task: "T003 Add CallerCertificate to crates/apiman-core/src/request.rs"
Task: "T004 Add load_dotenv_file to crates/apiman-core/src/variables/dotenv.rs"
Task: "T005 Add environment_from_file to crates/apiman-core/src/collection/mod.rs"
Task: "T006 Add Message::translate to crates/apiman-engine/src/report/mod.rs"

# User Story 2, after Phase 2
Task: "T010 Implement crates/apiman-cli/src/protocols.rs"
Task: "T011 Implement crates/apiman-cli/src/locale.rs"
Task: "T012 Implement crates/apiman-cli/src/args.rs"

# User Story 3, after User Story 2
Task: "T018 Implement crates/apiman-cli/src/target.rs"
Task: "T019 Implement crates/apiman-cli/src/signals.rs"
Task: "T020 Implement crates/apiman-cli/src/report.rs"

# User Story 4, after User Story 3
Task: "T027 Add replace to crates/apiman-core/src/collection/write.rs"
Task: "T028 Add the progress lines to crates/apiman-cli/src/console.rs"

# User Story 5
Task: "T032 Extend crates/apiman-engine/src/runner.rs"
Task: "T033 Extend crates/apiman-proto-http/src/tls.rs and src/executor.rs"

# User Story 1, after T038
Task: "T039 Implement crates/apiman-core/src/git/process.rs"
Task: "T040 Implement crates/apiman-core/src/git/status.rs"
```

---

## Implementation Strategy

### MVP First

1. Complete Phases 1 to 3. This is the smallest result: an isolated binary with help and argument checks (US2).
2. Complete Phase 4. `apiman run` then works in a pipeline (US3).
3. Stop and run the independent test of each story.

US2 alone runs no request. US2 and US3 together are the first useful increment.

### Incremental Delivery

1. Add US4. Progress lines, colors, and output files then work.
2. Add US5. The network flags then work.
3. Add US1 at any time. It has no effect on the CLI.
4. Complete Phase 8.

Do not release `apiman` before US5 is complete. The parser accepts all flags from T012, but some flags have no effect
before T030 and T035.

### Notes

- Create one commit for each task or for each small group of related tasks.
- Stop at a checkpoint to validate a story.
- Follow-up before the first Windows release: test the timeout of `GitClient` on Windows. Confirm that `taskkill` stops
  `git` and its child processes (FR-108). The tests of T046 run only on Unix. This item does not block this feature.
