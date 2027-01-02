---

description: "Task list for the environment management"
---

# Tasks: Environment Management

**Input**: Design documents from `/specs/007-environment-management/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/](./contracts/)

**Tests**: The specification requires automated tests (SC-003 to SC-010). This list contains them.

**Organization**: Each user story has one phase, in the sequence of the specification. Each phase ends with a
checkpoint.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: The task can run in parallel with adjacent `[P]` tasks. It changes different files.
- **[Story]**: The user story of the task, for example `[US1]`.
- The text `data-model.md` identifies [data-model.md](./data-model.md). It is the source for field rules.
- The text `R1` to `R17` identifies a decision in [research.md](./research.md).
- The names `files.md`, `core-environments.md`, `workspace-ui.md`, and `i18n-keys.md` identify files in
  [contracts/](./contracts/).
- **Maintainer**: The user must do or approve the task.

## Rules for Every Task

- Section XI of the constitution applies to each task. Run the "Quality checks" of [quickstart.md](./quickstart.md)
  before you complete a task. The `--ignored` tests and the license check are necessary only in the last phase.
- A task that adds code also adds unit tests in the same source file.
- An integration test task comes after the code that it tests. A commit with failing tests would break section XI.
- If a later task uses an internal item first, mark the item with `#[cfg_attr(not(test), expect(dead_code))]`. The later
  task removes the mark.
- Obey the "Design Rules" of the plan. Add no crate. `Cargo.lock` does not change.
- Add each new text to `en.yml`, `pt-BR.yml`, and `es.yml` in `crates/apiman-core/i18n/` in the same task (FR-044).
- Do not write a protocol name or a payload path in `crates/apiman-tui/src`. This rule includes comments and the word
  `http`. A test enforces it.
- A task that adds an action also adds its row to the key table and its `tui.action.*` text. It also updates the lists
  in `crates/apiman-tui/tests/keyboard.rs`, because a test compares them.
- `update()` does no input or output. `render()` reads no file and starts no task.
- A type with a secret value has a `Debug` form without this value. An error and a log entry never contain a value.
- Do not use `unsafe` code or the `print` macros.
- Change an existing test only if this feature changes the behavior that it examines (SC-009).
- Mark a test with a time limit with `#[ignore]`.
- A test never uses the user directories or the Git configuration of the developer. It uses temporary directories.
- If a task changes a contract, update the contract in the same commit.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Create the module files. No behavior changes.

- [X] T001 Create the new module files of the plan tree in `specs/007-environment-management/plan.md`. Each file has one module comment. Declare these modules:
  - `crates/apiman-core/src/collection/environments.rs`, `crates/apiman-core/src/collection/environment_document.rs`, and `crates/apiman-core/src/git/secret_file.rs`
  - `crates/apiman-tui/src/remembered.rs`, `app/environment.rs`, `app/environment_editor.rs`, and `render/environment_editor.rs`

**Checkpoint**: All builds succeed, and all existing tests pass without a change.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Add the documents, the names, the list, and the window rules that several stories need.

**⚠️ CRITICAL**: T006 must come before the first create. Without it, a clone of a new environment cannot run.

- [X] T002 Add the errors of "New errors" in `core-environments.md` to `crates/apiman-core/src/error.rs` and to the three catalogs. Each error has its key and its arguments in `CoreError::KEYS`.
- [X] T003 [P] Add `prepare_private` to `crates/apiman-core/src/collection/write.rs` (R4, FR-050). A new file gets the mode `0600` on Unix. An existing file keeps its mode. Test both cases in the same file.
- [X] T004 [P] Add `environment_name` to `crates/apiman-core/src/collection/environments.rs` (R2, FR-006). Move the shared file name rules out of `file_stem` in `crates/apiman-core/src/collection/manage.rs`. `file_stem` keeps its results. Names such as `environments` and `folder` are valid for an environment.
- [X] T005 [P] Implement `EnvironmentDocument` in `crates/apiman-core/src/collection/environment_document.rs` (R1, FR-010 to FR-012). Follow `EnvironmentDocument.name`, `EnvironmentDocument.path`, `EnvironmentDocument.tree`, `EnvironmentDocument.saved_tree`, and `EnvironmentDocument.fingerprint` in `data-model.md`.
  - Return `EnvironmentVariable.name`, `EnvironmentVariable.value`, `EnvironmentVariable.secret`, `EnvironmentVariable.disabled`, and `EnvironmentVariable.has_variants` of `data-model.md` in the sequence of the file.
  - Implement the plain edits of "Edits of a variable": add, rename, value, disable, and remove. The secret mark comes in T030.
  - An empty file becomes a mapping with `name`. A value with variants gives `VariableHasVariants`.
