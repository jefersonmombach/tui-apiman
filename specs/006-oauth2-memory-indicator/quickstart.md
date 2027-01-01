# Quickstart: Validate OAuth 2.0 and the Memory Indicator

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

Use this guide after implementation. It proves that the feature works from end to end.

## Prerequisites

- Rust 1.88 or later with `rustfmt` and `clippy`, and the Rust 1.88 toolchain
- A C compiler, because `ring` contains C and assembly code
- The system `git` program
- For the manual scenarios: a terminal, a browser, an SSH server, `tmux`, and an account at an identity provider

The first build downloads crates. The automated tests use only the loopback interface, and they open no browser.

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
scripts/check-license.sh
```

**Expected result**: Each command returns exit code 0 (SC-014). The `--ignored` tests check the time limits.

## Builds and boundaries

```bash
cargo build --no-default-features --features http
cargo build --no-default-features --features "tui,http"
cargo tree -p apiman-core --edges normal --depth 1
cargo tree -p apiman-engine --edges normal
cargo tree -p apiman-tui --edges normal
cargo tree -p apiman-cli --no-default-features --features http --edges normal
```

**Expected result**:

- Both builds succeed.
- The direct dependencies of `apiman-core` include `base64`, `getrandom`, and `sha2`. They include no network crate.
- The tree of `apiman-engine` contains no HTTP crate and no TUI crate.
- The tree of `apiman-tui` contains no `apiman-proto-*` crate.
- The headless tree contains no `ratatui`, `crossterm`, `memory-stats`, `openssl`, or `libgit2-sys`.

## Automated scenarios

| Scenario | Command | Expected result |
|----------|---------|-----------------|
| File format and schema | `cargo test -p apiman-core --test auth` | FR-005 to FR-008, and FR-015 |
| PKCE, callback, and addresses | `cargo test -p apiman-core auth::` | RFC 7636, Appendix B, and FR-052 |
| Settings of folders and collections | `cargo test -p apiman-core --test defaults` | FR-009 and FR-067 |
| Token prefix after a rename or a delete | `cargo test -p apiman-core --test manage` | The rules in [collection-file.md](./contracts/collection-file.md#token-prefix) |
| Masks | `cargo test -p apiman-core --test redaction` | FR-064 to FR-066 |
| Token store, refresh, and failures | `cargo test -p apiman-engine --test oauth2` | SC-005, SC-006, and FR-061 |
| Token calls with a mock identity provider | `cargo test -p apiman-proto-http --test oauth2` | SC-002, and FR-016 to FR-023 |
| Redirects with a token | `cargo test -p apiman-proto-http --test oauth2 redirect` | FR-028 |
| Headless runs | `cargo test -p apiman-cli --test oauth2` | SC-007, and FR-057 to FR-062 |
| Editor and token section | `cargo test -p apiman-tui --test authorization` | FR-010, FR-011, and FR-040 to FR-043 |
| Sign-in | `cargo test -p apiman-tui --test sign_in` | SC-003, SC-004, and FR-054 |
| Secrets and hostile text | `cargo test -p apiman-tui --test safety` | SC-008 and SC-009 |
| Memory reader and status bar | `cargo test -p apiman-tui --test memory` | SC-011, SC-012, and FR-081 |
| Frames | `cargo test -p apiman-tui --test frames` | SC-013 |
| Languages | `cargo test -p apiman-tui --test i18n` | FR-079 |

[token-calls.md](./contracts/token-calls.md) gives the exact content of each call. The
[data model](./data-model.md#token-decision-for-one-request) gives the expected step for each token state.

## Headless run

Create a collection with a Client Credentials configuration for your identity provider. Keep the secret in an
environment variable.

```bash
cargo build --no-default-features --features http
target/debug/apiman run "$COLLECTION" --env dev --allow-env CLIENT_SECRET --reporter json
echo $?
```

**Expected result**: The exit code is 0. The report contains one step for each request and no token.

Change the grant type to Authorization Code, and run the command again.

**Expected result**: The command ends in less than 1 second with exit code 1. The error names the grant type.

## Manual scenarios

Work on a copy of a collection, because the scenarios change files:

```bash
cargo build
target/debug/apiman --collection "$COLLECTION_COPY"
```

| Step | Expected result |
|------|-----------------|
| Configure Client Credentials on the collection, and send a request that inherits it | The request succeeds in less than 2 minutes of work (SC-001). |
| Commit the collection, get a token, and save again | `git status` shows no change. |
| Configure Authorization Code, and press `F5` | The browser opens. After the sign-in, the request succeeds. |
| Start a sign-in over SSH in `tmux`, and press `F3` | No browser opens. The clipboard has the full address. |
| Paste the callback address into the dialog | The sign-in succeeds. |
| Start a sign-in, and press `Esc` | The dialog closes. `ss -ltn` shows no listener on the callback port. |
| Use port 8765 in a different program, and start a sign-in | The dialog tells that the port is in use. The paste works. |
| Compare the indicator with `grep VmRSS /proc/<pid>/status` | The values differ by at most 5 percent. |
| Make the window narrower until it has 20 columns | The indicator becomes shorter and then disappears. `F1 Help` stays visible. |
| Start with `NO_COLOR=1` | The indicator and the token state are readable. |
| Start with `--locale pt-BR`, and then with `--locale es` | The dialog, the browser page, and the indicator use the language. |

Do the sign-in scenario and the memory scenario also on macOS and Windows before the release. On Windows, compare the
indicator with the working set in Task Manager.
