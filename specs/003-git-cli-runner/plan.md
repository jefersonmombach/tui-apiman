# Implementation Plan: Git Wrapper and Headless CLI Runner

**Branch**: `003-git-cli-runner` | **Date**: 2026-12-30 | **Spec**: [spec.md](./spec.md)

## Summary

This feature adds `GitClient` to `apiman-core` and creates the `apiman-cli` crate with the `apiman` binary.

`GitClient` runs the system `git` program. It finds each failure type from exit codes and repository state, not from
translated text. `apiman run` changes its arguments into `RunOptions` and calls `apiman-engine`. The CLI contains no run
logic. [research.md](./research.md) gives the reason for each decision.

## Technical Context

**Language/Version**: Rust, edition 2024, `rust-version = "1.88"`

**Primary Dependencies**:

| Crate | New normal dependencies |
|-------|-------------------------|
| `apiman-core` | `rustix` (`process`, `std`) on Unix only |
| `apiman-engine`, `apiman-proto-http` | none |
| `apiman-cli` | `apiman-core`, `apiman-engine`, `lexopt`, and `tokio` (`rt`, `signal`, `time`) |
| `apiman-cli` with `http` | `apiman-proto-http` |
| `apiman-cli` on Windows only | `anstyle-query` |

The CLI tests also use the test libraries of `apiman-proto-http`. On Unix, they use `rustix` (`pty`) to test colors.

**Storage**: OpenCollection files, an optional report file, and temporary files for large responses

**Testing**: `cargo test` with the real binary, a mock server on the loopback interface, and temporary Git repositories

**Target Platform**: Linux, macOS, and Windows. The prototypes ran only on Linux.

**Project Type**: One command line program and changes to three library crates in the Cargo workspace

**Performance Goals**: A run keeps at most one parsed request file in RAM. The engine uses one thread.
The signals use one more thread.

**Constraints**:

- The workspace denies `unsafe` code and the `print` macros.
- Git output in RAM is at most the output limit for each stream.
- The tests use no internet access and no user Git configuration.

**Scale/Scope**: 113 functional requirements, 5 user stories, and 18 success criteria

No item needs clarification.

## Constitution Check

*GATE: This check passed before Phase 0, with the items in Complexity Tracking. It gave the same result after Phase 1.*

| Principle | Result | Evidence |
|-----------|--------|----------|
| I. Scope and roadmap | Pass | Git workflows and collection runs are MVP functions. |
| II. English and ASD-STE100 | Pass | All artifacts use English and short sentences. |
| III. i18n design | Pass | See R7 and R14. A test compares all keys with the catalog. |
| IV. Modular workspace | Open item D4 | `default-members` contains only `apiman-cli`. This change closes item D1. |
| V. Low RAM use | Pass, with item C1 | `lexopt` has no dependencies. Tokio uses only the necessary features. |
| VI. Terminal and logs | Not applicable | This feature has no TUI and writes no debug logs. |
| VII. OpenCollection and Git | Pass | `GitClient` uses only the system program. |
| VIII. Security and privacy | Pass | See R6, R7, R10, and R11. |
| IX. Network and TLS | Pass | The CLI has a flag for each required option. |
| X. Headless engine and CLI | Open items D5 and D6 | The CLI uses the engine for runs and structured reports. |
| XI. Quality checks | Open item D3 | Developers run all checks locally. |
| XII. Releases | Not applicable | The binary name is `apiman`. A later feature creates the packages. |

## Project Structure

### Documentation (this feature)

```text
specs/003-git-cli-runner/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── cli.md
│   ├── git-api.md
│   ├── engine-changes.md
│   └── i18n-keys.md
├── checklists/requirements.md
└── tasks.md                     # /speckit-tasks creates this file
```

### Source Code (repository root)

```text
Cargo.toml                       # New member, default-members, and shared versions
README.md                        # CLI use, quality commands, and crate list
crates/
├── apiman-core/
│   ├── Cargo.toml               # rustix on Unix
│   ├── i18n/en.yml              # Git keys and CLI keys
│   ├── src/
│   │   ├── git/
│   │   │   ├── mod.rs           # GitClient and its operations
│   │   │   ├── process.rs       # Subprocess, environment, timeout, and output limit
│   │   │   ├── status.rs        # GitStatus and the porcelain parser
│   │   │   └── error.rs         # GitError and the masks for URLs
│   │   ├── error.rs             # CoreError::Git
│   │   ├── request.rs           # CallerCertificate
│   │   ├── collection/mod.rs    # environment_from_file
│   │   ├── collection/write.rs  # replace
│   │   └── variables/dotenv.rs  # load_dotenv_file and merge
│   └── tests/
│       ├── git.rs               # SC-005 and SC-016
│       ├── git_process.rs       # SC-015 and the output limit
│       └── boundaries.rs        # New dependency list
├── apiman-engine/src/
│   ├── options.rs               # New run options
│   ├── inherit.rs               # Redirect limit
│   ├── runner.rs                # File options, proxy, certificate, and header masks
│   └── report/mod.rs            # Message::translate
├── apiman-proto-http/src/
│   ├── executor.rs              # Selection of the caller certificate
│   └── tls.rs                   # Load step without the collection path rule
└── apiman-cli/
    ├── Cargo.toml               # Binary name and feature flags
    ├── src/
    │   ├── main.rs              # Exit code only
    │   ├── app.rs               # Sequence of one call
    │   ├── args.rs              # Flag table, parser, and validation
    │   ├── help.rs              # Help text from the flag table
    │   ├── locale.rs            # Locale selection and LocaleSource
    │   ├── target.rs            # Collection root and run target
    │   ├── run.rs               # RunCommand to RunOptions, file checks, and the engine call
    │   ├── protocols.rs         # ExecutorRegistry and feature flags
    │   ├── signals.rs           # Signal thread
    │   ├── console.rs           # Streams, color decision, and progress
    │   └── report.rs            # Text report and output file
    └── tests/
        ├── support/mod.rs       # Binary start, and the mock server of apiman-proto-http
        ├── boundaries.rs        # SC-004
        ├── usage.rs             # Exit code 2, help, and locale
        ├── no_protocols.rs      # Build without protocols
        ├── run.rs               # SC-006 and SC-014
        ├── output.rs            # SC-007, SC-008, and SC-011
        ├── network.rs           # SC-009 and SC-013
        ├── redaction.rs         # SC-010
        └── signals.rs           # SC-017, Unix only
```