- [X] T006 [P] Add the rule for a missing own secret file to `load_dotenv` in `crates/apiman-core/src/variables/dotenv.rs` (R9, FR-054, FR-059, "Missing secret file" in `files.md`). Extend `crates/apiman-core/tests/variables.rs` with each row of this table. Add a run without the file to `crates/apiman-cli/tests/run.rs`:
  - A request with only plain variables works. The file `.env` has no effect.
  - A request with a missing secret fails, and the error contains the name of the variable.
  - The headless run reads no remembered environment (FR-037). The test first writes an `environments.yml` of "Remembered environments" in `files.md` to a temporary state directory. This file names the collection and an existing environment.
- [X] T007 Implement `environment_entries` and `open_environment` in `crates/apiman-core/src/collection/environments.rs`. Depends on T004 and T005.
  - Follow `EnvironmentEntry.name` and `EnvironmentEntry.state` in `data-model.md`.
  - Follow `EnvironmentSummary.variables`, `EnvironmentSummary.has_secrets`, `EnvironmentSummary.secret_file`, `EnvironmentSummary.own_secret_file`, `EnvironmentSummary.secret_file_exists`, and `EnvironmentSummary.secret_file_shared` in `data-model.md`.
  - A damaged file gives the state `Damaged` and no error. A link to a file outside the collection gives `OutsideCollection` on open (FR-008).
- [ ] T008 Move the selector actions from `crates/apiman-tui/src/app/update.rs` to `crates/apiman-tui/src/app/environment.rs`. Only this module changes the active environment and the session. The behavior stays the same, and all existing tests pass without a change.
- [ ] T009 Let an overlay come back after a dialog, the help, or the log closes (R11, "While a window is open" in `workspace-ui.md`). Change `crates/apiman-tui/src/app/state.rs`, `app/update.rs`, `app/edits.rs`, `render/mod.rs`, and `runtime.rs` in the same crate. Depends on T008.
  - Add `Overlay::EnvironmentEditor`. Draw the editor or the selector below the dialog.
  - `F5`, `F6`, `Ctrl+R`, and `Ctrl+O` show `tui.notice.environment_window_open` while one of the two windows is open (FR-057).
  - All tests of other dialogs pass without a change.

**Checkpoint**: The core can read and edit an environment. The workspace has no new visible behavior, except for the
refused keys in the selector.

---

## Phase 3: User Story 1 - Create and Use an Environment (Priority: P1) 🎯 MVP

**Goal**: A user creates an environment with a plain variable, and the next send uses it.

**Independent Test**: Open a collection without environments. Create the environment `dev` with the variable `host`.
Send a request that uses `{{host}}`, and examine the address that the server receives.

