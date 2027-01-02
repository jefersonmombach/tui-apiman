# Implementation Plan: OAuth 2.0 Authorization and Memory Indicator

**Branch**: `006-oauth2-memory-indicator` | **Date**: 2027-01-01 | **Spec**: [spec.md](./spec.md)

## Summary

This feature adds OAuth 2.0 authorization with three grant types, and it adds a memory indicator to the status bar.

`apiman-core` reads and writes the configuration. `apiman-engine` gets, stores, and refreshes tokens. It sends each
token call through `ExecutorRegistry`, so it needs no HTTP crate. Before the executor call, the engine replaces the
OAuth 2.0 section with an `apikey` section. The HTTP executor already protects such a value after a redirect.

`apiman-tui` supplies the sign-in dialog, the callback listener, the token section, and the settings of folders and
collections. The run command uses the same engine and never asks a question. [research.md](./research.md) gives the
reason for each decision.

## Technical Context

**Language/Version**: Rust, edition 2024, `rust-version = "1.88"`

**Primary Dependencies**:

| Crate | New normal dependencies |
|-------|-------------------------|
| `apiman-core` | `base64` 0.23, `getrandom` 0.4, `sha2` 0.11 without default features |
| `apiman-engine`, `apiman-proto-http`, `apiman-cli` | none |
| `apiman-tui` | `memory-stats` 1.2, only on macOS and Windows. Tokio features `net` and `io-util`. |

All new crates have the license `MIT OR Apache-2.0`, which `about.toml` accepts.

**Storage**: OpenCollection files. Tokens stay only in RAM.

**Testing**: `cargo test` with a mock identity provider on the loopback interface, `TestBackend`, and a fake executor

**Target Platform**: Linux, macOS, and Windows. The prototypes ran only on Linux.

**Project Type**: Changes to the five crates of the Cargo workspace

**Performance Goals**: SC-005 (one token call for 100 requests), SC-007 (1 s headless failure), SC-010 (100 ms
reaction), and SC-011 (3 s indicator delay)

**Constraints**:

- The engine contains no HTTP crate, and `apiman-tui` contains no protocol name.
- The indicator causes no draw while its number stays the same. Its draw allocates no memory.
- No file contains a token, an authorization code, or a resolved secret value.
- The workspace denies `unsafe` code and the `print` macros.

**Scale/Scope**: 81 functional requirements, 6 user stories, and 14 success criteria

No item needs clarification.

## Constitution Check

*GATE: This check passed before Phase 0, with the items in Complexity Tracking. It gave the same result after Phase 1.*

| Principle | Result | Evidence |
|-----------|--------|----------|
| I. Scope and roadmap | Pass | A different protocol can use the token engine. Its descriptor supplies the fields. |
| II. English and ASD-STE100 | Pass | Only the files in `i18n/` contain other languages. |
| III. i18n design | Pass | Three catalogs contain all texts, also the browser page. See [i18n-keys.md](./contracts/i18n-keys.md). |
| IV. Modular workspace | Pass | The boundary tests continue to apply. See R5, R12, and R14. |
| V. Low RAM use | Pass, with item C1 | The 2-second timer causes a draw only after a change of the number. See R6, R16, and R17. |
| VI. Terminal and logs | Pass | Each new action has a key and a click target. The copy uses the existing clipboard mode. |
| VII. OpenCollection and Git | Pass | Schema tests include each grant type. All writes are atomic. See R1 and R3. |
| VIII. Security and privacy | Pass | See R8, R11, R12, R13, and R19. |
| IX. Network and TLS | Pass | A token call uses the TLS, proxy, and timeout options of the request. |
| X. Headless engine and CLI | Pass, with items D5 and D6 | `NonInteractiveAuthorizer` is the default, so a run never waits for a user. |
| XI. Quality checks | Pass | The CI workflow already runs all checks with `--workspace`. |
| XII. Releases | Pass | The `http` preset contains the token engine and no TUI crate. |

## Project Structure

### Documentation (this feature)

```text
specs/006-oauth2-memory-indicator/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── collection-file.md       # OAuth 2.0 keys and the token prefix
│   ├── token-calls.md           # Token calls, callback, and token attachment
│   ├── core-auth.md             # Additions to core and proto-http
│   ├── engine-oauth2.md         # Token engine and run command
│   ├── workspace-ui.md          # Editor, dialog, keys, and status bar
│   └── i18n-keys.md
├── checklists/requirements.md
└── tasks.md                     # /speckit-tasks creates this file
```

