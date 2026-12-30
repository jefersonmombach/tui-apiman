# Quickstart: Validate the HTTP Protocol Crate

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

Use this guide after implementation. It proves that the feature works from end to end.

## Prerequisites

- Rust 1.88 or later with `rustfmt` and `clippy`
- The Rust 1.88 toolchain, to check the minimum version
- A C compiler, because `ring` contains C and assembly code
- A copy of this repository

The first build downloads crates. The tests use only the loopback interface.

## Quality checks

Run these commands from the repository root:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

**Expected result**: Each command returns exit code 0 (SC-001, SC-002, SC-003, SC-014).

## Crate boundaries

```bash
cargo tree -p apiman-proto-http --edges normal
git diff --stat main -- crates/apiman-core/src crates/apiman-engine/src
```

**Expected result**:

- The tree contains no TUI crates, no `apiman-engine`, and no other protocol crates.
- The tree contains no `openssl`, `openssl-sys`, or `native-tls` crate. It can contain `openssl-probe` (SC-004).
- The second command shows no changes.

## Validation scenarios

Run one test file for each scenario. Each command starts with `cargo test -p apiman-proto-http`.

| Scenario | Test file | Expected result |
|----------|-----------|-----------------|
| Methods, bodies, and headers | `--test requests` | The server receives the correct data (SC-005, SC-006, SC-016). |
| Authentication | `--test auth` | Three types work. Another type sends no request (SC-015). |
| File permission | `--test files` | A path outside the collection gives an error (SC-013). |
| Response storage | `--test responses` | Only a body above the limit uses a file. Drop deletes it (SC-007). |
| Cancellation | `--test cancel` | A dropped future closes the socket, also when the server does not read. |
| TLS and mTLS | `--test tls` | All results of SC-008 are correct. |
| Proxy | `--test proxy` | The proxy receives traffic only when its use is on (SC-009). |
| Redirects and cookies | `--test redirects` | Limits, header removal, and separate jars work (SC-010). |
| Secret values | `--test redaction` | Error text contains no secret values (SC-011). |
| Catalog keys | `--test i18n` | The English catalog contains every key. |
| Collection run | `--test engine` | Step 2 sends the token of step 1. Both reports are valid (SC-012). |

## Offline check

On Linux, run the tests in a network namespace without external access:

```bash
cargo test -p apiman-proto-http --no-run
unshare --map-root-user --net sh -c \
  'ip link set lo up && cargo test -p apiman-proto-http --offline'
```

**Expected result**: All tests pass. This result proves that the tests need no internet access (SC-003).

## References

- [HTTP API](./contracts/http-api.md)
- [HTTP payload](./contracts/http-payload.md)
- [Error keys](./contracts/error-keys.md)
- [Data model](./data-model.md)
