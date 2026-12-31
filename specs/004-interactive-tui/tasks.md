---

description: "Task list for the interactive terminal interface"
---

# Tasks: Interactive Terminal Interface

**Input**: Design documents from `/specs/004-interactive-tui/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/](./contracts/)

**Tests**: The specification requires automated tests (SC-001 to SC-017). This list contains them.

**Organization**: Each user story has one phase. The phases follow the priority of the stories and the implementation
order of the plan. Each phase ends with a checkpoint.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: The task can run in parallel with adjacent `[P]` tasks. It changes different files.
- **[Story]**: The user story of the task, for example `[US1]`.
- The text `data-model.md` identifies [data-model.md](./data-model.md). It is the source for field rules.
- The text `R1` to `R18` identifies a decision in [research.md](./research.md).
- The names `cli-changes.md`, `crate-changes.md`, `tui-api.md`, `workspace-ui.md`, `user-files.md`, and `i18n-keys.md`
  identify files in [contracts/](./contracts/).

## Rules for Every Task

- Section XI of the constitution applies to each task. Run these commands before you complete a task (SC-017):
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo clippy -p apiman-cli --all-targets --no-default-features --features http -- -D warnings`
  - `cargo clippy -p apiman-cli --all-targets --no-default-features --features tui -- -D warnings`
  - `cargo test --workspace`
  - `cargo test -p apiman-cli --no-default-features --features http`
  - `cargo test -p apiman-cli --no-default-features`
- A task that adds code also adds unit tests in the same source file.
- An integration test task comes after the code that it tests. A commit with failing tests would break section XI.
- If a later task uses an internal item first, mark the item with `#[cfg_attr(not(test), expect(dead_code))]`. The later
  task removes the mark.
- Add each dependency in the task that uses it first. Put the version in `[workspace.dependencies]` and only the
  features of R2 in the crate. Then run `cargo +1.88 check --workspace --all-targets --locked`. Commit `Cargo.lock`.
- Obey the "Design Rules" of the plan. `update()` does no input or output, and `render()` never reads a file.
- Put user-facing text only in `crates/apiman-core/i18n/` (FR-049). Before T091, add each key only to `en.yml`.
  T091 adds the two other catalogs, and all later keys go into all three catalogs.
- A task that adds an action also adds its row to the key table and its `tui.action.*` text.
- A widget receives untrusted text only from `crates/apiman-tui/src/text.rs` (FR-044).
- Do not use `unsafe` code or the `print` macros. The counting allocator of the tests, from the crate `allocation-counter`, is the only exception. The crate holds the `unsafe` code; this workspace has none.
- Do not change the output or the exit codes of `apiman run` (FR-002).
- Mark a test with a time limit with `#[ignore]`. The command `cargo test --release --workspace -- --ignored` runs it.
- If a task changes a contract, update the contract in the same commit.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Create the library crate, its module files, and the feature flags. No behavior changes.

- [X] T001 In `Cargo.toml`, add `crates/apiman-tui` to `members` and to `[workspace.dependencies]`. Create `crates/apiman-tui/Cargo.toml` with the shared package fields, the workspace lints, and the dependencies `apiman-core` and `apiman-engine`. Create an empty `crates/apiman-tui/src/lib.rs`. In `crates/apiman-cli/Cargo.toml`, add the features of "Cargo features" in `cli-changes.md` and the optional dependency `apiman-tui` (R1, FR-094).
- [X] T002 Create the module files of the plan tree in `crates/apiman-tui/src/`, each with one module comment. Declare them in `crates/apiman-tui/src/lib.rs` as `#[doc(hidden)] pub mod`, because the integration tests need access to `update()` and `render()`. Add this rule to the "Boundaries" section of `tui-api.md`. Depends on T001.
- [X] T003 [P] Write `crates/apiman-tui/tests/boundaries.rs` with the method of `crates/apiman-engine/tests/boundaries.rs`. Reject each `apiman-proto-*` crate in the normal tree and in the development tree. Add a source test that reads each file in `crates/apiman-tui/src`. It rejects the four protocol identifiers and the dotted payload paths, for example `body.type` (FR-010). Depends on T002.
- [X] T004 [P] Extend `crates/apiman-cli/tests/boundaries.rs`. Test the direct dependencies for the feature sets `tui` and `tui,http`. For the feature set `http`, reject `apiman-tui`, `ratatui`, `crossterm`, and `arboard`. For `tui`, reject `rt-multi-thread` and `process` of Tokio (FR-094, SC-010). Depends on T001.

**Checkpoint**: All builds of `cli-changes.md` succeed. All existing tests pass without a change.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Extend `apiman-core`, `apiman-engine`, and `apiman-proto-http` with the items that several stories need.

**⚠️ CRITICAL**: All user stories need this phase. The headless output stays the same.

- [X] T005 [P] Extend `crates/apiman-core/src/protocol.rs` with "Protocol metadata" of `crate-changes.md`.
  - Follow `FieldDescriptor.secret`, `FieldDescriptor.visible_when`, `FieldDescriptor.clear_path`, and `FieldDescriptor.entry_choice` in `data-model.md` (FR-059, FR-060).
  - Follow `FieldCondition.payload_path`, `FieldCondition.values`, `EntryChoice.key`, and `EntryChoice.options` in `data-model.md`.
  - Add `ProtocolExecutor::clear_session` with an empty default.
  - Add neutral values to the constructors in `crates/apiman-proto-http/src/ui.rs` and `crates/apiman-engine/tests/registry.rs`.
- [X] T006 [P] Add `field`, `saved_field`, `set_field`, and `is_modified` to `crates/apiman-core/src/collection/document.rs` with the signatures of `crate-changes.md` (R5, FR-062, FR-111).
  - A path with the prefix `settings.` starts at the file root. Each other path starts in the section of the protocol.
  - For a list of variants, use the rule of `select_variant` in `crates/apiman-proto-http/src/body.rs`. The value is below the `body` key of the variant.
  - After a change, call `read_model` again. For an error, restore the old tree and the old model.
  - Set `saved_tree` in the same way as `set_model`. The document is not modified when both trees are equal.
- [X] T007 [P] Add `find_root` and `environments` to `crates/apiman-core/src/collection/mod.rs` with the rules of `crate-changes.md`. A missing `environments` directory gives an empty list. Use `find_root` in `crates/apiman-cli/src/target.rs` in place of its own search. For a file, supply its parent directory (FR-015, FR-052).
- [X] T008 [P] Add `spans` and `longest_pattern` to `crates/apiman-core/src/redact.rs` with the rules of `crate-changes.md`. Change `text` so that it uses `spans`. Its output must stay the same. Unit tests cover overlap, secrets side by side, bytes that are not UTF-8, and a second call with the same list (R9, FR-088).
- [X] T009 Write `crates/apiman-core/tests/fields.rs` with the fixtures in `crates/apiman-core/tests/fixtures/`. Depends on T006. Test these items:
  - Read, change, add, and remove a value in the protocol section, in the header list, and in `settings`
  - A list of body variants with and without a selected variant
  - An invalid value, which gives an error and changes nothing
  - A second change back to the old value, after which `is_modified` is false
  - `saved_field` before a change, after a change, after a save, and for a new document
  - A save after one change. All other lines of the file stay the same, also unknown fields.
