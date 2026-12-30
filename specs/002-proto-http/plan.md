# Implementation Plan: HTTP Protocol Crate

**Branch**: `002-proto-http` | **Date**: 2026-12-30 | **Spec**: [spec.md](./spec.md)

## Summary

This feature adds the `apiman-proto-http` library crate. `HttpExecutor` sends HTTP and HTTPS requests, and
`HttpUiDescriptor` describes the request editor.

The executor uses the low-level `hyper` client with `rustls`. It controls each redirect, proxy, and client
certificate itself. It also drives each connection inside the caller future, so a dropped future closes the socket.
[research.md](./research.md) gives the reason for each decision.

## Technical Context

**Language/Version**: Rust, edition 2024, `rust-version = "1.88"`

**Primary Dependencies**:

| Group | Crates |
|-------|--------|
| HTTP | `hyper` (`client`, `http1`), `hyper-util` (`client-proxy`, `http1`, `tokio`) |
| TLS | `rustls` (`ring`, `std`, `tls12`), `tokio-rustls` (`ring`, `tls12`), `rustls-native-certs` |
| Data | `url`, `percent-encoding`, `base64`, `cookie_store` without default features |
| Runtime | `tokio` (`fs`, `io-util`, `net`, `time`). The test code adds `rt` as a development feature. |
| Project | `apiman-core` |
| Test only | `apiman-engine`, `http-body-util`, `rcgen`, `tempfile`, `jsonschema`, `serde_json`, `roxmltree`, the server features of `hyper`, and the `rt` feature of `tokio` |

**Storage**: Large responses use temporary files. The cookie jar exists only in RAM.

**Testing**: `cargo test` with unit tests and a mock server on the loopback interface

**Target Platform**: Linux, macOS, and Windows

**Project Type**: One library crate in the Cargo workspace

**Performance Goals**: The executor opens one connection for sequential requests to the same origin.

**Constraints**:

- RAM use for one response body is at most the RAM limit plus one chunk.
- Each upload uses one 64 KiB buffer.
- The crate starts no background connection task.
- The crate does not write to stdout or stderr.
- The tests use no internet access.

**Scale/Scope**: 96 functional requirements, 6 user stories, and 16 success criteria

No item needs clarification.

## Constitution Check

*GATE: This check passed before Phase 0, with the items in Complexity Tracking. It gave the same result after Phase 1.*

| Principle | Result | Evidence |
|-----------|--------|----------|
| I. Scope and roadmap | Pass | The core traits and the engine do not change. |
| II. English and ASD-STE100 | Pass | All artifacts use English and short sentences. |
| III. i18n design | Pass | Errors and descriptors contain keys. `en.yml` contains the text. |
| IV. Modular workspace | Open item D1 | A test examines the dependency list of the crate. |
| V. Low RAM use | Pass, with item C1 | Bodies move in chunks. `rustls` replaces OpenSSL. |
| VI. Terminal and logs | Not applicable | This feature has no terminal code. |
| VII. OpenCollection and Git | Pass | The executor reads the payload node. It writes no collection file. |
| VIII. Security and privacy | Pass | See R7, R9, and R11. |
| IX. Network and TLS | Pass | See R4 to R6. A later feature adds the CLI flags. |
| X. Headless engine | Pass | E2E tests use `apiman-engine` and a mock server. |
| XI. Quality checks | Open item D3 | Developers run all checks locally. |
| XII. Releases | Not applicable | This feature creates no binary. |

## Project Structure

### Documentation (this feature)

```text
specs/002-proto-http/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── http-api.md
│   ├── http-payload.md
│   └── error-keys.md
├── checklists/requirements.md
└── tasks.md                     # /speckit-tasks creates this file
```

### Source Code (repository root)