- [X] T010 [US1] Implement `create_environment` in `crates/apiman-core/src/collection/environments.rs` (R8, FR-001, FR-007, FR-008, FR-053, "New environment" in `files.md`). Write the secret file first with `prepare_private`. Keep an existing one, and return this fact. Create the directory `environments` if it is missing. Depends on T003 and T007.
- [X] T011 [US1] Implement `save_environment` for plain variables in the same file (R7, FR-012, FR-013, FR-017). Add `EnvironmentWriteOptions` with `EnvironmentWriteOptions.file` of `data-model.md`. Do the checks of "Validation" in `data-model.md` before the write. Until T031, each secret value in the environment file gives `LiteralSecret`, and the save writes no file (FR-020). Depends on T007.
- [ ] T012 [US1] Add the operations and the events for list, create, open, and save to `crates/apiman-tui/src/tasks/mod.rs` and `crates/apiman-tui/src/tasks/files.rs`. The list event contains entries and not only names. Use the operation names of "Log" in `workspace-ui.md` (FR-028). Depends on T010 and T011.
- [ ] T013 [US1] Implement the state of the editor in `crates/apiman-tui/src/app/environment_editor.rs` (R11, FR-011, FR-014, FR-056). Depends on T009 and T012.
  - Follow `EnvironmentEditor.document`, `EnvironmentEditor.rows`, `EnvironmentEditor.secret_file`, `EnvironmentEditor.cursor`, `EnvironmentEditor.part`, `EnvironmentEditor.input`, `EnvironmentEditor.options`, and `EnvironmentEditor.modified` in `data-model.md`.
  - Add `AppState::environment_editor` of `data-model.md`. It is `None` while no editor is open.
  - Add `VariableRow` with `VariableRow.variable` of `data-model.md`.
  - Add a variable, and edit its name and its value. Secret variables are read-only rows until T033.
  - Add the context for the keys of the editor to `crates/apiman-tui/src/input/keys.rs` and `crates/apiman-tui/src/runtime.rs`.
- [ ] T014 [US1] Draw the editor in `crates/apiman-tui/src/render/environment_editor.rs` with the layout of "Environment editor" in `workspace-ui.md` (FR-018, FR-042, FR-043, FR-054). Show the name of the secret file. Mask each secret value. Send each name and each value through `text::line`. Depends on T013.
- [ ] T015 [US1] Add the save to `crates/apiman-tui/src/app/environment_editor.rs`. After a save, start a new redactor and a new token view, and keep the session (R13, FR-015). An error keeps the edits. Show `tui.notice.environment_saved`. The close returns the focus to the old panel (FR-057). It sets `AppState::environment_editor` of `data-model.md` to `None` and thus drops all secret values. Test this. Depends on T013.
- [ ] T016 [US1] Extend the selector in `crates/apiman-tui/src/app/environment.rs`, `render/environment.rs`, `input/keys.rs`, `input/mouse.rs`, and `render/hints.rs` (R12, "Environment selector" in `workspace-ui.md`). Depends on T009, T012, T014, and T015.
  - Add the context for its keys, the page and end keys, the error mark, and the row of buttons. A later story adds the buttons for rename and delete.
  - `e` and its button open the editor. On the row "no env", they show `tui.notice.no_environment_selected`.
  - Show the purpose and the key for a new environment if the collection has none (FR-009).
  - The first click selects a row, and a click on the selected row makes it active (FR-061). Draw only the visible rows (FR-043).
  - A run, a pull, and a token action still refuse the selector with a notice (FR-041).
- [ ] T017 [US1] Add the create prompt to `crates/apiman-tui/src/app/environment.rs`, and use `NameDraft` of `crates/apiman-tui/src/app/manage.rs` (FR-001, FR-002). An error keeps the typed name. After the create, clear the session, make the environment active, and open the editor. Show `tui.notice.environment_created`, or `tui.notice.secret_file_reused` for an existing secret file. Depends on T016.
- [X] T018 [P] [US1] Write `crates/apiman-core/tests/environments.rs`. Depends on T010 and T011.
  - Create, save, and read again. Each file is valid in the official schema.
  - Names of R2, equal names with different letter case, a damaged file, a missing directory, and a collection without `opencollection.yml`.
  - An existing file never changes. A link in `environments` to a directory or a file outside the collection gives an error.
