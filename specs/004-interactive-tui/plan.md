# Implementation Plan: Interactive Terminal Interface

**Branch**: `004-interactive-tui` | **Date**: 2026-12-30 | **Spec**: [spec.md](./spec.md)

## Summary

This feature adds the `apiman-tui` crate and the `tui` feature of `apiman-cli`. The command `apiman` without a command
opens the workspace.

The workspace uses one direction for data: an event becomes an action, `update()` changes the state, and `render()`
draws the state. The editor comes from `ProtocolUiDescriptor`. Runs use `apiman-engine`, and Git actions use
`GitClient`. The existing crates need additions, because they give no response bodies, field rules, or file operations
to a user interface. [research.md](./research.md) gives the reason for each decision.

## Technical Context

**Language/Version**: Rust, edition 2024, `rust-version = "1.88"`

**Primary Dependencies**:

| Crate | New normal dependencies |
|-------|-------------------------|
| `apiman-core`, `apiman-engine`, `apiman-proto-http` | none |
| `apiman-tui` | `apiman-core`, `apiman-engine`, `ratatui`, `crossterm`, `tokio`, `futures-core`, `arboard`, `base64`, `aho-corasick`, `tempfile`, `unicode-width`, `unicode-segmentation` |
| `apiman-cli` with `tui` | `apiman-tui` |

R2 gives the versions and the enabled features.

**Storage**: OpenCollection files, one preference file, two log files, and temporary files for large responses

**Testing**: `cargo test` with `TestBackend`, a pseudo-terminal, a mock server, and temporary Git repositories

**Target Platform**: Linux, macOS, and Windows. The prototypes ran only on Linux.

**Project Type**: One new library crate, and changes to four crates in the Cargo workspace

**Performance Goals**: SC-001 (200 ms start), SC-004 (100 ms scroll step), SC-011 (100 ms reaction), and SC-012 (1 s
cancel)

**Constraints**:

- The memory that one frame allocates depends only on the visible rows.
- The workspace draws no frame without an event or a state change.
- The headless build contains no TUI crate, and its output does not change.
- The workspace denies `unsafe` code and the `print` macros.

**Scale/Scope**: 111 functional requirements, 7 user stories, and 17 success criteria

No item needs clarification.

## Constitution Check

*GATE: This check passed before Phase 0, with the items in Complexity Tracking. It gave the same result after Phase 1.*

| Principle | Result | Evidence |
|-----------|--------|----------|
| I. Scope and roadmap | Pass | A new protocol supplies a descriptor and needs no TUI change. |
| II. English and ASD-STE100 | Pass | Only the files in `i18n/` contain other languages. |
| III. i18n design | Pass | All text comes from `I18nCatalog::get`, which allocates no memory. See R17. |
| IV. Modular workspace | Pass | This feature closes item D4. A test rejects protocol crates in `apiman-tui`. |
| V. Low RAM use | Pass, with item C1 | See R3, R7, and R8. |
| VI. Terminal and logs | Pass | See R4, R12, R13, and R14. |
| VII. OpenCollection and Git | Pass | All writes are atomic. `GitClient` uses only the system program. |
| VIII. Security and privacy | Pass | See R9. The text path is redaction, sanitization, and then rendering. A save refuses a new literal secret (FR-111). |
| IX. Network and TLS | Pass | The workspace accepts the network flags of the run command (FR-053). |
| X. Headless engine and CLI | Pass, with items D5 and D6 | The workspace contains no run logic. |
| XI. Quality checks | Open item D3 | Developers run all checks locally. |
| XII. Releases | Pass | The `tui,http` and `http` presets build. A headless build tells the user that it has no TUI. |

## Project Structure

### Documentation (this feature)

```text
specs/004-interactive-tui/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── cli-changes.md           # Feature flags, start command, and exit codes
│   ├── crate-changes.md         # Additions to core, engine, and proto-http
│   ├── tui-api.md               # Interface between apiman-cli and apiman-tui
│   ├── workspace-ui.md          # Layout, keys, mouse, and dialogs
│   ├── user-files.md            # Directories, preferences, logs, and temporary files
│   └── i18n-keys.md
├── checklists/requirements.md
└── tasks.md                     # /speckit-tasks creates this file
```

### Source Code (repository root)

