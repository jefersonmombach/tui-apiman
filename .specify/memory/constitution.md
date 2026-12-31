# tui-apiman Constitution

tui-apiman is a terminal API client written in Rust. It is similar to Bruno and follows the
OpenCollection standard. It also provides a headless execution engine for automated tests. It uses
minimal RAM and minimal CPU resources.

In this document, MUST and MUST NOT identify mandatory rules. MAY identifies an optional item.

## Core Principles

### I. Project Scope and Roadmap

- The project MUST supply a fast API client that runs in the terminal and works well with Git.
- OpenCollection files on disk MUST be the single source of truth for collections and requests.
- The MVP MUST include these functions:
  - HTTP/REST requests
  - Git workflows
  - Automated collection runs for end-to-end (E2E) tests
- The CLI runner MUST work in CI/CD pipelines, as Newman and the Bruno CLI do.
- Future versions will add GraphQL, gRPC, and WebSocket support.
- Future versions MAY add cURL import and export, OpenAPI import, and CSV or JSON data runs.
- Future CLI runners MAY support tag filters such as `--tags` and `--exclude-tags`.
- A new protocol MUST NOT require changes to the core, engine, or TUI architecture.

**Rationale**: A small MVP lets the project deliver a useful tool early. A stable architecture lets
the project add protocols without a redesign.

### II. English-Only and ASD-STE100 Policy

- Contributors MUST write all project files only in English.
- This rule applies to these items:
  - The constitution, specifications, plans, tasks, and architecture records
  - Source code, identifiers, code comments, and developer logs
  - Installer scripts, commit messages, pull requests, and documentation
- The repository MUST NOT contain non-English text.
- The only exception is translation files inside the dedicated internationalization (i18n) directory.
- Contributors MUST write all specifications strictly in ASD-STE100 (Simplified Technical English).
- Every specification MUST follow these ASD-STE100 rules:
  - Use short sentences.
  - Limit procedure sentences to 20 words.
  - Limit description sentences to 25 words.
  - Use active voice and simple verb tenses.
  - Give one instruction per sentence.
  - Use one approved word for one meaning.
  - Do not use synonyms for the same technical term.
  - Keep noun groups to 3 words or fewer.
  - Do not use idioms, slang, or semicolons.
  - Use consistent technical names for Rust, protocol, and library terms.
- Reviewers MUST check every specification against both rules before approval.

**Rationale**: One language and one controlled style make each requirement clear. Clear requirements
reduce errors for contributors, translators, and automated agents.

### III. Internationalization (i18n) Design

- The application design MUST include i18n from the start.
- Translation files MUST contain all user-facing text.
- This rule applies to these items:
  - TUI labels, menus, status bars, dialogs, and help screens
  - CLI output and user error messages
- UI code and CLI code MUST NOT contain user-facing strings.
- English (`en`) MUST be the primary language.
- The application MUST show the English text when a translation key is missing.
- The i18n layer MUST be small and fast.
- The application MUST load translation files at compile time or only when it needs them.
- The TUI render loop MUST NOT allocate RAM for translations.

**Rationale**: It is expensive to extract strings from finished code. An early i18n design prevents
this cost and keeps the render loop fast.

### IV. Modular Cargo Workspace and Feature Selection

The repository MUST be a Cargo Workspace. The workspace MUST divide the code into these crates:

- **`apiman-core`** contains the shared domain code.
  - It contains domain models, the OpenCollection parser and writer, and variable substitution.
  - It also contains Git commands, i18n traits, and protocol traits.
  - It MUST NOT depend on network libraries, protocol libraries, or TUI libraries.
- **`apiman-engine`** contains the headless execution engine.
  - It manages `ExecutorRegistry`, request runs, folder runs, and collection runs.
  - It also manages assertion checks and run reports.
  - It MUST NOT depend on TUI libraries such as `ratatui` or `crossterm`.
  - It MUST NOT depend on specific protocol crates.
- **`apiman-proto-*`** crates contain the protocol code.
  - Each protocol MUST have one separate crate.
  - Examples are `apiman-proto-http`, `apiman-proto-graphql`, `apiman-proto-grpc`, and
    `apiman-proto-ws`.
  - Each protocol crate MUST depend only on `apiman-core` and its own minimal network libraries.
- **`apiman-tui`** contains the terminal interface.
  - It uses `ratatui`, `crossterm`, `apiman-core`, and `apiman-engine`.
  - It MUST NOT contain protocol-specific logic or run protocols directly.
  - It MUST build panels from `apiman-core` traits and descriptors.
- **`apiman-cli`** contains the main binary.
  - It MUST register enabled protocols into `apiman-engine` with Cargo feature flags.
  - It MUST expose both the interactive TUI and the CLI runner.

These rules apply to feature selection:

- Users MUST be able to select protocols and TUI support at compile time with Cargo feature flags.
- Future scripting support MUST stay behind an optional `scripting` feature flag.
- Users MUST be able to build one protocol, many protocols, or all protocols.
- Users MUST be able to build the CLI runner without TUI dependencies.
- The workspace MUST set `default-members` to only `apiman-cli`. This setting makes the build
  commands work from the repository root.
- The workspace MUST support these build commands when the related protocol crates exist:

```bash
# Headless HTTP build
cargo build --release --no-default-features --features http

# Headless GraphQL build
cargo build --release --no-default-features --features graphql

# TUI and HTTP build
cargo build --release --no-default-features --features "tui,http"

# All protocols and TUI build
cargo build --release --features all
```

- Cargo MUST NOT download, compile, or link disabled protocols into the binary.
- The same rule applies to disabled scripting code and disabled TUI code.

**Rationale**: Strict crate boundaries keep each part easy to test and replace. Feature flags let
users pay only for the functions that they use.

### V. Low RAM Use, Performance, and Lightweight Scripting Rules

- Every crate MUST use low RAM and start fast.
- The application MUST use lazy loading for collections.
- At startup, the application MUST read only the directory tree and basic metadata.
- The application MUST NOT load full request bodies into RAM at startup.
- The application MUST read and parse each request file only when the user opens it. A collection
  run opens each request file when the run needs it.
- The application MUST provide a configurable RAM limit for response data.
- When a response exceeds the RAM limit, the application MUST write the data to temporary disk
  storage.
- The TUI MUST render only visible rows for large trees and large response bodies.
- The TUI render loop MUST follow these rules:
  - The render code MUST NOT copy response bodies or collections.
  - The RAM cost of each frame MUST depend only on the visible rows, not on the total data size.
  - The TUI MUST draw a frame only after an event or a state change.
  - An animation timer MUST run only while the related operation is in progress.
- Automated tests MUST compare the RAM that one frame allocates for small and large data sets.
- Automated tests MUST confirm that the TUI draws no frames when no event or state change occurs.
- Code MUST use borrowed or shared data when possible, for example `Cow`, `Arc<str>`, and slices.
- Contributors MUST prefer small pure-Rust crates over C libraries, for example `rustls` instead of
  OpenSSL.
- Each crate MUST enable only the necessary Tokio features.
- The release profile MUST contain these settings:

```toml
[profile.release]
lto = true
codegen-units = 1
strip = true
```

- If a future version adds request scripting, it MUST NOT embed the V8 runtime.
- In that case, contributors MUST evaluate lightweight script runtimes such as QuickJS, Lua, Rhai,
  or Boa.

**Rationale**: Low resource use is the main difference between tui-apiman and desktop API clients.
It is hard to recover performance after the design ignores it.

### VI. Terminal Ergonomics, Input, and Logging Robustness

Input rules:

- Users MUST be able to operate every TUI workflow with only the keyboard.
- The TUI MUST provide clear keyboard shortcuts and Vim-style navigation keys.
- Users MUST also be able to operate the TUI with a mouse.
- Mouse support MUST include tabs, tree items, buttons, panel focus, and scroll actions.
- Users MUST be able to edit large payloads in their `$EDITOR` program.
- The TUI MUST restore the terminal state correctly when the `$EDITOR` program closes.

Terminal safety and log rules:

- The TUI binary MUST register a panic hook before it enters raw mode.
- The panic hook MUST do these steps in this sequence:
  1. Disable raw mode.
  2. Exit the alternate screen.
  3. Print the stack trace.
- The application MUST NOT write debug logs to stdout or stderr while the TUI runs.
- The application MUST write debug logs to a log file or show them in an internal debug panel.
- The application MUST store configuration, cache, and log files in the standard user directories.
- On Linux and macOS, the application MUST use the XDG variables when they are set. If a variable is
  not set, the application MUST use the default directory in this table:

| Files | XDG variable | Linux and macOS default | Windows |
|-------|--------------|-------------------------|---------|
| Configuration | `XDG_CONFIG_HOME` | `~/.config/tui-apiman` | `%APPDATA%\tui-apiman` |
| Cache | `XDG_CACHE_HOME` | `~/.cache/tui-apiman` | `%LOCALAPPDATA%\tui-apiman\cache` |
| Logs | `XDG_STATE_HOME` | `~/.local/state/tui-apiman` | `%LOCALAPPDATA%\tui-apiman\logs` |

Clipboard rules:

- The TUI MUST support clipboard copy over SSH and tmux with the OSC 52 sequence.
- The TUI MUST provide a configurable clipboard mode with the values `auto`, `native`, and `osc52`.
- The TUI MUST NOT write to the native clipboard and OSC 52 at the same time. This rule prevents
  duplicate data and race conditions.

**Rationale**: Users work in many terminals, local and remote. A damaged terminal or a corrupted
screen causes users to lose trust in the tool.