- [X] T010 [P] Supply the new descriptor values in `crates/apiman-proto-http/src/ui.rs` with the table of `crate-changes.md`. Extend the unit tests: each condition names an existing choice field, and exactly three fields are secret. Labels, kinds, and order do not change (FR-059, FR-060). Depends on T005.
- [X] T011 [P] Implement `clear_session` in `crates/apiman-proto-http/src/executor.rs`. Delete the cookies and the idle connections, but keep the TLS configurations. Add a function to `crates/apiman-proto-http/src/cookies.rs` for this step. Extend `crates/apiman-proto-http/tests/requests.rs`: after the call, the server receives no cookie and sees a new connection (FR-072). Depends on T005.
- [X] T012 [P] Add `descriptors` and `clear_sessions` to `crates/apiman-engine/src/registry.rs` with the rules of `crate-changes.md`. Extend `crates/apiman-engine/tests/registry.rs`. Depends on T005.
- [X] T013 Create `crates/apiman-engine/src/session.rs` with `RunSession` and `StepObserver`. Add `SessionRun` and `run_in_session` to `crates/apiman-engine/src/runner.rs`. Follow the "apiman-engine" section of `crate-changes.md` (R7, FR-069, FR-070, FR-072).
  - Follow `RunSession.captured` and `RunSession.secrets` in `data-model.md`. The `Debug` output shows no value.
  - `run` calls the same code with an empty session and an observer that drops each response. Its signature does not change.
  - Change `collection_step` so that it returns the response. Use the draft in place of `Collection::open`. The folder defaults still come from the files.
  - Call `finished` before the `StepFinished` event, also for a step without a response.
  - Add `EngineError::InvalidDraft` to `crates/apiman-engine/src/error.rs`, to its key list, and to `crates/apiman-core/i18n/en.yml`.
- [X] T014 Add `CollectionRunner::redactor` to `crates/apiman-engine/src/runner.rs` with the signature of `crate-changes.md`. It uses `Shared::load`, the folder defaults, the variables of the document, and the secrets of the session. It also includes the passphrases of client certificates (R9, FR-042, FR-088). Depends on T013.
- [X] T015 Write `crates/apiman-engine/tests/session.rs` with the fake executor of `crates/apiman-engine/tests/support/mod.rs`. Depends on T014. Test these items:
  - A captured token of run 1 in the request of run 2, and no token after `clear`
  - A draft with collection defaults, folder defaults, variables, and assertions. The file does not change.
  - A draft with a folder target, which gives `error.engine.invalid_draft`
  - The order of `finished` and `StepFinished`, and the RAM limit of each step
  - A cancelled run, which keeps the captured values of the completed steps
  - Equal reports from `run` and `run_in_session`, except for the times (FR-002)
  - A redactor that knows each secret source of T014

**Checkpoint**: The existing crates supply all shared additions. `apiman run` gives the same output as before.

---

## Phase 3: User Story 6 - Stay Safe and Recover Cleanly From Errors (Priority: P1)

**Goal**: `apiman` opens an empty workspace that masks secrets, escapes control characters, and always restores the
terminal.

**Independent Test**: Run `cargo test -p apiman-tui --test safety --test panic --test frames --test layout`. Then run
`cargo test -p apiman-cli --test workspace`.

### Implementation for User Story 6

- [X] T016 [P] [US6] Implement `UserDirs` in `crates/apiman-tui/src/paths.rs` with the "Directories" section of `user-files.md` (R13, FR-047).
  - Put the rules into a pure function that receives a lookup for variables. Unit tests use it for each platform row.
  - Add a function that creates a directory with the mode `0700` on Unix, only when it is necessary.
  - Without a cache directory, the `tmp` function gives the system temporary directory.
- [X] T017 [P] [US6] Implement the safety path in `crates/apiman-tui/src/text.rs` (R9, FR-042, FR-044, FR-088, FR-105).
  - Find the secrets in the raw bytes with `Redactor::spans`. Then replace them, sanitize the text, and cut it to the width.
  - One function receives a window of bytes and the range of one row. A secret that crosses the row edge stays masked.
  - One function shortens a label with `…`. The width comes from `unicode-width`, and a grapheme never splits.
  - Unit tests use `CSI` and `OSC` sequences, C1 characters, a tab, wide characters, combining characters, and invalid UTF-8.
- [X] T018 [P] [US6] Implement `Preferences` in `crates/apiman-tui/src/preferences.rs` with the "Preferences" section of `user-files.md`. Depends on T016.
  - Follow `Preferences.language`, `Preferences.clipboard`, `Preferences.color`, `Preferences.mouse`, `Preferences.ram_limit`, and `Preferences.run_size_limit` in `data-model.md` (FR-056).
  - Read the file with the YAML parser of `apiman-core`. Write it with `write::replace`.
  - `load` never fails. It returns `tui.error.preferences` or `tui.error.preference_value` as warnings (FR-057).
- [X] T019 [P] [US6] Implement the logger in `crates/apiman-tui/src/log.rs` with the "Logs" section of `user-files.md` (R14). Depends on T016 and T017.
  - Follow `LogEntry.time`, `LogEntry.level`, `LogEntry.event`, and `LogEntry.values` in `data-model.md` (FR-091).
  - Keep the last 1000 entries in RAM for the log viewer. Rename the file above 1 MiB (FR-046, FR-090).
  - Accept only the events of the table in `user-files.md`. `update()` writes an entry only through an effect.
  - Unit tests check the line format, the mode `0600`, the rename step, and a failed write.
- [X] T020 [P] [US6] Implement `TerminalGuard`, the panic hook, and `suspend` and `resume` in `crates/apiman-tui/src/terminal.rs` (R4, FR-048). Add `ratatui` and `crossterm` with the features of R2.
  - Use the restore sequence of R4 in one function. The guard and the panic hook both call it. An atomic flag permits only one call.
  - Remove the keyboard enhancement flags before the program leaves the alternate screen.
  - The panic hook restores the terminal and then calls the original hook. It prints a stack trace if the original hook printed none.
  - Do not start mouse capture when `Preferences.mouse` is off. The rule is in `data-model.md` (FR-079).
- [X] T021 [US6] Implement `AppState`, `Action`, `Effect`, and `update` in `crates/apiman-tui/src/app/` with the files `mod.rs`, `state.rs`, `action.rs`, and `update.rs` (R3). Depends on T017, T018, and T019.
  - Follow `AppState.workspace`, `AppState.focus`, `AppState.overlay`, `AppState.status`, `AppState.preferences`, `AppState.revealed`, and `AppState.generations` in `data-model.md`.
  - Follow `Workspace.collection`, `Workspace.environment`, and `Workspace.session` in `data-model.md`. Later tasks add the other fields.
  - `update` returns a list of effects and tells if the screen changed. It ignores a message with an old generation number of the same task type. A unit test starts a search during a run and confirms that the run messages still apply.
  - Implement the actions quit, next panel, previous panel, resize, and close overlay (FR-005).
- [X] T022 [US6] Implement the key table in `crates/apiman-tui/src/input/keys.rs` and the event conversion in `crates/apiman-tui/src/input/mod.rs` (R10, FR-027). Depends on T021.
  - One static row has the key, the context, the action, and the key of the help text. Add only the rows of the existing actions.
  - Contexts are global, outside a text field, one panel, dialog, and text field. Obey the "Keys" section of `workspace-ui.md`.
  - A paste event becomes text in a text field. In each other context, it has no effect (FR-068).
  - A unit test proves that no context has the same key two times.
- [X] T023 [US6] Implement the layout in `crates/apiman-tui/src/render/mod.rs`, `render/layout.rs`, `render/theme.rs`, and `render/status_bar.rs` with the "Layout" section of `workspace-ui.md`. Depends on T021.
  - Show the four areas with empty panels. Below 60 columns or 16 rows, show only the resize message (FR-003).
  - Follow `LayoutCache.regions` in `data-model.md`. Each panel adds its region.
  - The status bar shows the collection name, the environment, the status message, and the warning about TLS (FR-004, FR-054).
  - The focus uses a double border and a bold title. Without color, the theme uses only text attributes (FR-007, FR-051).
- [X] T024 [US6] Implement the event loop in `crates/apiman-tui/src/runtime.rs` (R3, R4). Depends on T020, T022, and T023. Add `tokio` and `futures-core` with the features of R2.
  - Make the loop generic for the `ratatui` backend and for the stream of input events. The tests use both.
  - Wait for input, a task message, a signal, or the animation timer. The timer exists only during an operation (FR-092).
  - Handle all waiting events, and then draw at most one frame. Draw no frame without a visible change.
  - Handle `SIGINT`, `SIGTERM`, and `SIGHUP` with the exit path of R4. A panic flag stops the loop before the next frame.
  - Write no text to stdout or stderr while the workspace is open (FR-045).