```text
Cargo.toml                       # New member and shared versions
README.md                        # Workspace use and build commands
crates/
├── apiman-core/
│   ├── i18n/{en,pt-BR,es}.yml   # Complete catalogs
│   ├── src/
│   │   ├── protocol.rs          # Field rules of the descriptor, and clear_session
│   │   ├── response.rs          # read_at, and storage without an open file
│   │   ├── redact.rs            # Match positions
│   │   ├── i18n.rs              # EmbeddedCatalogs
│   │   ├── collection/mod.rs    # find_root and environments
│   │   ├── collection/document.rs # field, saved_field, and set_field
│   │   ├── collection/manage.rs # Create, rename, and delete
│   │   └── git/                 # unstage, diff_untracked, and cancellation
│   └── tests/                   # manage.rs, fields.rs, and more tests in the existing files
├── apiman-engine/
│   ├── src/
│   │   ├── session.rs           # RunSession and StepObserver
│   │   ├── runner.rs            # run_in_session and redactor
│   │   └── registry.rs          # descriptors and clear_sessions
│   └── tests/session.rs
├── apiman-proto-http/src/
│   ├── ui.rs                    # Secret fields, conditions, and list entries
│   └── executor.rs              # clear_session
├── apiman-tui/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── lib.rs               # Launch, run, and TuiError
│   │   ├── app/                 # AppState, Action, Effect, and update
│   │   ├── runtime.rs           # Event loop, and the only place that starts effects
│   │   ├── tasks/               # Engine thread, Git, files, and search
│   │   ├── terminal.rs          # TerminalGuard, panic hook, and suspend
│   │   ├── input/               # Key table, mouse, and text input
│   │   ├── render/              # Panels, dialogs, theme, key hints, and LayoutCache
│   │   ├── viewer/              # Row index, window, JSON format, and search
│   │   ├── text.rs              # The only path from untrusted text to a widget
│   │   ├── external_editor.rs
│   │   ├── clipboard.rs
│   │   ├── preferences.rs
│   │   ├── paths.rs
│   │   └── log.rs
│   └── tests/
│       ├── support/mod.rs       # Fake protocol, TestBackend, and allocation counter
│       ├── boundaries.rs        # Dependencies, and no protocol names in the source
│       ├── layout.rs            # Panels, small window, labels, and monochrome
│       ├── look.rs              # Surfaces, screen without color, key hints, and cursor
│       ├── keyboard.rs          # Each action has a key
│       ├── mouse.rs             # SC-003
│       ├── editor.rs            # Descriptor fields, save, and dialogs
│       ├── manage.rs            # Create, rename, and delete
│       ├── runs.rs              # Send, runs, cancel, and kept bodies
│       ├── viewer.rs            # SC-004, SC-016, and temporary files
│       ├── external_editor.rs   # SC-005
│       ├── git_panel.rs
│       ├── safety.rs            # SC-007 and SC-008
│       ├── i18n.rs              # SC-009
│       ├── panic.rs             # Pseudo-terminal test, Unix only: SC-006 after a panic
│       └── frames.rs            # SC-011, SC-013, and memory of one frame
└── apiman-cli/
    ├── Cargo.toml               # Features tui, http, all, and default
    ├── src/
    │   ├── workspace.rs         # Creates Launch. Only this file names apiman-tui.
    │   ├── args.rs              # Flags without a command
    │   ├── locale.rs            # Embedded catalogs
    │   ├── target.rs            # Uses Collection::find_root
    │   └── help.rs
    └── tests/
        ├── boundaries.rs        # SC-010
        └── workspace.rs         # Pseudo-terminal tests, Unix only: SC-001, SC-006, and SC-014
```

**Structure Decision**: `apiman-tui` is a library, and `apiman-cli` stays the composition root. In `apiman-tui`, only
`terminal.rs` and `clipboard.rs` write to the terminal outside a frame. Only `runtime.rs` starts work.

## Implementation Order

1. Add the feature flags and an empty `apiman-tui` crate. Extend `apiman-core`, `apiman-engine`, and
   `apiman-proto-http`. All headless output stays the same.
2. Add the terminal guard, the panic hook, the directories, the logs, the preferences, and the empty layout (User
   Story 6).
3. Add the tree, the protocol editor, save, create, rename, and delete (User Story 1).
4. Add Send, runs, the response viewer, and the search (User Story 3).
5. Add the mouse and the help overlay (User Story 2). Then add the external text editor and the clipboard (User
   Story 4).