- [ ] T019 [US1] Write `crates/apiman-tui/tests/environments.rs` with the acceptance scenarios of User Story 1. Use the fake executor of `crates/apiman-tui/tests/support/fake.rs` to read the address. Depends on T014, T015, and T017.
  - The open request, its edits, and its response do not change.
  - The selector, the editor, and the refused keys show the correct notices.

**Checkpoint**: The independent test of User Story 1 passes. Secret variables of existing files stay unchanged.

---

## Phase 4: User Story 2 - Edit the Variables of an Environment (Priority: P1)

**Goal**: A user changes an existing environment, and the file changes only where the user made an edit.

**Independent Test**: Open an environment file with comments, a disabled variable, and a field that the workspace does
not know. Change one value, save, and compare the file with its old content.

- [ ] T020 [US2] Add the other edits to `crates/apiman-tui/src/app/environment_editor.rs` and `crates/apiman-tui/src/input/keys.rs`: rename, disable, enable, remove, select a part, and move by a page (FR-010). A value with variants is read-only, and the line of the selected row explains this.
- [ ] T021 [US2] Add the dialogs for unsaved edits, a changed file, deleted comments, and the discard of all edits. Change `crates/apiman-tui/src/app/environment_editor.rs`, `app/edits.rs`, and `app/dialog.rs` in the same crate (FR-016, FR-017, "State of a save" in `data-model.md`). Depends on T020.
  - Each permission stays in `EnvironmentEditor.options` until the save ends.
  - `Ctrl+Q` asks about the environment first and about the request second. A cancel stops the exit.
- [ ] T022 [US2] Add the buttons and the click targets of the editor to `crates/apiman-tui/src/render/environment_editor.rs`, `render/layout.rs`, and `input/mouse.rs` ("Mouse" in `workspace-ui.md`, FR-038). Depends on T020.
- [X] T023 [P] [US2] Extend `crates/apiman-core/tests/environments.rs` with the edits. For a set of files in the stable form, a new value changes only the lines of this variable (SC-005, R16). Unknown fields, certificates, `extends`, typed values, variants, and descriptions stay. Test also an edit with a rename and a new value together.
- [ ] T024 [US2] Extend `crates/apiman-tui/tests/environments.rs` with the acceptance scenarios of User Story 2. Test each answer of each dialog, and a file that changes between the open and the save. A save of the active environment keeps the captured values and the cookies, and the next send uses the new value (FR-015). Depends on T021 and T022.

**Checkpoint**: User Stories 1 and 2 work with plain variables.

---

## Phase 5: User Story 3 - Use Secret Variables Safely (Priority: P1)

**Goal**: Secret values go only to a secret file that Git ignores, and they never appear without a user action.

**Independent Test**: Create a secret variable with a known value and send a request that uses it. Search for the value
in each collection file, in the log, and on each screen.

- [X] T025 [P] [US3] Implement `DotenvDocument` in `crates/apiman-core/src/variables/dotenv.rs` (R4, FR-050, "Secret file" in `files.md`). Follow `DotenvDocument.text` and `DotenvDocument.fingerprint` in `data-model.md`. An unsupported name gives `SecretNameNotSupported`.
- [X] T026 [US3] Write `crates/apiman-core/tests/secret_file.rs`. Test each value of the list in R4, `export`, comments at the end of a line, repeated names, and a missing last line end. Test also `CRLF`, a byte order mark, the size limit, and the file mode. Depends on T025.
- [X] T027 [P] [US3] Implement `secret_file_state` in `crates/apiman-core/src/git/secret_file.rs` with all values of `SecretFileState` in `data-model.md` (R5, FR-046, FR-048, FR-049). Do not use translated output of Git. A missing file uses its parent directory.
- [X] T028 [US3] Add the change of `.gitignore` to `crates/apiman-core/src/collection/environments.rs` (R6, FR-047, "Git rules for a secret value" in `files.md`). Write the exact line with its escapes, and do the check again. Refuse a link to a file outside the collection. Depends on T027.
- [X] T029 [US3] Write `crates/apiman-core/tests/secret_git.rs` with real repositories (SC-010). Depends on T027 and T028.
  - Test each row of "Git rules for a secret value" in `files.md`. Include a collection in a subdirectory, a lower `.gitignore` that cancels the line, and names with special characters.
  - Test a link, a repository without a commit, and a system without the `git` program.
  - After each permitted write, `git add --all` does not add the secret value.