- [X] T025 [P] [US6] Implement the confirmation dialog in `crates/apiman-tui/src/app/dialog.rs` and `crates/apiman-tui/src/render/dialog.rs` with the "Dialogs" section of `workspace-ui.md`. A dialog has a title, a text, choices, a first selection, and one waiting action. `Esc` always means cancel. Each dialog adds a region for the full screen. Depends on T022 and T023.
- [X] T026 [P] [US6] Implement the log viewer (`F8`) in `crates/apiman-tui/src/app/log_viewer.rs` and `crates/apiman-tui/src/render/log_viewer.rs`. It draws only the visible entries and always masks secrets (FR-046, FR-088). Depends on T022 and T023.
- [X] T027 [P] [US6] Implement the preferences overlay (`F9`) in `crates/apiman-tui/src/app/preferences_form.rs` and `crates/apiman-tui/src/render/preferences_form.rs`. Users can change and save each field of FR-056. Apply a change at the time that the `Preferences` section of `data-model.md` gives. A failed save keeps the overlay open. Depends on T022 and T023.
- [X] T028 [US6] Implement `Launch`, `run`, and `TuiError` in `crates/apiman-tui/src/lib.rs` with the rules of `tui-api.md` (R4). Depends on T024.
  - Check that stdin and stdout are terminals before each other step. Return `NotATerminal` if one is not (FR-058).
  - Put `catch_unwind` around the workspace. At the return, set the original panic hook again.
  - A collection error shows `tui.error.no_collection` or the translated scan error in the workspace.
  - Set `RunOptions.temp_dir` to the `tmp` directory of `user-files.md`. Create it before the first run.
  - Log `workspace_started`, `workspace_stopped`, and one `start_warning` for each item of `Launch.warnings` (FR-046).
- [X] T029 [US6] Extend the parser in `crates/apiman-cli/src/args.rs` with the "Commands" and "Flags without a command" sections of `cli-changes.md` (FR-053).
  - Replace `FlagSpec::run_only` with a scope: all commands, run and workspace, only run, or only workspace.
  - Add `--collection` and `Command::Workspace`. Move the shared fields of `RunCommand` to one structure that both commands use.
  - Without the `tui` feature, keep each result and each exit code of feature 003.
  - Until T030, `crates/apiman-cli/src/app.rs` prints the main help for `Command::Workspace`. All existing tests thus pass.
- [X] T030 [US6] Create `crates/apiman-cli/src/workspace.rs`, and connect it in `crates/apiman-cli/src/app.rs` and `src/main.rs` with `#[cfg(feature = "tui")]`. Depends on T028 and T029.
  - Load the preferences first, and then select the locale. Obey the priority order of FR-055 for the locale, the color, and the RAM limit.
  - Share the file checks and the option conversion of `crates/apiman-cli/src/run.rs`. A failed check gives exit code 1.
  - Find the root with `Collection::find_root`. If `--collection` names a file, supply its parent directory. Without `--collection`, start in the current directory (R16, FR-001, FR-052).
  - `TERM=dumb` sets `Launch.allow_color` to false and does not prevent the start.
  - Return the exit codes of "Exit codes of the workspace" in `cli-changes.md`.
  - In `crates/apiman-cli/tests/usage.rs`, limit the test of the help without a command to headless builds (S3). The tests of `--help` and `-h` stay in all builds. This change must be in the same commit, because the old test fails after this task.
- [X] T031 [US6] Change `crates/apiman-cli/src/help.rs` with the last rules of "Commands" in `cli-changes.md`. Only a headless build shows `cli.help.notice`. Add the new `cli.help.*` texts to `crates/apiman-core/i18n/en.yml` and to `KEYS` in `crates/apiman-cli/src/locale.rs`. In `crates/apiman-cli/tests/usage.rs`, expect the notice only in headless builds. Add tests for `--collection`, `run --collection`, and a shared flag without a command (FR-094). Depends on T030.

### Tests for User Story 6

- [X] T032 [US6] Create `crates/apiman-tui/tests/support/mod.rs` (R18). Depends on T028.
  - Add a harness that sends events to the loop of T024 with a `TestBackend`. It returns the screen text, the styles, and the number of frames.
  - Add a fake protocol with unusual fields, conditions, a secret field, and an entry choice. Its executor gives fast, slow, large, and binary responses.
  - Use one of the built-in protocol identifiers for the fake protocol. `RequestDocument::save` rejects all other identifiers.
  - Add a counting allocator that counts the allocations of each thread, with the crate `allocation-counter`. It gives the total number of allocations and the largest number held at one time. Change of 2026-12-30: the first plan counted bytes with `stats_alloc`, but that crate counts the whole process, not one thread, so the count changed to allocations per thread. Bytes stay available from the same crate (`bytes_max`) for the peak of the large responses in US3.
- [X] T033 [P] [US6] Write `crates/apiman-tui/tests/layout.rs`. Test the four areas at 80 columns and 24 rows, the resize message, and the return to the layout. Test the focus mark and the TLS warning without color. Test long names and wide characters (FR-003, FR-007, FR-051, FR-054, FR-105). Depends on T032.
- [X] T034 [P] [US6] Write `crates/apiman-tui/tests/safety.rs`. Use a collection name, an environment name, and an error text with control characters and secrets. Confirm that the screen contains no control character and no secret. Confirm that the log file contains entries. Then search the log file and the log viewer for the same secrets (SC-007, SC-008, FR-042, FR-044, FR-091). Depends on T032.
- [X] T035 [P] [US6] Write `crates/apiman-tui/tests/panic.rs` for Unix only (SC-006). The test starts its own program again in a pseudo-terminal. The child enters the workspace mode and causes a panic on the UI thread or on a second thread. Confirm the terminal mode, the end of the alternate screen, the error text, and the stack trace. Add `rustix` as a Unix development dependency. Put the pseudo-terminal functions into `crates/apiman-tui/tests/support/mod.rs`, because T082 also uses them. Depends on T032.
- [X] T036 [P] [US6] Write `crates/apiman-tui/tests/frames.rs`. Confirm zero frames during 10 seconds without an event, with the paused clock of Tokio. Confirm one frame after several waiting events (SC-013, FR-092). Depends on T032.
- [X] T037 [US6] Move the pseudo-terminal code of `crates/apiman-cli/tests/output.rs` to `crates/apiman-cli/tests/support/mod.rs`. Write `crates/apiman-cli/tests/workspace.rs` for Unix only, with `required-features = ["tui", "http"]` in `crates/apiman-cli/Cargo.toml`. Depends on T031. Test these items:
  - `Ctrl+Q` with exit code 0, and each signal of R4 with exit code 1. The terminal mode is the same as before the start (SC-006).
  - Stdin or stdout as a pipe, with a translated error, exit code 1, and no escape codes (FR-058)
  - `TERM=dumb`, `NO_COLOR=1`, and `--no-color`, which open the workspace without color codes
  - A missing file for `--env-file`, with exit code 1 before the workspace opens
  - A damaged preference file, which causes only a warning (FR-057)

**Checkpoint**: `apiman` opens and closes safely. All later screens use the safety path.

---

## Phase 4: User Story 1 - Browse Large Collections Quickly (Priority: P1)

**Goal**: Users browse a large collection, edit a request, and save it. They also create, rename, and delete items.

**Independent Test**: Run `cargo test -p apiman-core --test manage`. Then run
`cargo test -p apiman-tui --test editor --test manage`. No network is necessary.

### Implementation for User Story 1