```text
Cargo.toml                       # New member and shared versions
crates/
├── apiman-core/i18n/en.yml      # New error keys and UI keys only
└── apiman-proto-http/
    ├── Cargo.toml
    ├── src/
    │   ├── lib.rs               # Public exports
    │   ├── executor.rs          # HttpExecutor, deadline, and redirect loop
    │   ├── payload.rs           # Payload node to HttpRequest
    │   ├── target.rs            # URL checks, path parameters, and query parameters
    │   ├── auth.rs              # basic, bearer, and apikey
    │   ├── body.rs              # Body plans and upload streams
    │   ├── files.rs             # Path permission checks
    │   ├── redirect.rs          # Method, header, and origin rules
    │   ├── cookies.rs           # Cookie jar
    │   ├── tls.rs               # Trust store, client certificates, and settings key
    │   ├── connect.rs           # DNS, TCP, proxy, and TLS steps
    │   ├── pool.rs              # Idle connections and the connection driver
    │   ├── error.rs             # HTTP error keys
    │   └── ui.rs                # HttpUiDescriptor
    └── tests/
        ├── support/mod.rs       # Mock server, proxy, and test certificates
        ├── boundaries.rs        # SC-004
        ├── requests.rs          # SC-005, SC-006, and SC-016
        ├── auth.rs              # SC-015
        ├── files.rs             # SC-013
        ├── responses.rs         # SC-007
        ├── cancel.rs            # Timeout and dropped futures
        ├── tls.rs               # SC-008
        ├── proxy.rs             # SC-009
        ├── redirects.rs         # SC-010
        ├── redaction.rs         # SC-011
        ├── i18n.rs              # FR-060
        └── engine.rs            # SC-012
```

**Structure Decision**: The `crates/` directory gets one new library crate. Each module has one responsibility.
Only `connect.rs`, `pool.rs`, and `tls.rs` use the network libraries directly.

## Implementation Order

1. Create the crate, the dependency test, the error keys, and the UI descriptor (User Story 1).
2. Add the payload, URL, authentication, file, and body modules. Add the plain connection and the mock server (User
   Story 2).
3. Add the response stream, the deadline, and the cancellation tests (User Story 3).
4. Add TLS, client certificates, and proxies (User Story 4).
5. Add redirects, cookies, and the tests for secret values (User Story 5).
6. Run a two-step collection through `apiman-engine` (User Story 6).

User Stories 3 and 4 do not depend on each other. Both need step 2. User Story 5 needs the pool and TLS modules.

## Design Rules

- **Check before send**: The executor checks the method, URL, headers, authentication, and files before it opens a
  socket.
- **Error text**: Error arguments contain only the values in [error-keys.md](./contracts/error-keys.md). They never
  contain the text of a library error.
- **Connections**: The caller future drives each connection. No `tokio::spawn` call exists in the crate.
- **Files**: One function opens every upload file and mTLS file. It applies the permission rule each time.
- **Locks**: The executor does not hold a lock across an `await` point.
- **Debug output**: Types that contain secrets use a manual `Debug` implementation.

## Risks

| Risk | Effect | Control |
|------|--------|---------|
| The crate has its own connection pool. | An error can affect all requests. | Tests cover reuse, closed connections, and early responses. |
| The cookie jar has no public suffix list. | A server at `a.co.uk` can set a cookie for `co.uk`. | The jar exists only in RAM and belongs to one executor. |
| A cancelled DNS lookup can continue in a runtime thread. | The thread stays busy for a short time. | The lookup holds no socket and no temporary file. |
| The engine and the executor use the same timeout. | A report can contain one of two timeout keys. | The specification permits both keys. |

## Complexity Tracking

A project maintainer approved these items on 2026-12-30.

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| **C1**: `ring` contains C and assembly code. | `rustls` needs a cryptography provider. | `graviola` needs no C compiler, but it does not support older processors. `rustls-rustcrypto` is only a pre-release. See [R3](./research.md#r3-cryptography-provider). |
| **D1**: `default-members` does not contain only `apiman-cli`. | The `apiman-cli` crate does not exist yet. | An empty CLI crate is out of scope. The CLI feature adds this setting. |
| **D3**: No CI workflow runs the checks. | The specification excludes CI files. Feature 001 planned a CI feature before this feature, but it does not exist. | [quickstart.md](./quickstart.md) gives the local commands. The CI feature must come before the CLI feature. |

This feature closes item D2 of feature 001. The engine tests get a real executor and a local mock server.