- [X] T030 [US3] Add `mark_secret`, `unmark_secret`, and `credential_names` to `crates/apiman-core/src/collection/environment_document.rs` (R3, FR-019 to FR-022, FR-026, "Secret mark" in `files.md`). Use `is_secret_parameter` for the credential names. Each form is valid in the official schema.
- [X] T031 [US3] Extend `save_environment` in `crates/apiman-core/src/collection/environments.rs` with secret values, and add `create_secret_file` (R7, FR-020, FR-023, FR-051). Depends on T025, T028, T029, and T030.
  - Follow `SecretChange.name`, `SecretChange.value`, `SecretChange.replace`, and `EnvironmentWriteOptions.add_to_gitignore` in `data-model.md`.
  - Move each secret value that is already in the environment file (R17, FR-020). A value that cannot move gives `LiteralSecret`.
  - All checks come before the first write. The secret file uses `PathAccess`.
  - Extend `crates/apiman-core/tests/environments.rs`. An error in the second write leaves the new value in the secret file and the old environment file. Test the move with an edit of a different variable, with an existing entry, with variants, and with a disabled variable.
  - Extend `crates/apiman-core/tests/secret_git.rs`. With the states `Tracked` and `Unknown`, a save with a new or a moved value writes no file (FR-048, FR-049, SC-010).
- [ ] T032 [US3] Extend the open job in `crates/apiman-tui/src/tasks/files.rs` with the sources and the shared entries (R10, FR-025, FR-052). Follow `VariableRow.secret_value`, `VariableRow.source`, and `VariableRow.shared_with` in `data-model.md`. A value of the process or of the start option never leaves the job. Depends on T031.
- [ ] T033 [US3] Add the secret actions to `crates/apiman-tui/src/app/environment_editor.rs` and `crates/apiman-tui/src/render/environment_editor.rs` (FR-019, FR-022 to FR-025). Depends on T032.
  - Follow `VariableRow.typed`, `VariableRow.old_name`, and `EnvironmentEditor.revealed` in `data-model.md`. `F7` applies only to this editor, and the text field is masked.
  - The line of the selected row shows the source, a shared entry, a literal secret, or how to supply a missing value.
  - Show `tui.notice.secret_has_variables` (R15, FR-060), `tui.notice.secret_entry_kept`, and `tui.warning.literal_secret`.
- [ ] T034 [US3] Add the questions of a save to `crates/apiman-tui/src/app/environment_editor.rs` and `crates/apiman-tui/src/app/dialog.rs` ("Dialogs" in `workspace-ui.md`, FR-026, FR-047 to FR-049). Depends on T033.
  - Ask one time for each pair in `AppState::credential_names_asked` of `data-model.md`. One dialog shows all names of a save. A cancel adds no pair, so the next save asks again.
  - Add each new secret value and each value that moves to the redactor before the job starts (FR-027).
  - A cancel, a tracked file, a Git status that is not available, and each error keep the edits and write nothing.
- [ ] T035 [US3] Add the dialog for a missing secret file to `crates/apiman-tui/src/app/environment.rs` (R9, FR-059). It opens after the environment becomes active, one time for each environment in a session. It opens only for an enabled secret variable. It also opens at the start for `--env` with a name, but not for `--env <PATH>`. Depends on T031 and T034.
- [ ] T036 [US3] Extend `crates/apiman-tui/tests/environments.rs` with the acceptance scenarios of User Story 3. Test two environments with the same secret name, the sources, each dialog, and the notices. Depends on T034 and T035.
- [ ] T037 [US3] Extend `crates/apiman-tui/tests/safety.rs` and `crates/apiman-cli/tests/redaction.rs` with a known secret value (SC-004, FR-020, FR-024, FR-027, FR-028). Examine each OpenCollection file, the log, each screen with masks, and the reports. Use also hostile names and values in the selector and in the editor. Depends on T036.

