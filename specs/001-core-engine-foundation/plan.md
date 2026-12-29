# Implementation Plan: Core and Engine Foundation

**Branch**: `001-core-engine-foundation` | **Date**: 2026-12-29 | **Spec**: [spec.md](./spec.md)

## Summary

This feature creates the Cargo workspace and two library crates. `apiman-core` contains the domain models,
YAML storage, variables, redaction, and i18n. `apiman-engine` runs requests in sequence and creates reports.

The design keeps each YAML file as a small node tree. Typed models are views of this tree, so a save keeps
unused sections. Protocol crates implement one trait and need no core edits. A fake executor proves the
engine in tests. [research.md](./research.md) gives the reason for each decision.

## Technical Context

**Language/Version**: Rust, edition 2024, `rust-version = "1.88"`

**Primary Dependencies**:

| Crate | Runtime dependencies | Test dependencies |
|-------|----------------------|-------------------|
| `apiman-core` | `granit-parser`, `tempfile`, `aho-corasick` | `jsonschema`, `serde_json` |
| `apiman-engine` | `apiman-core`, `tokio` (`time`, `sync`, `macros`), `serde`, `serde_json`, `regex-lite` | `tokio` (`rt`, `test-util`), `jsonschema`, `roxmltree`, `tempfile` |

**Storage**: OpenCollection YAML files in a Git directory. Large responses use temporary files.

**Testing**: `cargo test --workspace` with unit tests, integration tests, and a fake `ProtocolExecutor`

**Target Platform**: Linux, macOS, and Windows

**Project Type**: Cargo workspace with two library crates

**Performance Goals**:

- A scan of 500 request files completes in less than 100 ms on a developer computer.
- The scan reads at most one 1 KiB block after the `info` section when `info` is first.
- A standard i18n lookup allocates no heap memory.

**Constraints**:

- `apiman-core` has no network, protocol, TUI, or async runtime crates.
- `apiman-engine` has no TUI crates or concrete protocol crates.
- The engine does not write to stdout or stderr.
- RAM use for one response body is at most the RAM limit plus one chunk.

**Scale/Scope**: 120 functional requirements, 6 user stories, and collections with 500 or more files

## Constitution Check

*GATE: This check passed before Phase 0. It passed again after Phase 1.*

| Principle | Result | Evidence |
|-----------|--------|----------|
| I. Scope and roadmap | Pass | Payloads are generic nodes. A new protocol needs no core or engine change. |
| II. English and ASD-STE100 | Pass | All artifacts use English and short sentences. |
| III. i18n design | Pass | Errors contain keys. `i18n/en.yml` contains the text. |
| IV. Modular workspace | Deferred item D1 | A test examines the dependency list of each crate. |
| V. Low RAM use | Pass | The scan reads metadata only. Large bodies move to disk. |
| VI. Terminal and logs | Not applicable | This feature has no terminal code. Lints reject print macros. |
| VII. OpenCollection and atomic writes | Pass | See R3 to R6. The specification excludes Git commands. |
| VIII. Security and privacy | Pass | See R10 to R12. No code uses the network. |
| IX. Network and TLS | Pass | `RequestOptions` contains the fields. TLS verification is on by default. |
| X. Headless engine | Pass | The engine is a library with JSON and JUnit XML reports. |
| XI. Quality checks | Deferred items D2 and D3 | Developers run all checks locally. |
| XII. Releases | Not applicable | This feature creates no binary. |