- [X] T038 [P] [US1] Create `crates/apiman-core/src/collection/manage.rs` with `create_request` and `create_folder` from `crate-changes.md` (R6, FR-095, FR-096, FR-099, FR-100).
  - Implement the file name rules of R6 as a pure function. The `name` field keeps the text of the user.
  - Give the new request the highest `seq` plus 1. If a different item has no `seq`, the new request also gets none.
  - Create a request with `RequestDocument::new` and the no-clobber step. Create a folder with `create_dir` and a `folder.yml` file.
  - Add `NameInUse` and `InvalidName` to `crates/apiman-core/src/error.rs`, to `CoreError::KEYS`, and to `crates/apiman-core/i18n/en.yml`.
- [X] T039 [US1] Add `rename` to `crates/apiman-core/src/collection/manage.rs` and `rebase` to `crates/apiman-core/src/collection/document.rs` (R6, FR-097). Depends on T038.
  - Follow the steps of "Rename of a request" and "Rename of a folder" in R6. After a failure, the old item stays complete.
  - A rename that deletes YAML comments gives `CommentLoss` without `allow_comment_loss` (FR-065).
  - `rebase` gives an open document the new path, name, and fingerprint. It keeps the unsaved edits.
- [X] T040 [US1] Add `delete_preview` and `delete` to `crates/apiman-core/src/collection/manage.rs`. Follow `DeletePreview.requests` and `DeletePreview.other_files` in `data-model.md`. The sum of both values is the number of files that the delete removes. For a link, delete the link and not its target (FR-098, FR-100). Depends on T038.
- [X] T041 [US1] Write `crates/apiman-core/tests/manage.rs`. Depends on T039 and T040. Test these items:
  - Create in the root and in a folder, with `seq`, without `seq`, and with a mixed folder. No other file changes.
  - Names with `/`, reserved Windows names, `folder`, `environments`, an empty name, and Unicode characters
  - A name in use for create and rename, also when only upper case and lower case differ
  - A rename with unknown fields, with comments, and with an open document that has unsaved edits
  - A folder rename without a `folder.yml` file, and a delete of a folder with other files
  - A link to a directory outside the collection for each operation (FR-100)
  - A new request file, which the official schema accepts
- [X] T042 [P] [US1] Implement `TextInput` in `crates/apiman-tui/src/input/text_input.rs` with the rules of `data-model.md`. Follow `TextInput.lines`, `TextInput.cursor`, and `TextInput.masked` in `data-model.md` (FR-012, FR-063, FR-068, FR-078). Unit tests cover graphemes, wide characters, movement, a paste with line ends, and a masked range.
- [X] T043 [P] [US1] Implement the tree in `crates/apiman-tui/src/app/tree.rs` and `crates/apiman-tui/src/render/tree.rs` (FR-006, FR-008, FR-022). Depends on T042.
  - Follow `Workspace.tree`, `TreeState.rows`, `TreeState.expanded`, `TreeState.selected`, `TreeState.offset`, `TreeState.width`, and `TreeState.visible` in `data-model.md`.
  - Show the marks for folders and errors. An empty collection shows a `tui.notice.*` text.
  - Add the movement keys, `<`, `>`, `Ctrl+T`, and `/`. The find step uses a `TextInput` and the names of the index only.
  - `render` reads only the visible rows.
- [X] T044 [P] [US1] Implement the file tasks in `crates/apiman-tui/src/tasks/mod.rs` and `crates/apiman-tui/src/tasks/files.rs`. The tasks open, save, scan, create, rename, and delete with `spawn_blocking`. Each result is one message with its task type and generation number. Log `collection_scanned` and `file_failed` (R3, FR-009, FR-046). Depends on T039 and T040.
- [X] T045 [US1] Implement the open request in `crates/apiman-tui/src/app/editor.rs` (R5, FR-010, FR-110). Depends on T042, T043, and T044.
  - Follow `Workspace.open`, `OpenRequest.path`, `OpenRequest.document`, `OpenRequest.modified`, `OpenRequest.tab`, `OpenRequest.field`, `OpenRequest.list_entry`, `OpenRequest.offset`, `OpenRequest.drafts`, and `OpenRequest.input` in `data-model.md`.
  - Build the tabs and the fields from `ExecutorRegistry::descriptor`. Without a descriptor, show the notice of FR-011.
  - Show a field only when its `FieldCondition` is true. Keep the text of hidden fields in the drafts (FR-060).
  - Write a field with `set_field` when its edit ends. Also write before a save, a Send, and a prompt.
  - Show a value that is not in the options of a choice, and keep it until the user selects a different value.
- [X] T046 [US1] Add the edit actions for each `FieldKind` to `crates/apiman-tui/src/app/editor.rs`. Users add, change, remove, enable, and disable list entries (FR-012, FR-061). A new entry gets the first option of its `EntryChoice`. `Backspace` clears a choice with a `clear_path`, and `u` discards the edits after a confirmation (FR-013). Depends on T025 and T045.
- [X] T047 [US1] Implement `crates/apiman-tui/src/render/editor.rs`. Draw only the visible rows of a list or a text (FR-022). Depends on T046.
  - Mask each field with the `secret` flag. Mask each list value with `Redactor::header` and the name of the entry (FR-042, FR-059).
  - Build the redactor with `CollectionRunner::redactor` in a task. Do not mask a value that contains only variable names.
  - The panel title shows the request name and the mark `*` for unsaved edits (FR-013).
- [X] T048 [US1] Implement the save steps in `crates/apiman-tui/src/app/save.rs` with "State transitions" of `data-model.md`. Depends on T025 and T046.
  - `WriteConflict` opens the dialog with reload, overwrite, and cancel (FR-064). `CommentLoss` opens the dialog of FR-065.
  - Before the write, compare each field with the `secret` flag and each header of `Redactor::is_sensitive_header` with `saved_field`. A new or changed value without a variable name stops the save with `tui.error.secret_literal` (FR-111).
  - Each other error keeps the edits and shows the translated text. A deleted file permits a new write.
  - The prompt for unsaved edits holds one waiting action: a different request, a new request, a different collection, or quit (FR-014).
  - After "save", the waiting action continues only when the save succeeds.
- [X] T049 [US1] Implement the reload (`Ctrl+R`) and the change of the collection (`Ctrl+O`) in `crates/apiman-tui/src/app/collection.rs`. Depends on T048.
  - A reload keeps the selection, the open folders, and the unsaved edits by relative path (FR-066).
  - An open request without unsaved edits loads its file again. With unsaved edits, it keeps the old fingerprint, so that a save finds the conflict (FR-064, FR-066).
  - A deleted request file gives a warning, and the edits stay in the editor.
  - A different collection gets a new `GitClient` and clears the session with `RunSession::clear` and `clear_sessions` (FR-072).
- [X] T050 [US1] Implement create, rename, and delete in `crates/apiman-tui/src/app/manage.rs` with the tree keys of `workspace-ui.md`. Depends on T048.
  - The name dialog lets the user select one protocol from `ExecutorRegistry::descriptors`. A name error keeps the dialog open (FR-095).
  - For a new request, show the prompt of T048 before the name dialog. After a cancel, create no file (FR-014).
  - After a create, scan the collection again and open the new request. A rename keeps the unsaved edits with `rebase` (FR-097).
  - The delete dialog shows the counts of `DeletePreview`. It also warns about unsaved edits (FR-098).
- [X] T051 [P] [US1] Implement the environment selector (`F4`) in `crates/apiman-tui/src/app/environment.rs` and `crates/apiman-tui/src/render/environment.rs` with `Collection::environments`. A change clears `Workspace.session` and the state of the executors. It also replaces the file of `--env` with a path (FR-015, FR-072). Depends on T045.
- [X] T052 [P] [US1] Implement the reveal action (`F7`) in `crates/apiman-tui/src/app/reveal.rs`. Follow `AppState.revealed` in `data-model.md`. A different item or a second key press turns it off. The log viewer and the logs ignore it (FR-043, FR-089). Depends on T047.

### Tests for User Story 1