**Checkpoint**: The independent tests of User Stories 1, 2, and 3 pass. This is the smallest version for a release.

---

## Phase 6: User Story 4 - Continue with the Last Environment (Priority: P2)

**Goal**: The workspace starts each collection with its last environment.

**Independent Test**: Select different environments in two collections. Close the workspace, open each collection again,
and read the status bar.

This story needs only User Story 1.

- [ ] T038 [P] [US4] Add the field `state` to `UserDirs` in `crates/apiman-tui/src/paths.rs` ("Remembered environments" in `files.md`). Extend the table of the tests in the same file for both systems.
- [ ] T039 [US4] Implement `RememberedEnvironments` in `crates/apiman-tui/src/remembered.rs` (R14, FR-029, FR-030, FR-036). Follow `RememberedEnvironments.entries` and the table of changes in `data-model.md`. Apply a size limit to the read. A damaged file counts as empty. Depends on T003 and T038.
- [ ] T040 [US4] Use the remembered environment at the start in `crates/apiman-tui/src/lib.rs` (FR-031 to FR-033). For a different collection, use it in the scan job in `crates/apiman-tui/src/tasks/files.rs`. Change `after_scan` in `crates/apiman-tui/src/app/collection.rs`. An environment from `--env` has priority. A missing one shows `tui.notice.environment_missing`. Depends on T039.
- [ ] T041 [US4] Write each selection and each create with an effect in `crates/apiman-tui/src/app/environment.rs`, `app/action.rs`, and `runtime.rs` in the same crate. The write runs directly in the runtime (R14). The first failed write shows `tui.warning.remember_environment`. Depends on T040.
- [ ] T042 [US4] Write `crates/apiman-tui/tests/remembered.rs` with the acceptance scenarios of User Story 4 (SC-003). Test 201 collections, an environment file outside the collection, a directory without write permission, and a path that is not UTF-8. Depends on T041.

**Checkpoint**: A restart keeps the environment. The collection contains no new file.

---

## Phase 7: User Story 5 - Rename and Delete an Environment (Priority: P3)

**Goal**: A user keeps the list of environments correct without a file manager.

**Independent Test**: Rename the active environment and send a request. Then delete this environment, and examine the
files and the status bar.

This story needs User Stories 3 and 4, because it changes the secret file and the remembered name.

- [ ] T043 [P] [US5] Implement `RunSession::rename_environment` in `crates/apiman-engine/src/session.rs` and `crates/apiman-engine/src/oauth2/store.rs` (R13, FR-035). Extend `crates/apiman-engine/tests/oauth2.rs`. After a rename, a request uses the stored token without a new token call.
- [X] T044 [P] [US5] Implement `rename_environment` in `crates/apiman-core/src/collection/environments.rs` (R8, R17, FR-003, FR-007, FR-020, FR-055, "Rename" in `files.md`). Extend `crates/apiman-core/tests/environments.rs` and `crates/apiman-core/tests/secret_git.rs`.
  - Test each row of "Rename" in `files.md`. After a rename without the own secret file, `load_dotenv` gives no error.
  - Test an existing new secret file, a damaged file, and a change of only the letter case. An environment file with a secret value gives `LiteralSecret` and no change.
  - Test an error after each step. No secret value is lost.
  - The Git rules apply to the new name of a secret file with a value (SC-010).