### VII. OpenCollection Format, Atomic Writes, and System Git Integration

Format rules:

- OpenCollection YAML files (`.yml` and `opencollection.yml`) on disk MUST be the single source of
  truth.
- The MVP MUST NOT support the legacy `.bru` file format.
- Automated tests MUST validate the parser and writer against the official versioned JSON Schema for
  OpenCollection.
- The writer MUST write OpenCollection files in a readable format.
- The writer MUST keep key order stable so that identical data produces identical files.
- The writer MUST NOT add unnecessary format changes that create large Git diffs.

Atomic write rules:

- The application MUST write files atomically to reduce the risk of file corruption.
- An atomic write MUST use these steps:
  1. Write the updated content to a temporary file in the same directory.
  2. Rename the temporary file over the target file.

Git rules:

- The application MUST call the system `git` program for Git commands. Examples are status, diff,
  add, commit, push, and pull.
- The application MUST NOT include C Git libraries such as `libgit2`.

**Rationale**: Stable files make Git reviews easy to read. The system `git` program keeps the binary
small and uses existing SSH keys, GPG keys, and credential settings.

### VIII. Security, Secrets, and Privacy Policy

Privacy rules:

- The application MUST follow an offline-first policy.
- The application MUST NOT require a user account or a cloud service.
- The application MUST NOT collect or send telemetry data.

Untrusted input rules:

- The application MUST treat imported collections, environment files, and API responses as untrusted
  input.
- The application MUST sanitize or escape ANSI escape sequences and control characters before
  terminal rendering. This rule applies to data from YAML files and API responses.
- If a future version adds request scripting, it MUST run scripts in a restricted sandbox mode by
  default.

Secret rules:

- Users MUST be able to keep secrets outside Git version control.
- The application MUST NOT write secret values to files that Git tracks.
- The application MUST support local `.env` files that Git ignores.
- The application MUST support secret values from runtime environment variables.
- The application MUST automatically redact sensitive headers in logs, terminal output, and test
  reports. Examples are `Authorization`, `Cookie`, and API keys.
- The CLI runner MUST provide a flag, such as `--reporter-skip-all-headers`, to omit all headers from
  test reports.

**Rationale**: API clients process credentials and data from unknown servers. Safe defaults protect
users who do not change the configuration.

### IX. Network, TLS, and Proxy Policy

- The application MUST support custom Certificate Authority (CA) files with a CLI flag such as
  `--cacert`.
- The application MUST provide an option to ignore the default trust store when a user supplies a
  custom CA.
- The application MUST support client certificates for mutual TLS (mTLS) authentication.
- The application MUST respect system proxy variables by default.
- The CLI runner MUST provide a flag to disable proxy use for a run.
- The application MUST NOT disable TLS verification by default.
- The application MUST allow insecure TLS certificate bypass only as an explicit opt-in option.
- The CLI runner MUST provide an option, such as `--disable-cookies`, to turn off the cookie jar
  during automated runs.
- The application MUST enforce explicit timeout limits and redirect limits on each request.

**Rationale**: Company networks use private CAs, proxies, and mTLS. Secure defaults and explicit
limits prevent silent security failures and blocked pipelines.

### X. Headless Execution Engine, CLI Standards, and Automated Tests

Engine rules:

- `apiman-engine` MUST be a reusable Rust library crate.
- Other Rust applications and test suites MUST be able to embed `apiman-engine` directly.
- Both `apiman-tui` and the CLI runner MUST use `apiman-engine` to run requests.
- `apiman-tui` and the CLI runner MUST NOT duplicate execution logic.
- The engine MUST run single requests, folders, or complete collections in sequence.
- The engine MUST support runtime variables across steps so that one response can feed the next
  request.
- The engine MUST evaluate test assertions on responses. Examples are status codes, headers, body
  data, and response time.
- The engine MUST produce structured test reports in JSON and JUnit XML formats.

CLI runner rules:

- The CLI runner MUST operate without a terminal (TTY) and without user prompts.
- The CLI runner MUST support CI/CD options for these items:
  - Environment files
  - Variable overrides
  - Stop-on-failure
  - Timeouts
- The CLI runner MUST follow the Command Line Interface Guidelines (CLIG) for output and exit codes.
- The CLI runner MUST write primary data and structured reports (JSON or XML) only to stdout.
- The CLI runner MUST write status messages, warnings, progress output, and error messages only to
  stderr.
- The CLI runner MUST disable ANSI colors and animations in each of these conditions:
  - The output is not a TTY.
  - The user passes `--no-color`.
  - The `TERM` variable is `dumb`.
  - The `NO_COLOR` variable is set and is not empty.
- The CLI runner MUST use these exit codes:

| Exit code | Meaning |
|-----------|---------|
| 0 | All requests and assertions passed. |
| 1 | A request, assertion, or setup step failed. |
| 2 | CLI arguments or flags contain a syntax error. |

**Rationale**: One engine gives the same result in the TUI, in CI, and in other applications.
Predictable output and exit codes let scripts use the CLI runner safely.

## XI. Quality Checks and Test Rules

- Every pull request and every specification task MUST pass these checks:
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - All unit tests and integration tests
- These checks MUST cover every workspace crate, for example with the `--workspace` flag.
- Continuous integration (CI) and local checks MUST test isolated Cargo feature flags.
- CI MUST test single-protocol and headless-only builds, such as
  `--no-default-features --features http`. These tests confirm that protocols and the TUI have no
  coupling.
- Automated E2E tests MUST test `apiman-engine` against a local mock server.
- CI MUST validate the OpenCollection parser and writer against the official versioned JSON Schema.

**Rationale**: Automated checks find errors before review. Isolated feature builds find hidden
dependencies that a full build does not show.

## XII. Release Packaging, Build Presets, and Installers

Release archive rules:

- The project MUST publish prebuilt release archives for Linux, macOS, and Windows.
- Linux releases MUST be static musl binaries when possible. This rule reduces system library
  dependencies.
- Each release preset MUST have its own compressed archive.
- Linux and macOS archives MUST use the `.tar.gz` format.
- Windows archives MUST use the `.zip` format.
- Each release MUST include one checksum file named `SHA256SUMS`. This file MUST contain the SHA-256
  checksum of every release archive.

Release preset rules:

- The project MUST define standard release presets. It MUST NOT publish every feature combination.
- The project MUST support the required presets in this table:

| Preset | Status | Contents | MVP features |
|--------|--------|----------|--------------|
| TUI and CLI | Required | Interactive TUI and CLI runner with all stable protocols | `tui,http` |
| Headless CLI | Required | CLI runner without TUI crates and with all stable protocols | `http` |
| Headless HTTP | Optional | Minimal CLI runner with only the `http` feature | `http` |

- Users who need other feature combinations build from source with Cargo.

Binary name rules:

- Every release preset MUST use the shared binary name `apiman`. On Windows, the file name is
  `apiman.exe`.
- If a user starts the TUI in a build without TUI support, the binary MUST show a clear error
  message.

Installer rules:

- The project MUST provide official installer scripts at `scripts/install.sh` (POSIX shell) and
  `scripts/install.ps1` (PowerShell).
- Both installer scripts and their output text MUST be only in English.
- Each installer script MUST detect the operating system and CPU architecture.
- Each installer script MUST let users select a release preset, such as TUI or headless.
- Each installer script MUST use the TUI preset when the user does not select a preset.
- Each installer script MUST download the matching release archive and the `SHA256SUMS` file.
- Each installer script MUST verify the SHA-256 checksum before it extracts the archive.
- If the checksum does not match, the script MUST stop the installation and show a clear error
  message.
- Each installer script MUST install the binary into a standard user directory:
  - `~/.local/bin` or an equivalent directory on Unix
  - `%LOCALAPPDATA%\Programs\tui-apiman` or an equivalent directory on Windows
- The default installation directory MUST NOT require administrator rights.
- If `PATH` does not contain the installation directory, the script MUST show instructions to add it.
- The PowerShell script MUST update the user `PATH` only when the user asks for it.
- CI MUST test the POSIX shell and PowerShell installer scripts before CI publishes a release.

**Rationale**: A small set of presets keeps releases easy to test and select. Checksum verification
protects users from damaged or modified archives.

## Governance

**Precedence**

- This constitution has precedence over all other project practices and documents.
- Sections XI and XII have the same authority as the Core Principles.
- If a document conflicts with this constitution, contributors MUST correct the document or amend the
  constitution.

**Amendment procedure**

1. Open a pull request that changes `.specify/memory/constitution.md`.
2. Describe the change, the reason, and the effect on existing specifications and code.
3. Include a migration plan if the change makes existing work non-compliant.
4. Get approval from a project maintainer.
5. Update the version and the amendment date before the merge.

**Version policy**

The constitution MUST use semantic versions in the `MAJOR.MINOR.PATCH` format:

- MAJOR: The change removes a rule or redefines a rule in an incompatible way.
- MINOR: The change adds a principle or section, or expands a rule materially.
- PATCH: The change corrects or clarifies text and does not change the meaning.

**Compliance review**

- Every implementation plan MUST include a check against this constitution before design work starts.
- Every pull request review MUST verify compliance with this constitution.
- A plan MUST record each rule violation, the reason, and the rejected simpler alternative.
- A project maintainer MUST approve each recorded violation before implementation starts.
- Reviewers MUST reject a change that contains an unrecorded violation.

**Version**: 1.0.1 | **Ratified**: 2026-12-29 | **Last Amended**: 2026-12-31