**Structure Decision**: One new binary crate is the composition root. Only `protocols.rs` names a protocol crate. Only
`console.rs` and `report.rs` write to the standard streams. Only `process.rs` starts `git`.

## Implementation Order

1. Create the empty `apiman-cli` crate. Extend `apiman-core` and `apiman-engine` with the new run options. Keep all
   existing tests green.
2. Add the feature flags, the boundary tests, the parser, and the help (User Story 2).
3. Add the target rules, the run call, the text report, the exit codes, and the signals (User Story 3).
4. Add the stream rules, the colors, the progress lines, and the output file (User Story 4).
5. Add the network flags and the caller certificate in `apiman-proto-http` (User Story 5).
6. Add `GitClient` (User Story 1).
7. Update the README, and run the quickstart guide.

Step 6 needs no other step. A second developer can do it at the same time. Only `en.yml`, `error.rs`, and `Cargo.toml`
are shared files.

## Design Rules

- **Check before run**: `apiman` checks the arguments, files, output path, and target before the first request.
- **Secret values**: No usage error contains a value from the command line. `apiman` never prints a `lexopt` error.
- **File permission**: A file from a flag never goes into `PathAccess` or `with_permitted_paths`.
- **One definition**: The flag table supplies the parser, the help, and the key test.
- **Git text**: Only the repository check reads the meaning of Git text. Other text appears only as error detail.
- **Git paths**: The client passes each path after `--`. Diff and add turn off path patterns.
- **Exit**: Only `main.rs` returns the normal exit code. Only `signals.rs` calls `std::process::exit`.

## Risks

| Risk | Effect | Control |
|------|--------|---------|
| The Windows stop step has no prototype. | A child process can stay active after a timeout. | The follow-up in [tasks.md](./tasks.md#notes) blocks the first Windows release. |
| Other Git versions can differ from version 2.98. | An operation can return a general error. | The design uses exit codes and the stable status format. |
| A process can leave its process group. | The timeout does not stop it. | The client still returns after the timeout. |
| A second signal skips the cleanup. | Temporary response files can stay on disk. | The first signal always does a full cleanup. |
| The mask for Git URLs is broad. | An error can hide harmless text. | The rule never shows a secret to keep more text. |
| The CLI tests use the mock server of a different crate. | A change can break two crates. | `cargo test --workspace` runs both test sets. |

## Complexity Tracking

A project maintainer approved items D3, D4, D5, and D6 on 2026-12-30. The approval of item C1 is in the
[plan of feature 002](../002-proto-http/plan.md#complexity-tracking).

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| **C1**: `ring` contains C and assembly code. | `rustls` needs a cryptography provider. | FR-006 permits this exception. Feature 002 examined the alternatives. |
| **D3**: No CI workflow runs the checks. | The specification excludes CI files. Feature 002 planned a CI feature before this feature, but it does not exist. | [quickstart.md](./quickstart.md) gives the local commands. A CI feature must come before the first release. |
| **D4**: `apiman-cli` does not supply the interactive TUI. | The `apiman-tui` crate does not exist yet. | An empty `tui` feature would promise a function that does not exist. Feature 4 adds it. FR-097 informs the user. |
| **D5**: `--output` writes a structured report to a file. Principle X permits reports only on stdout. | FR-052 requires the flag. CI systems collect report files, and an atomic write keeps the old file after a failure. | A shell redirection empties the old file before the run starts. Without `--output`, the report goes only to stdout. |
| **D6**: A second signal gives exit code 130. Principle X defines only the codes 0, 1, and 2. | FR-095 requires an immediate stop, possibly without a report. Shells use 130 for an interrupted process. | Exit code 1 hides the difference between a complete cleanup and an immediate stop. Each normal end uses 0, 1, or 2. |

This feature closes item D1 of feature 002.
