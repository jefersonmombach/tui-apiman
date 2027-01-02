# Implementation Plan: Environment Management

**Branch**: `007-environment-management` | **Date**: 2027-01-01 | **Spec**: [spec.md](./spec.md)

## Summary

This feature adds the create, edit, rename, and delete of environments to the workspace. The workspace also remembers
the last environment of each collection.

`apiman-core` gets a document for environment files and a document for secret files. It also gets a Git check for secret
files. All rules that protect a secret value are in this crate, so tests do not need a terminal. `apiman-tui` gets an
editor window, more actions in the selector, and a file with the remembered environments. `apiman-engine` only gives
stored tokens to the new name of an environment. [research.md](./research.md) gives the reason for each decision.

## Technical Context

**Language/Version**: Rust, edition 2024, `rust-version = "1.88"`

**Primary Dependencies**: No new crate. The feature uses `tempfile`, `ratatui`, `crossterm`, and the system `git`.

**Storage**: Environment files and secret files of the collection, and `environments.yml` in the state directory of the
user

**Testing**: `cargo test` with temporary directories, real Git repositories, and `TestBackend`

**Target Platform**: Linux, macOS, and Windows. The prototypes ran only on Linux.

**Project Type**: Changes to the crates of the Cargo workspace

**Performance Goals**: SC-006 (100 ms reaction with 200 environments and 1,000 variables)

**Constraints**:

- No secret value goes to an OpenCollection file, to the log, or to a file that Git can add.
- `update()` does no input and no output. Jobs on the blocking pool read and write the files.
- `render()` draws only the visible rows, and a draw occurs only after a change.
- Every write is atomic, and no create or rename replaces a file.

**Scale/Scope**: 61 functional requirements, 5 user stories, and 10 success criteria

No item needs clarification.

## Constitution Check

*GATE: This check passed before Phase 0 and again after Phase 1. It found no new violation.*

| Principle | Result | Evidence |
|-----------|--------|----------|
| I. Scope and roadmap | Pass | Environments do not depend on a protocol. |
| II. English and ASD-STE100 | Pass | Only the files in `i18n/` contain other languages. |
| III. i18n design | Pass | Three catalogs contain all texts. See [i18n-keys.md](./contracts/i18n-keys.md). |
| IV. Modular workspace | Pass | The core has no network or TUI crate. The boundary tests continue to apply. |
| V. Low RAM use | Pass | The close of the editor drops its content. The draw uses only visible rows. |
| VI. Terminal and logs | Pass | Each action has a key and a click target. See [workspace-ui.md](./contracts/workspace-ui.md). |
| VII. OpenCollection and Git | Pass | The schema tests include each form of R3. The system `git` does the check of R5. |
| VIII. Security and privacy | Pass | See R4 to R8, R10, R13, and R17. No permission can skip the Git check. |
| IX. Network and TLS | Not applicable | This feature makes no network call. |
| X. Headless engine and CLI | Pass, with items D5 and D6 | The run command does not use the remembered environment. |
| XI. Quality checks | Pass | The CI workflow already runs all checks with `--workspace`. |
| XII. Releases | Pass | No preset and no dependency changes. |

## Project Structure

### Documentation (this feature)

```text
specs/007-environment-management/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── files.md                 # Environment file, secret file, .gitignore, and remembered file
│   ├── core-environments.md     # Additions to core and engine
│   ├── workspace-ui.md          # Selector, editor, keys, mouse, and dialogs
│   └── i18n-keys.md
├── checklists/requirements.md
└── tasks.md                     # /speckit-tasks creates this file
```

### Source Code (repository root)

```text
README.md                        # How to create an environment and where to keep secrets
crates/
├── apiman-core/
│   ├── i18n/{en,pt-BR,es}.yml
│   ├── src/
│   │   ├── collection/environments.rs  # New: entries, create, save, rename, and delete
│   │   ├── collection/environment_document.rs  # New: edits of one file
│   │   ├── collection/write.rs  # Private mode for a new file
│   │   ├── collection/manage.rs # Shared rules for file names
│   │   ├── variables/dotenv.rs  # DotenvDocument, and the missing own secret file
│   │   ├── git/secret_file.rs   # New: state of a secret file
│   │   └── error.rs
│   └── tests/                   # environments.rs, secret_file.rs, secret_git.rs, and variables.rs
├── apiman-engine/
│   ├── src/oauth2/store.rs      # New name for the tokens of an environment
│   ├── src/session.rs
│   └── tests/oauth2.rs
├── apiman-tui/
│   ├── src/
│   │   ├── remembered.rs        # New: file of the remembered environments
│   │   ├── paths.rs             # State directory
│   │   ├── lib.rs               # Remembered environment at the start
│   │   ├── runtime.rs           # Contexts and effects
│   │   ├── tasks/{mod,files}.rs # Jobs for environments
│   │   ├── app/environment.rs   # New: selector, active environment, and its dialogs
│   │   ├── app/environment_editor.rs  # New: state of the editor and the save
│   │   ├── app/{state,update,action,dialog,edits,collection,manage}.rs
│   │   ├── input/{keys,mouse}.rs
│   │   └── render/              # environment.rs, environment_editor.rs (new), hints.rs, layout.rs, and mod.rs
│   └── tests/                   # environments.rs, remembered.rs, and the existing files
└── apiman-cli/
    └── tests/                   # run.rs (run after a clone) and redaction.rs
```

