# Quickstart: Validate the Interactive Terminal Interface

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

Use this guide after implementation. It proves that the feature works from end to end.

## Prerequisites

- Rust 1.88 or later with `rustfmt` and `clippy`, and the Rust 1.88 toolchain
- A C compiler, because `ring` contains C and assembly code
- The system `git` program
- For the manual scenarios: a terminal, an SSH server, and `tmux`

The first build downloads crates. The automated tests use only the loopback interface.

## Quality checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p apiman-cli --all-targets --no-default-features --features http -- -D warnings
cargo clippy -p apiman-cli --all-targets --no-default-features --features tui -- -D warnings
cargo test --workspace
cargo test -p apiman-cli --no-default-features
cargo test -p apiman-cli --no-default-features --features http
cargo test --release --workspace -- --ignored
cargo +1.88 test --workspace --locked
```

**Expected result**: Each command returns exit code 0 (SC-017). The `--ignored` tests check the time limits.

## Builds and boundaries

```bash
cargo build --release --no-default-features --features http
ls -l target/release/apiman
cargo build --release --no-default-features --features "tui,http"
ls -l target/release/apiman
cargo build --release --features all
cargo tree -p apiman-cli --no-default-features --features http --edges normal
cargo tree -p apiman-tui --edges normal
```

**Expected result**:

- All builds succeed. The first program file is smaller than the second one (SC-010).
- The first tree contains no `apiman-tui`, `ratatui`, `crossterm`, `arboard`, `openssl`, or `libgit2-sys`.
- The second tree contains no `apiman-proto-*` crate.

## Automated scenarios

| Scenario | Command | Expected result |
|----------|---------|-----------------|
| Create, rename, and delete files | `cargo test -p apiman-core --test manage` | FR-095 to FR-100 |
| Unstage and untracked diff | `cargo test -p apiman-core --test git` | FR-084 and FR-087 |
| Session, draft, and bodies | `cargo test -p apiman-engine --test session` | FR-069 to FR-072 |
| Keyboard and help overlay | `cargo test -p apiman-tui --test keyboard` | SC-002 |
| Mouse | `cargo test -p apiman-tui --test mouse` | SC-003 |
| Editor and save | `cargo test -p apiman-tui --test editor` | SC-015 and FR-010 with a fake protocol |
| Runs and cancel | `cargo test -p apiman-tui --test runs` | SC-012 and SC-016 |
| Large responses | `cargo test -p apiman-tui --test viewer` | SC-004 and no temporary file |
| External text editor | `cargo test -p apiman-tui --test external_editor` | SC-005 |
| Git panel | `cargo test -p apiman-tui --test git_panel` | User Story 5 |
| Secrets and control characters | `cargo test -p apiman-tui --test safety` | SC-007 and SC-008 |
| Languages | `cargo test -p apiman-tui --test i18n` | SC-009 |
| Frames | `cargo test -p apiman-tui --test frames` | SC-011 and SC-013 |
| Panic recovery (Unix only) | `cargo test -p apiman-tui --test panic` | SC-006 |
| Real terminal (Unix only) | `cargo test -p apiman-cli --test workspace` | SC-001, SC-006, and SC-014 |

## Manual scenarios

Work on a copy, because the scenarios change files:

```bash
cargo build
WORK=$(mktemp -d)
cp -r crates/apiman-core/tests/fixtures/sample "$WORK/sample"
git -C "$WORK/sample" init
target/debug/apiman --collection "$WORK/sample"
```

| Step | Expected result |
|------|-----------------|
| Make the window smaller than 60 columns, and then larger | The resize message appears, and then the layout returns. |
| Edit a field, and select a different request | The dialog offers save, discard, and cancel. |
| Press `Ctrl+E` with `EDITOR=vi` on a request with a body | The text returns, and the screen is correct. |
| Press `Ctrl+C` in the external text editor | The workspace continues to run. |
| Open the Git panel, stage a file, and commit it | The file disappears from the lists. |
| Start with `--locale pt-BR`, and then with `--locale es` | All labels use the language. |
| Start in an empty folder, and read only the screen | The hints show the key for a new request. |
| Send a request with the status 200, and one with 404 | The status label is green, and then yellow. |
| Start with `COLORTERM=` | The 16 basic colors apply, and each text is readable. |
| Start with `NO_COLOR=1`, and then with `TERM=dumb` | No colors appear. The focus stays clear. |
| Run `target/debug/apiman \| cat` | An error and exit code 1. The terminal does not change. |

Copy a header in each of these sessions. Paste it into a different program:

| Session | Expected result |
|---------|-----------------|
| Local terminal | The native clipboard has the text. |
| SSH | The clipboard of the local computer has the text, if the terminal supports OSC 52. |
| Local tmux with default settings | The native clipboard has the text. |
| tmux with `set -g set-clipboard on` | The clipboard has the text one time. |
| tmux through SSH with default settings | A notice names the tmux setting. Nothing is copied. |

Before the first release, do the manual scenarios also on macOS and Windows. On Windows, also paste letters outside a
text field.

## Recorded results

The results of 2026-12-31 are for Linux with a pseudo-terminal of 100 columns and 30 rows.

| Item | Result |
|------|--------|
| Quality checks, builds, and dependency trees | Passed. `openssl-probe` in the first tree only finds certificate files. It is not OpenSSL. |
| Program file with `http` | 4 123 000 bytes |
| Program file with `tui,http` | 5 925 864 bytes |
| All rows of the first table of manual scenarios | Passed, with `vi` as the editor |
| Copy through SSH | Only the output was checked: one OSC 52 sequence. No real SSH session was used. |

These scenarios are not done, because the computer did not have the system, the program, or a second computer:

- All scenarios on macOS and Windows, with the paste outside a text field on Windows
- The three copy sessions with tmux
- The copy to a different program in a local terminal, and the paste after an SSH copy

## References

- [Command line changes](./contracts/cli-changes.md)
- [Changes to the existing crates](./contracts/crate-changes.md)
- [API of `apiman-tui`](./contracts/tui-api.md)
- [Screen and input](./contracts/workspace-ui.md)
- [User files](./contracts/user-files.md)
- [Translation keys](./contracts/i18n-keys.md)
- [Data model](./data-model.md)
