# Quickstart: Validate the Git Wrapper and the CLI Runner

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

Use this guide after implementation. It proves that the feature works from end to end.

## Prerequisites

- Rust 1.88 or later with `rustfmt` and `clippy`
- The Rust 1.88 toolchain, to check the minimum version
- A C compiler, because `ring` contains C and assembly code
- The system `git` program
- A copy of this repository

The first build downloads crates. The tests use only the loopback interface.

## Quality checks

Run these commands from the repository root:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p apiman-cli --all-targets --no-default-features -- -D warnings
cargo clippy -p apiman-cli --all-targets --no-default-features --features http -- -D warnings
cargo test --workspace
cargo test -p apiman-cli --no-default-features
cargo +1.88 test --workspace --locked
```

**Expected result**: Each command returns exit code 0 (SC-001, SC-002, SC-018).

## Builds and boundaries

```bash
cargo build --no-default-features
cargo build --release --no-default-features --features http
cargo tree -p apiman-cli --no-default-features --features http --edges normal
cargo tree -p apiman-cli --no-default-features --edges normal
```

**Expected result**:

- Both builds succeed and create the `apiman` binary (SC-003).
- The first tree contains no TUI crate, `openssl`, `openssl-sys`, `native-tls`, `git2`, or `libgit2-sys` (SC-004).
- The second tree contains no `apiman-proto-*` crate.

## Automated scenarios

| Scenario | Command | Expected result |
|----------|---------|-----------------|
| Git operations | `cargo test -p apiman-core --test git` | SC-005 and SC-016 |
| Git timeout and output limit | `cargo test -p apiman-core --test git_process` | No child process and no lock file stay (SC-015). |
| Core catalog keys | `cargo test -p apiman-core --test i18n` | SC-012 for Git keys |
| Engine options | `cargo test -p apiman-engine --test run` | FR-067, FR-079, and FR-098 |
| Caller certificate | `cargo test -p apiman-proto-http --test tls` | FR-082 to FR-084 |
| CLI arguments | `cargo test -p apiman-cli --test usage` | Exit code 2 and no secret values |
| CLI runs and exit codes | `cargo test -p apiman-cli --test run` | SC-006 and SC-014 |
| Streams, colors, and files | `cargo test -p apiman-cli --test output` | SC-007, SC-008, and SC-011 |
| Network flags | `cargo test -p apiman-cli --test network` | SC-009 and SC-013 |
| Secret values and headers | `cargo test -p apiman-cli --test redaction` | SC-010 |
| Signals (Unix only) | `cargo test -p apiman-cli --test signals` | SC-017 |
| Build without protocols | `cargo test -p apiman-cli --no-default-features` | A translated error and exit code 1 |

## Manual scenarios

Build the binary first with `cargo build`. Then run these commands from the repository root:

```bash
SAMPLE=crates/apiman-core/tests/fixtures/sample
target/debug/apiman; echo "exit $?"
target/debug/apiman run; echo "exit $?"
target/debug/apiman run --var s3cret-value "$SAMPLE"; echo "exit $?"
target/debug/apiman run crates/apiman-core/src; echo "exit $?"
target/debug/apiman run "$SAMPLE/users/folder.yml"; echo "exit $?"
target/debug/apiman run --output /dev/null "$SAMPLE"; echo "exit $?"
```

**Expected result**: No command sends a request.

| Command | Exit code | Output |
|---------|-----------|--------|
| No arguments | 0 | Help on stdout, with the notice about the terminal interface |
| No target | 2 | An error on stderr |
| `--var` without an equals sign | 2 | An error with `--var` and without `s3cret-value` |
| Directory without requests | 1 | An error on stderr, and an empty stdout |
| `folder.yml` | 1 | An error on stderr |
| `/dev/null` | 1 | An error on stderr, and `/dev/null` is still a device |

## Offline check

On Linux, run the tests in a network namespace without external access:

```bash
cargo test --workspace --no-run
unshare --map-root-user --net sh -c 'ip link set lo up && cargo test --workspace --offline'
```

**Expected result**: All tests pass (SC-018).

## References

- [Command line interface](./contracts/cli.md)
- [Git API](./contracts/git-api.md)
- [Changes to the existing crates](./contracts/engine-changes.md)
- [Translation keys](./contracts/i18n-keys.md)
- [Data model](./data-model.md)