**Structure Decision**: No new crate is necessary. `apiman-core` owns the file formats and the Git check. `apiman-tui`
owns the windows and the remembered environments.

## Implementation Order

1. Add the private mode, `EnvironmentDocument`, and the rule for a missing own secret file to `apiman-core`.
2. Add the list and the open of environments to `Collection`.
3. Add the overlay that comes back after a dialog, and refuse a send and a run in the selector.
4. Add the create of an environment and the editor for plain variables. This step completes the stories 1 and 2.
5. Add `DotenvDocument`, the Git check, secret variables, their sources, and all dialogs of a save. This step
   completes story 3.
6. Add the remembered environment (story 4). This step needs only the selector.
7. Add rename and delete, with the tokens and the remembered name (story 5).
8. Complete the translations, update the README and the older contracts, and run the quickstart guide.

Until step 5 is complete, the editor shows secret variables as read-only rows. No version can thus write a secret value
without the checks.

## Design Rules

- **Tree first**: The YAML tree is the source of truth. Each edit changes one node.
- **Core decides**: Only `save_environment` and `rename_environment` write secret values. They always do the Git check.
- **Ask before the first write**: A question never appears between two writes of one save.
- **Mask first**: `update()` adds a new secret value to the redactor before it starts the job.
- **Fresh files**: Each job reads the files again. A summary on the screen gives no permission.
- **No value of the process**: The source of such a value reaches the editor. The value does not.
- **One place for the environment**: Only `app/environment.rs` changes the active environment and the session.

## Specification Updates

The user approved the items S1 to S6 on 2027-01-01. The items S7 to S9 come from the analysis on the same day, and the
user requested their correction. The specification contains all changes, and FR-118 of feature 001 contains the
exception of S1.

| Item | Earlier text | Change |
|------|--------------|--------|
| S1 | FR-118 of feature 001: a missing `dotEnvFilePath` file gives an error. | A missing own secret file counts as empty. All other paths keep the error. See FR-059 and R9. |
| S2 | Edge case: a missing secret file always gives a message. | The message appears only if the environment has a secret variable. See R9. |
| S3 | FR-006 refuses path separators and control characters. | Also refuse names that a file cannot have on each system. See R2. |
| S4 | Feature 004: a click on a row of the selector makes it active. | The first click selects the row. A click on the selected row makes it active. See FR-061 and R12. |
| S5 | FR-055 has no Git rule for a rename. | The rules FR-046 to FR-049 also apply to the new name of the secret file. See R8. |
| S6 | FR-021 has no rule for a value with variants or variables. | A value with variants cannot get the mark. A value with variables gives a notice. See FR-060, R3, and R15. |
| S7 | FR-049 permits a write without the Git status after a permission. | The workspace refuses this write. See R5. |
| S8 | A save keeps a secret value that is already in an environment file. | The save moves it. A rename refuses the environment. See FR-020 and R17. |
| S9 | FR-003 keeps the name of the secret file in the environment file. | A rename changes this name together with the own secret file. See FR-055 and R8. |

## Risks

| Risk | Effect | Control |
|------|--------|---------|
| A secret was in an environment file before the mark. | The Git history still contains it. | The README tells the user to replace such a credential. |
| No prototype ran on macOS or Windows. | File names with different letter case can behave differently. | The CI label `all-platforms`, and manual scenarios in the quickstart guide |
| Git is not available in a repository. | The user cannot save a secret value. | The error tells the reason. A permitted process variable can supply the value. |
| A user changes `.gitignore` after a save. | Git can add the secret file. | Each save does the check again. |
| A file is not in the stable form of the writer. | The first save changes more lines. | The same rule as for requests. See R16. |
| The return to the editor changes the handling of all overlays. | An old dialog can behave differently. | Step 3 is separate and adds no function. All tests stay. |
| Two workspaces write the remembered environments at the same time. | One selection can get lost. | Each write reads the file again. The effect is one more selection. |

## Complexity Tracking

Items D5 and D6 come from the [plan of feature 003](../003-git-cli-runner/plan.md#complexity-tracking), which contains
the approvals. This feature adds no new violation of the constitution.

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| **D5**: `--output` writes a report to a file. | This feature does not change it. | See feature 003. |
| **D6**: A second signal gives exit code 130 in the run command. | This feature does not change it. | See feature 003. |