6. Add the Git panel (User Story 5).
7. Complete the translations (User Story 7).
8. Update the README, and run the quickstart guide.

The safety path in `text.rs` comes in step 2, before the first untrusted text appears on the screen.

## Design Rules

- **One direction**: `update()` does no input, output, or wait. It returns effects. `render()` changes only the
  `LayoutCache`.
- **Prepared rows**: `update()` or a task prepares the visible rows. `render()` never reads a file.
- **Safe text**: A widget receives untrusted text only from `text.rs`.
- **No protocol names**: The source of `apiman-tui` contains no protocol name and no payload path.
- **Real values**: A real secret goes only to the engine, the clipboard, the external text editor, or an explicit
  reveal.
- **One table**: The key table supplies the input, the help overlay, and the keyboard test.
- **Current results only**: Each task message has a task type and the generation number of that type. The state ignores
  a message of an older task of the same type. A search thus never stops the messages of a run.
- **Panics**: No panic message contains data of a user or a server.

## Specification Updates

The user approved items S1 to S4 on 2026-12-30. Items S5 to S10 come from the analysis of the tasks. The user requested
these corrections on the same date. The specification contains all changes.

| Item | Earlier text | Change |
|------|--------------|------------------|
| S1 | Edge case "No interactive terminal" included a terminal without screen control. | `TERM=dumb` selects the display without colors. Only a missing TTY prevents the start. |
| S2 | The automatic clipboard mode used the local method outside a remote session. | A tmux session also selects the remote-compatible method. See R11. |
| S3 | SC-017 required all existing tests to pass. | One test expects the help without a command. It applies only to headless builds now. |
| S4 | FR-095 always made a new request the last item of its folder. | If a different item has no `seq` value, the new request also gets none. See R6. |
| S5 | No rule prevented a literal secret in a request file. | FR-111 refuses a save that adds or changes a literal secret. Principle VIII requires this rule. |
| S6 | FR-094 had no exception. | Headless builds contain the translated texts of the workspace. See R17. |
| S7 | FR-101 included only create, rename, and delete. | It also includes a pull, a run, an environment change, a reload, and a different collection. |
| S8 | FR-014 did not include a create. | The prompt for unsaved edits also appears before the create of a request. |
| S9 | FR-016 did not identify the body. | It selects the text body that opens. See R12. |
| S10 | FR-066 did not include an open request without edits. | This request shows the new content after a reload. |

## Risks

| Risk | Effect | Control |
|------|--------|---------|
| No prototype ran on macOS or Windows. | Input or terminal recovery can fail there. | A manual test on both systems must come before the first release. |
| Windows terminals can send a paste as key events. | Pasted letters can start shortcuts. | The manual Windows test includes a paste outside a text field. |
| Many terminals cannot send `Ctrl+Enter`. | The key does nothing. | `F5` always works, and the screen shows only `F5`. |
| tmux has no test on the development computer. | The clipboard rules for tmux can be wrong. | Unit tests use fixed tmux answers. The quickstart guide has a manual test. |
| Clipboard text can disappear at the exit on X11 or Wayland. | A paste after the exit gives no text. | The application keeps the clipboard open until the exit. The README tells the user. |
| An external text editor can write a copy in its own directories. | Body text can stay on disk. | The application deletes its private directory. It cannot delete other files. |
| The additions change `runner.rs`. | The headless behavior can change. | `run` calls the new code with an empty session. All existing tests stay. |

## Complexity Tracking

Items C1, D3, D5, and D6 come from the [plan of feature 003](../003-git-cli-runner/plan.md#complexity-tracking), which
contains the approvals. This feature adds no new violation of the constitution.

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| **C1**: `ring` contains C and assembly code. | `rustls` needs a cryptography provider. | Feature 002 examined the alternatives. |
| **D3**: No CI workflow runs the checks. | The specification excludes release work, and no CI feature exists. | [quickstart.md](./quickstart.md) gives the local commands. A CI feature must come before the first release. |
| **D5**: `--output` writes a report to a file. | This feature does not change it. | See feature 003. |
| **D6**: A second signal gives exit code 130 in the run command. | This feature does not change it. The workspace never uses this code. | See feature 003. |

This feature closes item D4 of feature 003.