- [X] T053 [P] [US1] Write `crates/apiman-tui/tests/editor.rs` with the fake protocol. Depends on T049, T051, and T052. Test these items:
  - The tabs, the fields, the conditions, and the entry choice of the fake protocol (FR-010, FR-060)
  - A request without a descriptor, and a damaged request file (FR-011)
  - One changed value, which changes only its line in the file (SC-015, FR-062)
  - A save of a masked field, after which the file contains no mask marker (FR-063)
  - A save with a new literal secret in a secret field and in a sensitive header, which gives an error and changes no file (FR-111)
  - A save of a different value in a file that already contains a literal secret, and a save with `Bearer {{token}}` (FR-111)
  - Each row of "State transitions" in `data-model.md`, also with a failed save
  - A paste of letters in a text field and outside a text field (FR-068)
  - A reload with unsaved edits, a reload without edits after a file change, and a deleted request file (FR-066)
  - The start, after which no request is loaded (SC-001)
  - The selection of one request, after which only this request is loaded (FR-009)
  - A change of the environment, which the status bar shows (FR-004, FR-015)
- [X] T054 [P] [US1] Write `crates/apiman-tui/tests/manage.rs`. Test create, rename, and delete with the keys only. Test a name in use, a rename with unsaved edits, the counts in the delete dialog, and cancel in each dialog. Test a create with unsaved edits, with each choice of the prompt (FR-014, FR-095 to FR-099). Depends on T050.
- [X] T055 [P] [US1] Extend `crates/apiman-tui/tests/safety.rs` with hostile folder names, request names, field values, and a secret field. Test the reveal action, a second key press, and a change of the item (FR-043, FR-089, SC-007, SC-008). Depends on T052.
- [X] T056 [P] [US1] Extend `crates/apiman-tui/tests/frames.rs`. Compare the number of allocations that one frame makes for a tree with 50 and with 5000 rows. Change of 2026-12-30: this was counted in bytes; it is now counted in allocations, as in T032. The values must be equal for the same visible rows (FR-022). Depends on T052.
- [X] T057 [P] [US1] Extend `crates/apiman-tui/tests/panic.rs` with a descriptor that causes a panic when a request opens. Depends on T052.
- [X] T058 [US1] Extend `crates/apiman-cli/tests/workspace.rs` with a collection of 500 requests. Measure the time from the start to the first frame with the tree. Mark this test with `#[ignore]` (SC-001). Add a test that edits and saves one request with keys. Depends on T037 and T052.

**Checkpoint**: Users can manage and edit collections with the keyboard. No network code runs.

---

## Phase 5: User Story 3 - Send Requests and Inspect Large Responses (Priority: P1) 🎯 MVP

**Goal**: Users send requests, run folders and collections, and read each response without a delay.

**Independent Test**: Run `cargo test -p apiman-core --test response_body`. Then run
`cargo test -p apiman-tui --test runs --test viewer`.

### Implementation for User Story 3

- [X] T059 [P] [US3] Change `crates/apiman-core/src/response.rs`. A body on disk keeps the temporary path and the length, but no open file. Add `read_at` with the rule of `crate-changes.md`. Extend `crates/apiman-core/tests/response_body.rs` with `read_at` in RAM and on disk, at the end, and after the end. On Linux, confirm that 100 bodies on disk keep no open file (R7, FR-023).
- [X] T060 [P] [US3] Implement `RowIndex` and the window in `crates/apiman-tui/src/viewer/index.rs` and `crates/apiman-tui/src/viewer/window.rs` (FR-022, FR-023). Follow the "Row", "Row index", and "Window" rules of R8. The window read adds `longest_pattern` bytes on both sides. Unit tests cover a line above 16 KiB, a cut inside a UTF-8 character, an empty body, and a body without a last line end. Depends on T059.
- [X] T061 [P] [US3] Implement the JSON formatter in `crates/apiman-tui/src/viewer/json.rs` with the "Formatted view" rule of R8. It keeps the key order and the exact numbers. It refuses invalid JSON, and also output above 4 times the input (FR-075).
- [X] T062 [P] [US3] Implement the search in `crates/apiman-tui/src/viewer/search.rs` with the "Search" rule of R8. It sends progress messages and checks a cancel flag after each chunk. It ignores a match in masked text (FR-024, FR-076). Depends on T059.
- [X] T063 [P] [US3] Implement `ResponseStore` in `crates/apiman-tui/src/app/responses.rs` (R7, FR-106 to FR-109). Depends on T059.
  - Follow `Workspace.results`, `ResponseStore.entries`, `ResponseStore.ram_limit`, and `ResponseStore.total_limit` in `data-model.md`.
  - Follow `StoredResult.result`, `StoredResult.headers`, `StoredResult.body`, and `StoredResult.redactor` in `data-model.md`.
  - The remaining RAM limit is the limit minus the bytes in RAM. Unit tests check the delete order of FR-108.
- [X] T064 [US3] Implement the engine thread in `crates/apiman-tui/src/tasks/engine.rs` (R3, R7). Depends on T063.
  - The thread has its own current-thread runtime. It receives the session for a run and returns it at the end.
  - Its `StepObserver` puts each response into an `Arc` and sends one message for each step. It never blocks.
  - An animation timer runs only during a run. The progress shows the completed count and the total count (FR-019, FR-092).
  - Log `run_finished` and `step_failed` (FR-046).
- [X] T065 [US3] Implement Send (`F5`), run (`F6`), and cancel (`Ctrl+C`) in `crates/apiman-tui/src/app/runs.rs`. Depends on T048 and T064.
  - Follow `Workspace.run`, `RunState.kind`, `RunState.completed`, `RunState.total`, `RunState.cancel`, and `RunState.started` in `data-model.md`.
  - Send supplies the open document as the draft and writes no file (FR-069). A folder run uses the saved files and shows the notice of FR-071.
  - A second run command shows a notice (FR-073). During a run, refuse a create, a rename, a delete, an environment change, a reload, and a different collection with a notice (FR-101).
  - The start of a run deletes all kept responses (FR-077). A cancel keeps the results of the completed steps (FR-020).
  - The exit path of `crates/apiman-tui/src/runtime.rs` cancels the run and drops the store before the terminal returns (SC-014).
- [X] T066 [US3] Implement `ResponseView` in `crates/apiman-tui/src/app/response_view.rs` and the panel in `crates/apiman-tui/src/render/response.rs`. Depends on T060, T061, and T065.
  - Follow `ResponseView.entry`, `ResponseView.tab`, `ResponseView.mode`, `ResponseView.kind`, `ResponseView.index`, `ResponseView.window`, `ResponseView.top`, `ResponseView.left`, and `ResponseView.selected` in `data-model.md`.
  - Show the request name, the status, the time, the size, the headers, the body, and the assertion results (FR-021, FR-074).
  - Show a notice for a binary body, an empty body, and a removed body (FR-025, FR-108). `v` changes the view (FR-075).
  - Use the redactor of the stored result. The reveal action of T052 also applies to the headers and the body.
- [X] T067 [US3] Add the result list for folder runs and collection runs to `crates/apiman-tui/src/render/results.rs` and `crates/apiman-tui/src/app/response_view.rs`. Each result appears when its step ends. `r` moves to the list, and the selected result supplies the tabs (FR-106). Depends on T066.
- [X] T068 [US3] Add the search to `crates/apiman-tui/src/app/response_view.rs` with the keys `/`, `n`, and `N`. Follow `ResponseView.search` in `data-model.md`. `Ctrl+C` cancels the operation of the panel with the focus first. If that panel has none, it cancels the run. Add this rule to `workspace-ui.md` (FR-024, FR-076). Depends on T062 and T066.

### Tests for User Story 3