### Source Code (repository root)

```text
Cargo.toml                       # Shared versions of the new crates
README.md                        # OAuth 2.0 and the memory indicator
crates/
├── apiman-core/
│   ├── i18n/{en,pt-BR,es}.yml
│   ├── src/
│   │   ├── auth/                # mod.rs, pkce.rs, callback.rs, and address.rs
│   │   ├── collection/defaults.rs # DefaultsDocument
│   │   ├── collection/prefixes.rs # Token prefixes in opencollection.yml
│   │   ├── collection/manage.rs # Prefixes after a rename or a delete
│   │   ├── protocol.rs          # Field metadata, defaults_tabs, and body_limit
│   │   ├── redact.rs            # Credential names
│   │   ├── response.rs          # Size limit
│   │   └── error.rs
│   └── tests/                   # auth.rs, defaults.rs, and more tests in the existing files
├── apiman-engine/
│   ├── src/
│   │   ├── oauth2/              # mod.rs, store.rs, call.rs, and sign_in.rs
│   │   ├── inherit.rs           # Source of an inherited configuration
│   │   ├── runner.rs            # Token steps before the executor call
│   │   ├── session.rs           # TokenStore in RunSession
│   │   ├── options.rs           # always_fetch_tokens
│   │   └── error.rs
│   └── tests/oauth2.rs          # Fake executor
├── apiman-proto-http/
│   ├── src/ui.rs                # OAuth 2.0 fields and defaults_tabs
│   ├── src/executor.rs          # body_limit
│   └── tests/oauth2.rs          # Mock identity provider
├── apiman-tui/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── memory.rs            # Reader, number, and prepared texts
│   │   ├── browser.rs           # Start of the default browser
│   │   ├── runtime.rs           # 2-second timer and new effects
│   │   ├── tasks/sign_in.rs     # Authorizer and callback listener
│   │   ├── tasks/engine.rs      # Token actions
│   │   ├── app/token.rs         # Token section and its actions
│   │   ├── app/sign_in.rs       # State of the dialog
│   │   ├── app/editor.rs        # Requests, folders, and collections
│   │   ├── input/{keys,mouse}.rs
│   │   └── render/              # token.rs, sign_in.rs, and status_bar.rs
│   └── tests/                   # authorization.rs, sign_in.rs, memory.rs, and the existing files
└── apiman-cli/
    ├── src/run.rs               # Sets always_fetch_tokens
    └── tests/oauth2.rs          # Exit codes, reports, and network flags
```

**Structure Decision**: No new crate is necessary. The engine owns the token rules, and `apiman-core` owns the formats.
Only `apiman-tui` opens a callback port or a browser.

## Implementation Order

1. Add the module `auth`, the schema tests, and the redactor functions to `apiman-core`. Add the size limit.
2. Add the token store, the token calls, and the attachment to `apiman-engine`. Complete the headless runs.
3. Add the field metadata and the HTTP descriptor. Add the editor fields and the token section.
4. Add `DefaultsDocument`, the token prefixes, and the settings of folders and collections.
5. Add the sign-in: the authorizer, the listener, the browser start, and the dialog.
6. Add the memory reader, the indicator, and the window below 60 columns. This step needs no other step.
7. Complete the translations, update the README, and run the quickstart guide.

The redactor functions come in step 1, before the first token exists.

## Design Rules

- **Tree first**: The YAML tree is the source of truth. The typed configuration is only a view.
- **Resolved values stay in the engine**: No function converts a resolved configuration or a token into a document.
- **Mask first**: The engine adds a secret to the redactor before it uses the secret in a call, an error, or an event.
- **One check**: Only `SignInRequest` can create an `AuthorizationCode`, and it checks the state value.
- **No protocol names**: The source of `apiman-tui` contains no protocol name and no payload path.
- **User action**: Only an explicit action, a send, or a run can start a token call or a sign-in.
- **Prepared text**: `update()` prepares the token section and the indicator. `render()` only borrows the text.

## Corrections of the Plan Input

The plan input and the specification differ in these items. The plan follows the specification, the official schema, and
the constitution. Items P1 and P2 change what the user sees. The user confirmed them on 2027-01-01.