- [X] T045 [US5] Implement `delete_environment` in `crates/apiman-core/src/collection/environments.rs` (R8, FR-004, FR-058). Extend `crates/apiman-core/tests/environments.rs`. A shared file, a different file, and a link target outside the collection never disappear. Depends on T044.
- [ ] T046 [US5] Add the rename to `crates/apiman-tui/src/app/environment.rs`, `tasks/files.rs`, and `render/environment.rs` (FR-003, FR-034, FR-035). Use the name prompt and the Git dialogs of T034. Keep the session of the active environment, and change the remembered name. Show `tui.notice.environment_renamed`. Depends on T043 and T044.
- [ ] T047 [US5] Add the delete and its dialog to `crates/apiman-tui/src/app/environment.rs`, `app/dialog.rs`, and `render/environment.rs` (FR-004, FR-005, FR-034, FR-035, FR-058). Show the second choice only if `data-model.md` permits it with `EnvironmentSummary.own_secret_file` and `EnvironmentSummary.secret_file_shared`. A delete of the active environment clears the session. Show `tui.notice.environment_deleted`. Depends on T045 and T046.
- [ ] T048 [US5] Extend `crates/apiman-tui/tests/environments.rs` with the acceptance scenarios of User Story 5. Test also the row "no env", a damaged file, and a remembered name of a different environment. The dialog for a missing secret file also opens for a remembered environment at the start and after a change of the collection. Depends on T047.

**Checkpoint**: All user stories work.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Prove the operation, the languages, the time limits, and the release conditions of the full feature.

- [ ] T049 [P] Add the two windows and all new dialogs to `crates/apiman-tui/tests/support/places.rs`. `crates/apiman-tui/tests/i18n.rs` then examines them in three languages with 80 columns and 24 rows (SC-008, FR-044). Examine also 60 columns and 16 rows, and no color (FR-042). Correct each text that does not fit.
- [ ] T050 [P] Add one test for each task of this feature to `crates/apiman-tui/tests/keyboard.rs` and to `crates/apiman-tui/tests/mouse.rs` (SC-007, FR-038 to FR-040). The mouse test uses keys only for typed text. It starts with a click on the name in the status bar.
- [ ] T051 [P] Add tests with `#[ignore]` to `crates/apiman-tui/tests/frames.rs`. With 200 environments and 1,000 variables, a key shows its effect in less than 100 milliseconds (SC-006). The number of allocations of one frame is equal for 50 and 1,000 variables (FR-043).
- [ ] T052 [P] Update `README.md` (FR-045). Describe the create, the use of variables, the secret file, the Git rule, the clone and CI, and the remembered environment. Tell the user to replace a credential that was in a committed file ("Risks" in the plan). Add the keys.
- [ ] T053 [P] Update `specs/004-interactive-tui/contracts/workspace-ui.md` with the selector, the editor, and the dialogs. Link to `workspace-ui.md` of this feature. Update also these contracts:
  - `specs/004-interactive-tui/contracts/user-files.md`: the state directory and `environments.yml`
  - `specs/001-core-engine-foundation/contracts/core-api.md`: the exception of FR-118
- [ ] T054 Run all commands in "Quality checks" of `specs/007-environment-management/quickstart.md`, also with the Rust 1.88 toolchain. `git diff` shows no change of `Cargo.lock`. Compare the changed tests with SC-009. Depends on T049, T050, T051, T052, and T053.
- [ ] T055 Do "First environment", "Secret value in Git", and "Restart and clone" of `specs/007-environment-management/quickstart.md` with the real program on Linux. Record each difference as a new task in `specs/007-environment-management/tasks.md`. Depends on T054.
- [ ] T056 **Maintainer**: Do "First environment" and "Mouse only" of `specs/007-environment-management/quickstart.md` in a real terminal, and measure the time (SC-001, SC-002). Depends on T055.
- [ ] T057 **Maintainer**: Do "macOS and Windows" of `specs/007-environment-management/quickstart.md` before the release. Use the label `all-platforms` on the pull request for the automated tests. Depends on T055.

---

## Dependencies & Execution Order