- [X] T069 [P] [US3] Write `crates/apiman-tui/tests/runs.rs` with the fake protocol. Depends on T067. Test these items:
  - A Send with unsaved edits, and an unchanged file on disk (FR-069)
  - A key press during a slow request, which changes the screen before the response comes (FR-018)
  - A cancel, which ends the run in less than 1 second and keeps the completed results (SC-012, FR-020)
  - The results of a folder run, which appear one at a time with the correct counts (FR-019)
  - A captured token in the next Send, and no token after a change of the environment (FR-072)
  - The headers, the body, and the assertions of an older result (FR-106)
  - A run with 100 MiB of data, whose bodies in RAM stay at or below the RAM limit (SC-016)
  - A run above the total limit, with the delete order of FR-108
  - Zero calls of the executor before the first Send (FR-093)
  - A create, a rename, a delete, an environment change, `Ctrl+R`, and `Ctrl+O` during a run, which each show a notice and change nothing (FR-101)
- [X] T070 [P] [US3] Write `crates/apiman-tui/tests/viewer.rs`. Depends on T068. Test these items:
  - The scroll to the end of a body on disk, a very long line, a binary body, and an empty body
  - The formatted view and the raw view, and the search with next and previous
  - The peak RAM for a body of 20 MiB and of 200 MiB. The difference is at most 10 MiB (SC-004).
  - The time of one scroll step in a body of 200 MiB. Mark this test with `#[ignore]` (SC-004).
  - Zero files in the `tmp` directory after a new run and after the exit (SC-014)
  - A directory that refuses new files, which ends the run with a translated error
- [X] T071 [P] [US3] Extend `crates/apiman-tui/tests/safety.rs`, `tests/frames.rs`, and `tests/panic.rs`. Depends on T068.
  - Test a hostile response, a secret that crosses a row edge, and a secret in an error message (FR-088).
  - Compare the bytes of one frame for a small body and a large body.
  - Measure the time from a key to the frame during a run and during a search. Mark this test with `#[ignore]` (SC-011).
  - Cause a panic in the executor on the engine thread (SC-006).
  - Cause a panic while the store keeps a body on disk. Confirm zero files in the `tmp` directory (SC-014).
  - After a run with a failed step, confirm the `step_failed` entry and search the log for secrets (SC-007).
- [X] T072 [US3] Extend `crates/apiman-cli/tests/workspace.rs` with the HTTP mock server. Send one request, and close the workspace during a slow request with `Ctrl+Q` and with `SIGTERM`. Confirm the exit code, the terminal mode, and zero temporary files (SC-014). Depends on T058 and T068.

**Checkpoint**: The three P1 stories are complete. This is the MVP of the workspace.

---

## Phase 6: User Story 2 - Operate Everything With Keyboard or Mouse (Priority: P2)

**Goal**: Each action has a key and a help entry. The mouse operates tabs, items, buttons, and scroll areas.

**Independent Test**: Run `cargo test -p apiman-tui --test keyboard --test mouse`.

### Implementation for User Story 2

- [X] T073 [P] [US2] Implement the help overlay (`F1`, `?`) in `crates/apiman-tui/src/app/help.rs` and `crates/apiman-tui/src/render/help.rs`. The key table supplies each row, with the groups of `tui.context.*`. The overlay scrolls and draws only the visible rows (FR-028).
- [X] T074 [P] [US2] Implement the mouse in `crates/apiman-tui/src/input/mouse.rs` with the "Mouse" section of `workspace-ui.md` (R10, FR-029, FR-030). A click uses the last region that contains the position. The wheel moves only the area below the pointer by 3 rows, and the focus stays.
- [X] T075 [US2] Complete the regions in the files of `crates/apiman-tui/src/render/`. Each tab, tree row, field, list entry, button, result row, and scroll area adds its `HitTarget` to `LayoutCache.regions` of `data-model.md`. The buttons in the status bar and in the dialogs send the same action as their keys (FR-005, FR-029). Depends on T073 and T074.
- [X] T076 [US2] Apply the mouse preference in `crates/apiman-tui/src/runtime.rs` and `crates/apiman-tui/src/terminal.rs`. A change of `Preferences.mouse` starts or stops the mouse capture immediately (FR-079). Depends on T075.

### Tests for User Story 2

- [X] T077 [P] [US2] Write `crates/apiman-tui/tests/keyboard.rs` (SC-002). Prove that each `Action` of a user has a key and a help text. Prove that no context has the same key two times. Do the full set of tasks of User Stories 1 and 3 with keys only (FR-026, FR-027, FR-028, FR-078). Depends on T075.
- [X] T078 [P] [US2] Write `crates/apiman-tui/tests/mouse.rs` (SC-003). Do the same tasks with the mouse. Test each row of the "Mouse" section of `workspace-ui.md`, a click outside an open dialog, and the wheel above a panel without the focus. Depends on T076.

### Visual clarity (added after the first manual test, 2026-12-31)

- [X] T101 [US2] Paint the surfaces and the colors of the "Colors" section of `workspace-ui.md` in `crates/apiman-tui/src/render/theme.rs`, `render/parts.rs`, and each panel (R19, FR-112, FR-113, FR-114).
- [X] T102 [US2] Implement the key hints in `crates/apiman-tui/src/render/hints.rs` with the "Key hints" section of `workspace-ui.md`. A click on a hint does its action (FR-115). Depends on T101.
- [X] T103 [US2] Show the cursor in each text field, and scroll a long text (FR-116). Show the next key in an empty panel (FR-117). Show `a` and `A` as different keys in the help. Add `Up` and `Down` to the dialogs. Depends on T101.
- [X] T104 [US2] Write `crates/apiman-tui/tests/look.rs`. Test the surfaces, the screen without color, the key of each hint, a click on a hint, and the cursor. Test the contrast in `render/theme.rs` (SC-018). Depends on T102 and T103.

**Checkpoint**: Users can do each task of the P1 stories with the keyboard and with the mouse.

---

## Phase 7: User Story 4 - Edit Externally and Copy Across Local or Remote Sessions (Priority: P2)

**Goal**: Users edit a body in their own editor and copy real values to the correct clipboard.

**Independent Test**: Run `cargo test -p apiman-tui --test external_editor`. Do the copy table of the quickstart guide.

### Implementation for User Story 4

- [X] T079 [P] [US4] Implement `crates/apiman-tui/src/external_editor.rs`, and connect `Ctrl+E` in `crates/apiman-tui/src/runtime.rs` with the steps of R12 (FR-016, FR-017, FR-067). Add `tempfile` to the crate.
  - Select the field with the "Target" rule of R12. If no field is visible, show `tui.error.editor_no_body`.
  - Log `editor_failed` after an error (FR-046).
  - Split `VISUAL` or `EDITOR` without a shell. Unit tests cover quotes, spaces, and an empty value.
  - Create the private directory in `tmp` of `user-files.md`. Delete it in all cases, also after a panic or a signal.
  - Drop the `EventStream` before the editor starts. During the edit, handle task messages, but draw no frame.
  - Ignore `SIGINT` during the edit. `SIGTERM` and `SIGHUP` close the workspace.
  - Use the `tui.error.editor_*` keys. After each error, the old text stays.
- [X] T080 [P] [US4] Implement `crates/apiman-tui/src/clipboard.rs` with the table and the rules of R11 (FR-032, FR-033, FR-034, FR-081). Add `arboard` and `base64` with the features of R2.
  - Put the selection into a pure function with the mode, the variables, and the tmux answers. Unit tests check each table row.
  - Write the OSC 52 sequence between two frames. Above 74,994 encoded bytes, copy nothing and show a notice.
  - Keep one `arboard` object until the exit. A native copy accepts at most 32 MiB.
  - Log `clipboard_failed` after an error, without the text (FR-046).
- [X] T081 [US4] Implement the copy actions `y` and `Y` in `crates/apiman-tui/src/app/copy.rs` with the "Copy" section of `workspace-ui.md`. Copy the selected value, a header, the full body, or the visible rows. The status message tells when the text contains a secret, but it never shows the value (FR-031, FR-080). Depends on T080.

### Tests for User Story 4

