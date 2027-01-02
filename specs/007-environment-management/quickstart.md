# Quickstart: Validate the Environment Management

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

Use this guide after implementation. It proves that the feature works from end to end.

## Prerequisites

- Rust 1.88 or later with `rustfmt` and `clippy`, and the Rust 1.88 toolchain
- The system `git` program
- For the manual scenarios: a terminal with a mouse, and `python3` for a local server

## Quality checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p apiman-cli --all-targets --no-default-features -- -D warnings
cargo clippy -p apiman-cli --all-targets --no-default-features --features http -- -D warnings
cargo clippy -p apiman-cli --all-targets --no-default-features --features tui -- -D warnings
cargo test --workspace
cargo test -p apiman-cli --no-default-features
cargo test -p apiman-cli --no-default-features --features http
cargo test --release --workspace -- --ignored
cargo +1.88 test --workspace --locked
scripts/check-license.sh
```

**Expected result**: Each command returns exit code 0 (SC-009). The `--ignored` tests check SC-006. The file
`Cargo.lock` does not change, because this feature adds no crate.

## Automated scenarios

| Scenario | Command | Expected result |
|----------|---------|-----------------|
| Environment files and schema | `cargo test -p apiman-core --test environments` | FR-001 to FR-013, FR-019 to FR-022, SC-005 |
| Secret files | `cargo test -p apiman-core --test secret_file --test environments` | FR-050 to FR-055, and the table in [files.md](./contracts/files.md#secret-file) |
| Git rules | `cargo test -p apiman-core --test secret_git` | FR-046 to FR-049, SC-010 |
| Missing secret file | `cargo test -p apiman-core --test variables` | The table in [files.md](./contracts/files.md#missing-secret-file) |
| Tokens after a rename | `cargo test -p apiman-engine --test oauth2` | FR-035 |
| Headless run after a clone | `cargo test -p apiman-cli --test run` | FR-037 and FR-059 |
| Selector and editor | `cargo test -p apiman-tui --test environments` | FR-014 to FR-018, FR-060, FR-023 to FR-026, FR-041, FR-056 to FR-058 |
| Remembered environment | `cargo test -p apiman-tui --test remembered` | FR-029 to FR-036, SC-003 |
| Keyboard and mouse | `cargo test -p apiman-tui --test keyboard --test mouse` | FR-038 to FR-040, FR-061, SC-007 |
| Secrets on each screen and in the log | `cargo test -p apiman-tui --test safety` | FR-027, FR-028, SC-004 |
| Secrets in the reports | `cargo test -p apiman-cli --test redaction` | SC-004 |
| Languages and sizes | `cargo test -p apiman-tui --test i18n --test frames` | FR-042 to FR-044, SC-008 |

## First environment

Start a server, and open an empty collection:

```bash
python3 -m http.server 8080 --bind 127.0.0.1 &
export COLLECTION="$(mktemp -d)"
git -C "$COLLECTION" init --quiet
cargo run -- "$COLLECTION"
```

1. Press `F4`. The selector explains the purpose of an environment.
2. Press `a`, type `dev`, and press `Enter`. The editor opens, and the status bar shows `dev`.
3. Press `a`. Type `host`, `Enter`, `http://127.0.0.1:8080`, and `Enter`. Press `Ctrl+S`, and then `Esc`.
4. Create a request with the address `{{host}}/`, and press `F5`.

**Expected result**: The status is 200. A new user needs less than 2 minutes (SC-001).

Change the value of `host` in the editor, save, and press `F5` again. This needs less than 20 seconds (SC-002).

Read the part of the README about environments (FR-045). It must describe the same steps.

## Secret value in Git

1. Open the editor of `dev`. Add the variable `api_token` with the value `quickstart-secret`.
2. Press `Ctrl+S`. The dialog offers to mark it as secret. Press `Enter`.
3. The dialog for `.gitignore` opens. Press `Enter`.
4. Close the workspace, and run these commands:

```bash
grep -rl quickstart-secret "$COLLECTION" --exclude-dir=.git
git -C "$COLLECTION" add --all && git -C "$COLLECTION" grep --cached quickstart-secret
ls -l "$COLLECTION/.env.dev"
```

**Expected result**: The first command shows only `.env.dev`. The second command finds nothing. On Unix, the mode of the
file is `-rw-------`.

Press `d` on `dev` in the selector, and then `Esc`. No file changes.

## Restart and clone

1. Open the workspace again without `--env`. The status bar shows `dev` (SC-003).
2. Commit the collection, and clone it to a different directory. The file `.env.dev` is not there.
3. Send the request with `target/debug/apiman run "$CLONE" --env dev`.

**Expected result**: The run does not stop because of the missing file (FR-059). In the workspace, `F4` and `Enter` on
`dev` offer to create the file.

## Mouse only

Do the steps of "First environment" again. Use the keyboard only for the typed texts. Click on the environment name in
the status bar to open the selector.

**Expected result**: Each step works (SC-007).

## macOS and Windows

Do "Secret value in Git" and "Restart and clone" on both systems. Examine these items:

- The names `dev` and `DEV` cannot exist together.
- A rename from `dev` to `Dev` works.
- On Windows, the remembered environment is in `%LOCALAPPDATA%\tui-apiman`.