[Complexity Tracking](#complexity-tracking) records the deferred items. A project maintainer
approved them on 2026-12-29.

## Project Structure

### Documentation (this feature)

```text
specs/001-core-engine-foundation/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md
│   ├── engine-api.md
│   ├── assertion-expressions.md
│   ├── report-formats.md
│   └── run-report.schema.json
├── checklists/requirements.md
└── tasks.md                     # /speckit-tasks creates this file
```

### Source Code (repository root)

```text
Cargo.toml                       # Workspace, shared versions, lints, release profile
Cargo.lock
.gitignore
.gitattributes                   # Equal line endings on all platforms
crates/
├── apiman-core/
│   ├── Cargo.toml
│   ├── i18n/en.yml              # English catalog
│   ├── src/
│   │   ├── lib.rs
│   │   ├── error.rs             # CoreError, i18n keys, and arguments
│   │   ├── limits.rs            # Named constants for all input limits
│   │   ├── protocol.rs          # ProtocolKind, ProtocolExecutor, ProtocolUiDescriptor
│   │   ├── request.rs           # RequestModel, RequestOptions, Assertion, Capture
│   │   ├── response.rs          # ResponseModel, ResponseBody, ResponseBodyWriter
│   │   ├── yaml/
│   │   │   ├── mod.rs           # Node tree
│   │   │   ├── parse.rs         # Events to nodes, limits, comment count
│   │   │   ├── emit.rs          # Deterministic writer
│   │   │   └── schema.rs        # Known keys and canonical order
│   │   ├── collection/
│   │   │   ├── mod.rs           # Collection, open, and unload
│   │   │   ├── scan.rs          # Lazy index
│   │   │   ├── document.rs      # RequestDocument and typed views
│   │   │   └── write.rs         # Atomic write, conflict check, comment check
│   │   ├── variables/
│   │   │   ├── mod.rs           # Scopes and resolver
│   │   │   ├── environment.rs   # Environment files
│   │   │   └── dotenv.rs        # .env parser
│   │   ├── redact.rs
│   │   ├── sanitize.rs
│   │   └── i18n.rs
│   └── tests/
│       ├── fixtures/            # Pinned schema and sample collections
│       ├── boundaries.rs        # SC-004
│       ├── schema.rs            # SC-009, SC-014, and the key table check
│       ├── scan.rs              # SC-006
│       ├── write.rs             # SC-007, SC-008, conflicts, and comments
│       ├── response_body.rs     # SC-010
│       ├── variables.rs
│       ├── redaction.rs
│       ├── i18n.rs              # Fallback and key coverage
│       └── i18n_alloc.rs        # SC-012 with a counting allocator
└── apiman-engine/
    ├── Cargo.toml
    ├── src/
    │   ├── lib.rs
    │   ├── error.rs             # EngineError
    │   ├── registry.rs          # ExecutorRegistry
    │   ├── cancel.rs            # CancelToken
    │   ├── options.rs           # RunOptions and RunTarget
    │   ├── runner.rs            # CollectionRunner
    │   ├── inherit.rs           # Collection and folder defaults
    │   ├── expression.rs        # Path language
    │   ├── assertion.rs         # Operators
    │   ├── event.rs             # RunEvent
    │   └── report/
    │       ├── mod.rs           # RunReport and final redaction
    │       ├── json.rs
    │       └── junit.rs
    └── tests/
        ├── support/mod.rs       # Fake executor and sample collection
        ├── boundaries.rs        # SC-005
        ├── registry.rs
        ├── run.rs               # SC-013, captures, and stop_on_failure
        ├── cancel.rs            # Cancellation and timeout
        ├── reports.rs           # Both formats
        └── redaction.rs         # SC-011
```

**Structure Decision**: The `crates/` directory contains two library crates, as FR-002 requires. Each core
module has one responsibility. Future protocol, TUI, and CLI crates become new members in `crates/`.

## Implementation Order

1. Create the workspace, lints, `CoreError`, the English text file, and the YAML parser (User Story 1). Then add
   the i18n catalog, which uses this parser (User Story 5).
2. Add the protocol traits, models, and response storage (User Story 2).
3. Add the YAML key table and emitter. Then add the scan and the atomic write (User Story 3).
4. Add the redactor, sanitizer, `.env` parser, and variable resolver (User Story 4).
5. Add the registry, runner, assertions, captures, and reports (User Story 6).

User Stories 3 and 4 do not depend on each other. Both use the request types from step 2. Every user story needs
step 1. [tasks.md](./tasks.md) gives the exact order.

## Design Rules

- **Lints**: The workspace denies `unsafe_code`, `clippy::print_stdout`, and `clippy::print_stderr`. Only
  the allocator test permits `unsafe` code.
- **Errors**: Each error contains an i18n key and arguments. The `Display` output contains only the key.
- **Debug output**: Types that contain secrets use a manual `Debug` implementation. It shows `[REDACTED]`.
- **Limits**: The `limits.rs` module defines all input limits as named constants. See
  [data-model.md](./data-model.md#input-limits).
- **Links**: The scan does not follow directory links. It accepts a file link only when the target is inside
  the collection.

## Risks

| Risk | Effect | Control |
|------|--------|---------|
| `granit-parser` is a young crate. | An API change can break the parser. | Only `yaml/parse.rs` and `collection/scan.rs` use it. |
| The official schema changes under the same version. | New files can fail to open. | The commit and checksum identify the copy. |
| An unknown field can be a typing error. | The engine ignores the field. | The parser records a warning with the field path. |
| An executor starts a detached task. | A cancelled request continues. | The trait contract forbids it. |

## Complexity Tracking

These items are temporary gaps. They are not permanent exceptions. A project maintainer approved them on
2026-12-29.

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| **D1**: `default-members` does not contain only `apiman-cli`. | The `apiman-cli` crate does not exist yet. | An empty CLI crate is out of scope. The CLI feature adds this setting. |
| **D2**: Engine tests use a fake executor, not a local mock server. | No protocol crate exists yet. | A network client in the tests would duplicate `apiman-proto-http`. The HTTP feature adds the mock server. |
| **D3**: No CI workflow runs the checks. | The specification excludes CI files. | [quickstart.md](./quickstart.md) gives the local commands. A small CI feature follows this feature, before the HTTP feature. |