- [X] T082 [P] [US4] Write `crates/apiman-tui/tests/external_editor.rs` with small editor scripts, for Unix only (SC-005). Run the workspace in the pseudo-terminal of T035, and confirm the terminal mode and the screen after each editor exit. Depends on T079. Test these items:
  - Text with CRLF, Unicode characters, no last line end, and an empty text, which all return without a change
  - An editor with an error code, a missing editor, invalid UTF-8, and text above 32 MiB
  - A run that ends during the edit, and `Ctrl+C` in the editor
  - The mode `0600` of the file, and zero files after the edit (SC-014)
  - The selected text field, the first visible text field, and a request without a text field (FR-016)
- [X] T083 [P] [US4] Extend `crates/apiman-tui/tests/safety.rs` and `crates/apiman-tui/tests/keyboard.rs` with the copy actions. Use a fake writer for both clipboard methods. Confirm exactly one write for each copy, the real value, and the mask on the screen (FR-034, FR-080). Confirm that a text above the limit causes a notice and no write (FR-081). Depends on T081.

**Checkpoint**: Large bodies and remote sessions work. The screen still shows only masks.

---

## Phase 8: User Story 5 - Manage Collection Changes With Git Inside the Workspace (Priority: P3)

**Goal**: Users review, stage, commit, pull, and push changes in the Git panel.

**Independent Test**: Run `cargo test -p apiman-core --test git --test git_process`. Then run
`cargo test -p apiman-tui --test git_panel`.

### Implementation for User Story 5

- [X] T084 [US5] Add `GitCancel` and `with_cancel` to `crates/apiman-core/src/git/mod.rs`, and check the flag in the wait loop of `crates/apiman-core/src/git/process.rs`. A cancel uses the stop step of the timeout. Add `GitError::Cancelled` to `crates/apiman-core/src/git/error.rs`, with its text in `crates/apiman-core/i18n/en.yml`. Extend `crates/apiman-core/tests/git_process.rs` with a cancel that leaves no `index.lock` file (R15, FR-085).
- [X] T085 [US5] Add `unstage` and `diff_untracked` to `crates/apiman-core/src/git/mod.rs` with the rules of `crate-changes.md` and R15. Exit code 1 of `git diff --no-index` is a success (FR-084, FR-087). Extend `crates/apiman-core/tests/git.rs`. Depends on T084. Test these items:
  - Unstage before the first commit, for a new file, a deleted file, and a renamed file. The working files stay the same.
  - Unstage of a list with a conflicted file, which gives `Conflict` and changes nothing
  - An untracked text file, an empty file, a binary file, and a name with a leading dash
- [X] T086 [US5] Implement the Git tasks in `crates/apiman-tui/src/tasks/git.rs` with `spawn_blocking` and one `GitCancel` for each action. After each action, read the status again. After a pull, also reload the collection with the rules of T049 (FR-040, FR-066). Log `git_finished` and `git_failed` (FR-046). Depends on T085.
- [X] T087 [US5] Implement the panel state in `crates/apiman-tui/src/app/git.rs` with the Git keys of `workspace-ui.md`. Depends on T086.
  - Follow `Workspace.git`, `GitPanelState.availability`, `GitPanelState.status`, `GitPanelState.selected`, `GitPanelState.diff`, `GitPanelState.list_top`, `GitPanelState.diff_top`, `GitPanelState.message`, and `GitPanelState.action` in `data-model.md`.
  - Show the changes of the full repository. Put files with a conflict in their own group (FR-036, FR-082, FR-083).
  - Stage, unstage, and commit. A failed commit keeps the message (FR-038).
  - A pull with unsaved edits opens the prompt of T048 first (FR-086). Obey each rule of FR-101: refuse a pull during a run. During a pull, refuse a run, a create, a rename, and a delete. During each Git action, refuse a reload and a different collection.
  - Quit during an action opens the dialog with wait, stop, and cancel (FR-085). Add the Git action to the `Ctrl+C` rule of T068.
- [X] T088 [US5] Implement `crates/apiman-tui/src/render/git.rs`. The panel replaces the editor and the response viewer (`Ctrl+G`). Depends on T087.
  - Show the branch, the file groups, the diff, the commit message, and the result of the last action (FR-035, FR-037, FR-039).
  - Draw only the visible rows of the diff. Mask the secrets and escape the control characters (FR-044, FR-088).
  - Show a translated text without a repository, without `git`, and without a remote branch (FR-041).
  - Add the mouse regions of the Git files and the scroll areas (FR-029, FR-030).

### Tests for User Story 5

- [X] T089 [US5] Write `crates/apiman-tui/tests/git_panel.rs` with temporary repositories and a local remote. Depends on T088. Test these items:
  - Status, diff, stage, unstage, commit, push, and pull with keys only (SC-002)
  - A key press during a slow push, and the cancel of a push (FR-040)
  - A pull that changes request files. The selected item stays selected, and an open request without edits shows the new content (FR-066).
  - A pull during a run, a run during a pull, and `Ctrl+R` and `Ctrl+O` during a push, which each show a notice (FR-101)
  - A pull with unsaved edits, and a pull that finds a conflict (FR-083, FR-086)
  - A staged file outside the collection, which the panel shows (FR-082)
  - No repository, no `git` program, no remote branch, and an unavailable remote (FR-041)
  - A quit during an action, with each choice of the dialog (FR-085)
- [X] T090 [US5] Extend the test files `safety.rs`, `keyboard.rs`, `mouse.rs`, and `frames.rs` in `crates/apiman-tui/tests/` with the Git panel. Use a diff and a file name with control characters and known secrets. Measure the reaction time during a Git action (SC-007, SC-008, SC-011). Depends on T089.

**Checkpoint**: Users can share collection changes without a different terminal.

---

## Phase 9: User Story 7 - Use the Interface in a Preferred Language (Priority: P3)

**Goal**: The application supplies complete texts in English, Brazilian Portuguese, and Spanish.

**Independent Test**: Run `cargo test -p apiman-core --test i18n`. Then run `cargo test -p apiman-tui --test i18n`.

### Implementation for User Story 7

- [X] T091 [US7] Add `EmbeddedCatalogs` to `crates/apiman-core/src/i18n.rs` with the definition of `crate-changes.md`. Create `crates/apiman-core/i18n/pt-BR.yml` and `crates/apiman-core/i18n/es.yml` with each key of `en.yml`, also the texts of the run command (R17, FR-102, FR-103). Extend `crates/apiman-core/tests/i18n.rs`: all catalogs have the same keys and the same argument names (SC-009).
- [X] T092 [US7] Use `EmbeddedCatalogs` in `crates/apiman-cli/src/locale.rs` and `crates/apiman-cli/src/app.rs`, and remove `NoCatalogs`. Depends on T091.
  - The workspace selects the flag, then `APIMAN_LOCALE`, and then `Preferences.language` of `data-model.md`. The run command ignores the preference (FR-055, FR-104).
  - An unknown locale gives English text and a warning. In the workspace, the status bar shows it.
  - Extend `crates/apiman-cli/tests/usage.rs` with `--locale pt-BR`, `--locale es`, and a saved preference that `apiman run` ignores.
- [X] T093 [US7] Add the three languages to the overlay in `crates/apiman-tui/src/preferences.rs` from `EmbeddedCatalogs::LOCALES`. A notice tells the user that the language applies at the next start. Depends on T091.

### Tests for User Story 7

- [X] T094 [US7] Write `crates/apiman-tui/tests/i18n.rs` with the "Tests" section of `i18n-keys.md` (SC-009). Depends on T092 and T093. Test these items:
  - Each `tui.` key in the source is in the English catalog, and each `tui.` key in the catalog is in use (FR-049)
  - Each panel, dialog, and overlay in each language at 80 columns and 24 rows, with a correct layout (FR-105)
  - A test language with missing entries, which shows the English text (FR-050)
  - A saved language, which the next start uses. Put this test into `crates/apiman-cli/tests/workspace.rs`.

### Credentials of a request (added 2026-12-31)

