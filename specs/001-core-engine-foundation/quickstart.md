# Quickstart: Validate the Core and Engine Foundation

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

Use this guide after implementation. It proves that the feature works from end to end.

## Prerequisites

- Rust 1.88 or later with `rustfmt` and `clippy`
- A copy of this repository

The first build downloads crates. The tests need no network access.

## Quality checks

Run these commands from the repository root:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

**Expected result**: Each command returns exit code 0 (SC-001, SC-002, SC-003).

## Crate boundaries

```bash
cargo tree -p apiman-core --edges normal
cargo tree -p apiman-engine --edges normal
cargo tree -p apiman-engine --edges normal,features -i tokio
```

**Expected result**:

- `apiman-core` has only the runtime dependencies in the [plan](./plan.md#technical-context) and their
  dependencies.
- `apiman-engine` has no TUI crates and no `apiman-proto-*` crates (SC-004, SC-005).
- The Tokio features are only `time`, `sync`, `macros`, and the features that they need.

## Validation scenarios

Run one test file for each scenario:

| Scenario | Command | Expected result |
|----------|---------|-----------------|
| Custom protocol | `cargo test -p apiman-engine --test registry` | The registry accepts a fake protocol. |
| Lazy scan | `cargo test -p apiman-core --test scan` | The scan of 500 files reads no bodies (SC-006). |
| Safe writes | `cargo test -p apiman-core --test write` | Bytes are identical. A failed write keeps the file (SC-007, SC-008). |
| Official schema | `cargo test -p apiman-core --test schema` | The output is valid and keeps all sections (SC-009, SC-014). |
| Response storage | `cargo test -p apiman-core --test response_body` | Large bodies use a file. Drop deletes it (SC-010). |
| Variables | `cargo test -p apiman-core --test variables` | The scope order is correct. A loop gives an error. |
| Report redaction | `cargo test -p apiman-engine --test redaction` | Both formats contain no secrets (SC-011). |
| i18n | `cargo test -p apiman-core --test i18n --test i18n_alloc` | Fallback works. Lookup allocates nothing (SC-012). |
| Collection run | `cargo test -p apiman-engine --test run --test reports` | The run completes. Both reports are valid (SC-013). |
| Cancellation | `cargo test -p apiman-engine --test cancel` | The report is partial. The remaining steps are skipped. |

## Manual check of a write

1. Copy a sample collection from `crates/apiman-core/tests/fixtures/` to a new Git repository.
2. Commit the files.
3. Change one header with a small program that calls `RequestDocument::save`.
4. Run `git diff`.

**Expected result**: The diff contains only the header change. If a person wrote the file by hand, the first
save can also change some quotes. See [research.md](./research.md#r5-yaml-writer).

## References

- [Core API](./contracts/core-api.md)
- [Engine API](./contracts/engine-api.md)
- [Assertion expressions](./contracts/assertion-expressions.md)
- [Report formats](./contracts/report-formats.md)
