# Research: Core and Engine Foundation

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-29

This document records each technical decision, the reason, and the rejected alternatives. No
clarification stays open.

## Evidence

A throwaway prototype tested the YAML decisions. The repository does not contain the prototype. The
input was the 662 `.yml` files in the Bruno test suite (commit `c9b94c9`).

| Check | Result |
|-------|--------|
| Files that parse | 660 of 662. Bruno damaged the other 2 files on purpose. |
| Parsed files with identical data after a write | 660 of 660 |
| Comment-free collection files | 628 |
| Files with zero changed lines after a write, without blank lines | 452 of 628 |
| Files with exactly one changed line | 153 of 628 |
| Files with a key that the official schema does not define | 18 of 632 |
| Scan of 500 files of 200 KB each | 24 ms to 43 ms in a debug build |
| Maximum bytes that the scan read from one 200 KB file | 1,024 |

The candidate runtime dependencies compile with Rust 1.88 and Rust 1.101.

## R1. Rust version and edition

- **Decision**: Use edition 2024 and `rust-version = "1.88"`.
- **Rationale**: Every selected crate supports Rust 1.88. This version also supports `let` chains.
- **Alternatives considered**: The newest compiler would exclude users of older Linux packages.

## R2. YAML parser

- **Decision**: Use `granit-parser` 3.1 as an event parser. Build one small `Node` tree in
  `apiman-core`.
- **Rationale**: One parser supplies all the necessary functions:
  - Comment events, which FR-103 needs
  - Streaming input, which lets the scan stop after the `info` section (FR-087)
  - Nesting limits (FR-089)
  - Pure Rust code with one small dependency
- **Alternatives considered**:
  - `serde_yaml` is deprecated.
  - `serde_yaml_ng` and `serde_norway` had no release in the last two years. They also hide comments.
  - `saphyr-parser` 0.5 discards comments.
  - `serde-saphyr` 3.2 uses `granit-parser` internally. It converts data directly into Rust types. This
    model makes it hard to keep unused sections and number text.

## R3. Document model and unused sections

- **Decision**: Keep the full file as a `Node` tree in `RequestDocument`. `RequestModel` is a typed view
  of the sections that this feature uses. A save merges only those sections into the tree.
- **Rationale**: Unused sections stay in the tree, so a save cannot lose them (FR-084). Plain scalars
  keep their source text, so `1.0` does not become `1`.
- **Alternatives considered**: Typed structures for all 104 schema definitions need much more code. A
  missing field in one structure would cause silent data loss.

## R4. Unknown fields and key order

- **Decision**: Use one static table in `apiman-core`. For each schema definition, the table lists the
  permitted keys in canonical order.
  - The parser uses the table to reject unknown keys.
  - The writer uses the table to sort keys.
  - A test compares the table with the pinned official schema.
- **Rationale**: One table supplies both rules. The runtime does not need a JSON Schema library.
- **Key order**: The table uses the order that the Bruno writer uses. The schema property order is
  different and would create large diffs. FR-086 adds one exception: `info` is first in each file.
- **Union rule**: When a definition is a `oneOf` union, the parser accepts the keys of all variants. It
  does not reject an unknown `type` value. The executor reports an unsupported value.
- **Free-form data**: The `extensions` section accepts every key and keeps the source order.
- **Alternatives considered**: `jsonschema` at runtime adds many dependencies to the binary.

## R5. YAML writer

- **Decision**: Write a small emitter in `apiman-core`. It uses these rules:
  - Two-space indentation, no line wrapping, and one final newline
  - A blank line before each top-level section
  - Plain scalars when the text is safe, and double quotes when it is not
  - Single quotes when the text contains double quotes but no single quotes
  - Literal blocks (`|`) for text with more than one line
- **Rationale**: These rules follow the Bruno writer. Teams can use both tools with small Git diffs. The
  output depends only on the data, so identical models give identical bytes (FR-041).
- **Alternatives considered**: The writer could keep the source quotes and key order. Identical data
  would then produce different files, which FR-041 does not permit.

## R6. Atomic write, conflicts, and comments

- **Decision**: Use `tempfile` in the target directory. Divide the write into `prepare` and `commit`.
  1. `prepare` writes the bytes to a unique temporary file and calls `sync_all`.
  2. `commit` reads the target again and compares it with the loaded fingerprint.
  3. `commit` counts the comments in the target and applies the comment rule.
  4. `commit` renames the temporary file over the target.
- **Fingerprint**: The byte length and a 64-bit hash of the loaded bytes.
- **New files**: `commit` uses a rename that fails when the target exists.
- **Permissions**: The new file gets the permissions of the old file. `tempfile` uses mode `0600`.
- **Temporary names**: The prefix is `.apiman-` and the suffix is `.tmp`. The scan ignores these files.
- **Rationale**: If the caller drops the prepared write, the temporary file is deleted. A test can thus
  stop a write before the rename.
- **Known limit**: A very small time gap stays between the comparison and the rename. No portable file
  system call removes this gap.

## R7. Async traits

- **Decision**: `ProtocolExecutor::execute` returns a boxed `Send` future. `apiman-core` uses only the
  standard library for this type.
- **Rationale**: `Arc<dyn ProtocolExecutor>` needs a trait that supports dynamic dispatch. An `async fn`
  in a trait does not support it. `apiman-core` stays independent of Tokio.
- **Alternatives considered**: `async-trait` gives the same result with a macro dependency.

## R8. Engine runtime, timeout, and cancellation