### Phase Dependencies

```text
Phase 1 --> Phase 2 --> Phase 3 US1 --> Phase 4 US2 --> Phase 5 US3 --+--> Phase 7 US5 --> Phase 8
                                 |                                    |
                                 +--> Phase 6 US4 --------------------+
```

### User Story Dependencies

- **US1 (P1)**: It needs Phase 2. It supplies the selector, the editor, and the jobs.
- **US2 (P1)**: It needs the editor of US1.
- **US3 (P1)**: It needs the dialogs of US2. Its core tasks T025 to T031 need only Phase 2 and T011.
- **US4 (P2)**: It needs only US1. It can run in parallel with US2 and US3.
- **US5 (P3)**: It needs the Git rules of US3 and the remembered name of US4.

### Within Each User Story

- Do the tasks in ID order. A `Depends on` note gives the exact prerequisites.
- T004, T005, and T007 are the longest chain of the core in Phase 2. T008 and T009 are the chain of the workspace.
- T010, T012, T013, T014, T016, T017, and T019 are the longest chain in US1.
- T027, T028, T029, T031, T032, T033, T034, T035, T036, and T037 are the longest chain in US3.
- T038 to T042 have no parallel group after T038.

### Parallel Opportunities

- Phase 2: T003, T004, T005, and T006. The workspace tasks T008 and T009 can run at the same time.
- US1: T018 with T013 to T017
- US2: T023 with T020 to T022
- US3: T025 and T027. T026 needs only T025, and T028 needs only T027. T030 can run with both groups.
- US4: The full story can run in parallel with US2 and US3.
- US5: T043 and T044
- Phase 8: T049, T050, T051, T052, and T053
- Some parallel tasks also change the catalogs, the key table, or `state.rs`. US3 and US4 both change
  `app/environment.rs` (T035, T041) and `tasks/files.rs` (T032, T040). Merge these changes one at a time.

---

## Parallel Examples

```bash
# Phase 2, after T002
Task: "T003 Add prepare_private to crates/apiman-core/src/collection/write.rs"
Task: "T005 Implement crates/apiman-core/src/collection/environment_document.rs"
Task: "T006 Add the rule for a missing own secret file to crates/apiman-core/src/variables/dotenv.rs"
Task: "T008 Move the selector actions to crates/apiman-tui/src/app/environment.rs"

# User Story 1, after T012
Task: "T013 Implement the state of the editor in crates/apiman-tui/src/app/environment_editor.rs"
Task: "T018 Write crates/apiman-core/tests/environments.rs"

# User Story 2
Task: "T020 Add the other edits to crates/apiman-tui/src/app/environment_editor.rs"
Task: "T023 Extend crates/apiman-core/tests/environments.rs"

# User Story 3
Task: "T025 Implement DotenvDocument in crates/apiman-core/src/variables/dotenv.rs"
Task: "T027 Implement crates/apiman-core/src/git/secret_file.rs"

# User Story 4, in parallel with User Stories 2 and 3
Task: "T038 Add the state directory to crates/apiman-tui/src/paths.rs"

# User Story 5
Task: "T043 Rename the environment of the tokens in crates/apiman-engine/src/oauth2/store.rs"
Task: "T044 Implement rename_environment in crates/apiman-core/src/collection/environments.rs"
```

---

## Implementation Strategy

### MVP First

1. Complete Phases 1 and 2.
2. Complete Phase 3. Users can create an environment and use a plain variable (US1). Stop and run its independent test.
3. Complete Phases 4 and 5. The three P1 stories are the smallest version for a release.

Do not release US1 or US2 without US3. Users would put credentials into plain variables, and Git would then contain
them.

### Incremental Delivery

1. Add US4. It saves one step for each start.
2. Add US5. It completes the management.
3. Complete Phase 8 before the merge.

### Parallel Team Strategy

After Phase 3, a second developer can complete US4. The same developer can then do T043, because this task needs no
workspace code.