| Item | Input | Plan | Reason |
|------|-------|------|--------|
| P1 | The indicator shows one decimal place, for example `12.4 MB`. | It shows a whole number, for example `12 MB`. | FR-071. A decimal place also causes more draws. |
| P2 | The indicator and `F1 Help` are in the same row. | The indicator is in the status bar, and `F1 Help` is directly above it. | FR-072 |
| P3 | The expiry margin is, for example, 30 seconds. | 10 seconds | FR-033 |
| P4 | A token call uses the redirect limit and `--max-redirects`. | It follows no redirect. | FR-021. A redirect could send the client secret to a different server. |
| P5 | The cache key is the identifier or a hash. | The key contains the identifier and the full configuration. | FR-032 |
| P6 | Extra parameters use `BTreeMap`. | They use ordered lists with a place. | The schema stores lists, and FR-013 requires the place. |
| P7 | The browser page has static English text. | The page is translated. | FR-055 |
| P8 | New keys are in the English catalog. | They are in all three catalogs. | FR-079 |
| P9 | Windows starts the browser with `cmd /C start`. | It uses `rundll32`. | `cmd` splits an address at the character `&`. See R13. |
| P10 | The listener closes after one request. | It closes after the correct callback, a cancel, or 5 minutes. | An unrelated request must not stop a sign-in. |
| P11 | `AuthConfig` has the values `Bearer` and `Basic`. | The value `Other` contains them. | `apiman-proto-http` already has these rules. See R1. |
| P12 | The variable priority has four levels. | The existing priority stays, with captured values, request variables, and folder variables. | The resolver of feature 001 |
| P13 | Reports mask request addresses and request headers. | Reports contain neither of them today. The mask covers errors, captures, and responses. | The report format does not change. |
| P14 | The quality checks use no `--workspace` or `--all`. | They include all crates. | Constitution, principle XI |

## Specification Updates

The user approved these items on 2027-01-01. The specification contains all changes.

| Item | Earlier text | Change |
|------|--------------|-----------------|
| S1 | SC-014 permitted changes only to tests that expect an OAuth 2.0 error. | Also permit changes to the tests that contain the exact list of dependencies, and to the test of the resize message (S3). |
| S2 | FR-008 had no rule for a folder without a collection file. | A save with a custom prefix gives a translated error there. See R3. |
| S3 | Feature 004 shows only the resize message below 60 columns. SC-012 requires the F1 control there. | Below 60 columns, the two last rows show the F1 control and the indicator. The help overlay also opens. See FR-081 and R18. |
| S4 | SC-014 did not permit changes to the test of the secret fields, or changes that a test needs to compile. | Also permit these two changes. The expected results of the second group stay the same. See [core-auth.md](./contracts/core-auth.md). |
| S5 | FR-013 permitted the places header and body for a parameter of the sign-in. | A parameter of the sign-in has only the place query. See R2. |
| S6 | FR-047 required the full address on the screen, and FR-064 requires a mask. | The screen masks only the secrets of FR-064. The copy contains the full address. See R19. |

## Risks

| Risk | Effect | Control |
|------|--------|---------|
| No prototype ran on macOS or Windows. | The browser start or the memory value can be wrong there. | The quickstart guide has manual tests for both systems. |
| A different tool renames a file with a custom prefix. | The request uses `Bearer`. | The README tells the user. The editor shows the active prefix. |
| A rename with a custom prefix changes two files. | A failure between the two renames leaves an unused key. | The new key comes first, so the request never loses its prefix. |
| The editor gets folders and collections. | The behavior for requests can change. | The change of the editor is a separate step with no new function. All tests stay. |
| Some identity providers do not follow RFC 6749 exactly. | A token call fails. | Users can select the place of the credentials and add parameters. |
| Port 8765 can be in use. | The automatic callback does not work. | The dialog tells the user, and the paste always works. |

## Complexity Tracking

Items C1, D5, and D6 come from the [plan of feature 003](../003-git-cli-runner/plan.md#complexity-tracking), which
contains the approvals. This feature adds no new violation of the constitution.

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| **C1**: `ring` contains C and assembly code. | `rustls` needs a cryptography provider. | Feature 002 examined the alternatives. The new crates contain no C code. |
| **D5**: `--output` writes a report to a file. | This feature does not change it. | See feature 003. |
| **D6**: A second signal gives exit code 130 in the run command. | This feature does not change it. | See feature 003. |