- **Decision**: Use Tokio with only the `time`, `sync`, and `macros` features. The caller supplies the
  runtime. The engine drops the request future after a timeout or a cancellation.
- **Rationale**: A dropped future stops the request immediately (FR-110). The `net` feature stays off.
- **Contract for executors**: An executor MUST stop its work when the engine drops the future. It MUST
  NOT start a detached task.
- **Cancel token**: A small type around `tokio::sync::watch`. `tokio-util` adds more dependencies.
- **File access**: The engine reads collection files with blocking calls. The files are small, and the
  engine runs one step at a time.

## R9. Response body storage

- **Decision**: `ResponseBodyWriter` accepts chunks. It moves the data to a `NamedTempFile` when the
  total size exceeds the RAM limit.
- **Rationale**: `tempfile` creates files that only the current user can read. It deletes them on drop.
- **Directory**: The default is the system temporary directory. Some Linux systems keep this directory
  in RAM. For this reason, the caller can select another directory.

## R10. Variable resolution

- **Decision**: Split each text into literal parts and tokens. Expand tokens with a stack of active names.
- **Rules**:
  - The stack finds loops and gives a `CoreError`.
  - The resolver expands tokens in collection, folder, request, and environment values.
  - Captured values, caller overrides, `.env` values, and process environment values stay plain text.
  - One text has a limit of 10,000 expansions and 64 levels. This limit stops exponential growth.
- **Rationale**: The resolver never scans its own output again. A captured token thus cannot expand
  (FR-092).

## R11. `.env` parser

- **Decision**: Write a small parser in `apiman-core`. It supports comments, quotes, and the `export`
  prefix. It does not expand variables.
- **Rationale**: `dotenvy` expands variables from the process environment. That behavior conflicts with
  FR-093. Its last release was in 2023.

## R12. Redaction and sanitization

- **Decision**: Use `aho-corasick` to find all secret values in one pass. The longest match has priority.
- **Rationale**: Repeated replacement can damage earlier markers. One pass prevents this error.
- **Order**: The engine redacts first and sanitizes second. Sanitized text could hide a secret that
  contains a control character.
- **Final pass**: The engine redacts the report again at the end of the run. A later step can capture a
  value that an earlier step shows.
- **Captured values**: The redactor also masks captured values of 6 or more characters (FR-095).
- **Sanitizer**: It escapes C0, DEL, and C1 control characters, and Unicode direction overrides. The
  escaped form is `\u{1b}`.

## R13. i18n catalog

- **Decision**: Store `crates/apiman-core/i18n/en.yml` as a flat map. Embed it with `include_str!` and
  parse it with the YAML parser from R2.
- **Rationale**: The catalog needs no new dependency. A lookup after construction reads a hash map and
  does not allocate.
- **Test**: A counting allocator in one test binary proves zero allocation.
- **Alternatives considered**: `fluent` supports complex grammar but is large. `phf` needs a build script.

## R14. Assertion and capture expressions

- **Decision**: Support a small path language. See
  [assertion-expressions.md](./contracts/assertion-expressions.md).
- **Rationale**: Bruno evaluates JavaScript expressions. A script runtime is out of scope. Paths such as
  `res.status` and `res.body.user.id` cover the common cases.
- **Regular expressions**: Use `regex-lite`. It has linear run time, so a hostile pattern cannot block the
  engine. It has no dependencies.

## R15. Reports

- **Decision**: Use `serde` and `serde_json` for JSON. Write JUnit XML with a small internal writer.
- **Rationale**: The XML output has only four element types. The sanitizer already removes characters that
  XML 1.0 forbids.
- **Tests**: `jsonschema` validates JSON against a
  [report schema](./contracts/run-report.schema.json). `roxmltree` parses the XML.

## R16. Official schema

- **Decision**: Store a fixed copy of the schema in the test fixtures.
  - Repository: `opencollection-dev/opencollection`
  - Commit: `35ee5c302f1d4953b86df7c880d320fe7407c823`
  - File: `packages/oc-schema/src/opencollection.schema.json`
  - SHA-256: `cca02c6fe91343e9a0a7697a28d80a93903785548ac6ae50917c825b5b4f260b`
- **Rationale**: The official identifier is `v1.0.0`, but the npm package is version 0.16.1. A commit and a
  checksum identify the exact content.
- **Test library**: `jsonschema` 0.68 without default features. It then needs no network crates.

## R17. Bruno compatibility rules

The prototype and the Bruno source code gave these rules:

- **Timeout zero**: Bruno writes `timeout: 0` in most files. The value means "not set". The engine uses
  the default of 30 seconds. The constitution does not permit a request without a timeout.
- **Missing authentication**: Bruno writes `auth: inherit` to inherit. It omits `auth` for no
  authentication. The engine inherits only for `inherit`. This rule prevents an unwanted credential leak.
- **Missing folder authentication**: The engine continues with the parent folder and then the collection.

## R18. Interoperability limits for review

These limits follow the current specification. A maintainer can change them with a specification edit.

- **Strict fields**: 18 of 632 Bruno files contain keys outside the official schema. Examples are
  `akamai-edgegrid` authentication and `enabled` in environment variables. The parser rejects these
  files.
- **Root file order**: Bruno writes `opencollection` before `info` in `opencollection.yml`. FR-086 requires
  `info` first. If a team uses both tools, each tool moves this line.
- **Process variables**: 10 Bruno files use `{{process.env.NAME}}`. The specification does not define this
  form. The resolver reports an undefined variable.
- **Environment options**: The engine does not apply `extends`, `externalSecrets`, or the explicit proxy
  configuration. It records a warning for each one.