- [X] T105 Mask the secret fields of a sent request and their encoded form in the responses and the reports (R20, FR-118). Change `crates/apiman-engine/src/runner.rs`, `ProtocolExecutor` in `crates/apiman-core/src/protocol.rs`, and `crates/apiman-proto-http/src/auth.rs`. Test it with an echo server in `crates/apiman-cli/tests/redaction.rs`. `Y` copies the real text of the rows (FR-080).
- [X] T106 [US1] Show the list of values of a choice, and select one with the keys or the mouse (FR-119). Implement it in `crates/apiman-tui/src/app/choices.rs` and `crates/apiman-tui/src/render/choices.rs`. A cleared section comes back when its choice is set again. Test it in `tests/editor.rs`, `tests/keyboard.rs`, `tests/mouse.rs`, and `tests/look.rs` of the crate.
- [X] T107 [US1] Use the list of T106 in the preferences form for the language, the clipboard, and the limits (FR-056, FR-119). Change `crates/apiman-tui/src/preferences.rs`, `src/app/choices.rs`, and `src/render/preferences_form.rs`. Test it in `tests/keyboard.rs`.
- [X] T108 [US1] Create a collection with `Ctrl+N` (FR-120). Implement `Collection::create` in `crates/apiman-core/src/collection/manage.rs`, and the prompt and the job in `src/app/manage.rs` and `src/tasks/files.rs` of `crates/apiman-tui`. Test it in `tests/manage.rs` of both crates.

**Checkpoint**: All user stories are complete. Each text exists in three languages.

---

## Phase 10: Polish & Cross-Cutting Concerns

**Purpose**: Complete the documentation and verify the full feature.

- [X] T095 [P] Update `README.md` with ASD-STE100 rules. Add `apiman-tui` to the crate list, the use of the workspace, the user files, and the build commands for each preset. Update the quality commands and the exit codes. State the clipboard limit of X11 and Wayland from the "Risks" table of the plan. Remove the statement that the terminal interface is not built.
- [X] T096 [P] In `crates/apiman-tui/tests/boundaries.rs` and `crates/apiman-cli/tests/boundaries.rs`, require that the direct dependencies are equal to the plan table. Remove each unused dependency and feature from `crates/apiman-tui/Cargo.toml` (FR-094).
- [X] T097 [P] Add `cargo test -p apiman-cli --no-default-features` to the "Quality checks" section of `specs/004-interactive-tui/quickstart.md`. The tests in `crates/apiman-cli/tests/no_protocols.rs` need this command (SC-017).
- [X] T098 Run `cargo +1.88 test --workspace --locked`. Correct each dependency version in `Cargo.toml` that needs a newer compiler.
- [X] T099 Run `cargo test --release --workspace -- --ignored`. For each test above its time limit, correct the related code in `crates/apiman-tui/src/` or `crates/apiman-core/src/` (SC-001, SC-004, SC-011). Do not change a limit.
- [X] T100 Do all steps in `specs/004-interactive-tui/quickstart.md`, with the manual scenarios and the copy table. Compare the size of the two program files (SC-010). Correct each difference between the result and the guide. Record each manual scenario that you cannot do, for example on macOS, on Windows, or without tmux.

---

## Dependencies & Execution Order

### Phase Dependencies

```text
Phase 1 --> Phase 2 --> Phase 3 US6 --> Phase 4 US1 --> Phase 5 US3 --> Phase 6 US2 --+
                                                                                      |
        +-----------------------------------------------------------------------------+
        |
        +--> Phase 7 US4 --> Phase 8 US5 --> Phase 9 US7 --> Phase 10
```

### User Story Dependencies

- **US6 (P1)**: It needs Phase 2. It supplies the event loop, the layout, and the safety path for all other stories.
- **US1 (P1)**: It needs US6. T038 to T041 change only `apiman-core` and can start after Phase 2.
- **US3 (P1)**: It needs the open request and the save steps of US1. T059 to T063 need only Phase 2.
- **US2 (P2)**: It needs US1 and US3, because its tests do their tasks.
- **US4 (P2)**: It needs US3 for the copy of response text. T083 extends the keyboard test of US2.
- **US5 (P3)**: It needs US1 and US3, because T087 extends the cancel rule of T068. T089 and T090 extend the tests of US2. T084 and T085 change only `apiman-core` and can
  start after Phase 1.
- **US7 (P3)**: It needs the texts of all other stories. The translations are then done one time.

### Within Each User Story

- Do the tasks in ID order. A `Depends on` note gives the exact prerequisites.
- T013, T014, and T015 are the longest chain in Phase 2.
- T016, T019, T021, T022, T024, T028, T030, T031, and T037 are the longest chain in US6.
- T038, T039, T044, T045, T046, T048, T050, and T054 are the longest chain in US1.
- T059, T063, T064, T065, T066, T068, and T070 are the longest chain in US3.

### Parallel Opportunities

- Phase 1: T003 and T004
- Phase 2: T005, T006, T007, and T008. Then T010, T011, and T012.
- US6: T016, T017, and T020. Then T018 and T019. Then T025, T026, and T027. Then T033 to T036.
- US1: T038 and T042. Then T043 and T044. Then T051 and T052. Then T053 to T057.
- US3: T059 and T061. Then T060, T062, and T063. Then T069, T070, and T071.
- US2: T073 and T074. Then T077 and T078.
- US4: T079 and T080. Then T082 and T083.
- US5: T084 and then T085. This chain can run in parallel with Phases 2 to 7.
- Phase 10: T095, T096, and T097
- Some `[P]` tasks also change the catalogs, the key table, `Cargo.toml`, `Cargo.lock`, or `src/app/mod.rs`. Merge these
  small changes one at a time.

---

## Parallel Examples

```bash
# Phase 2
Task: "T005 Extend crates/apiman-core/src/protocol.rs"
Task: "T006 Add field access to crates/apiman-core/src/collection/document.rs"
Task: "T007 Add find_root and environments to crates/apiman-core/src/collection/mod.rs"
Task: "T008 Add spans to crates/apiman-core/src/redact.rs"

# User Story 6, after Phase 2
Task: "T016 Implement crates/apiman-tui/src/paths.rs"
Task: "T017 Implement crates/apiman-tui/src/text.rs"
Task: "T020 Implement crates/apiman-tui/src/terminal.rs"

# User Story 1, after User Story 6
Task: "T038 Create crates/apiman-core/src/collection/manage.rs"
Task: "T042 Implement crates/apiman-tui/src/input/text_input.rs"

# User Story 3, after T059
Task: "T060 Implement crates/apiman-tui/src/viewer/index.rs"
Task: "T062 Implement crates/apiman-tui/src/viewer/search.rs"
Task: "T063 Implement crates/apiman-tui/src/app/responses.rs"

# User Story 2, after User Story 3
Task: "T073 Implement crates/apiman-tui/src/app/help.rs"
Task: "T074 Implement crates/apiman-tui/src/input/mouse.rs"

# User Story 4
Task: "T079 Implement crates/apiman-tui/src/external_editor.rs"
Task: "T080 Implement crates/apiman-tui/src/clipboard.rs"
```

User Story 7 has no parallel group.

---

## Implementation Strategy

### MVP First

1. Complete Phases 1 and 2. The headless output stays the same.
2. Complete Phase 3. `apiman` opens a safe, empty workspace (US6).
3. Complete Phase 4. Users can browse and edit collections (US1).
4. Complete Phase 5. Users can send requests and read responses (US3).
5. Stop and run the independent test of each story. These three P1 stories are the MVP.

### Incremental Delivery

1. Add US2 for the mouse and the help overlay.
2. Add US4 for the external text editor and the clipboard.
3. Add US5 for the Git panel.
4. Add US7 for the translations.
5. Complete Phase 10 before the merge.

### Parallel Team Strategy

After Phase 2, a second developer can do the `apiman-core` tasks T038 to T041, T059, T084, and T085. The
same developer can then do T060 to T062, because these files do not need the event loop.
