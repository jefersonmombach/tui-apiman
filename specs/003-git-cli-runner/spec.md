# Feature Specification: Git Wrapper and Headless CLI Runner

**Feature Branch**: `003-git-cli-runner`

**Created**: 2026-12-30

**Status**: Draft

**Input**: User description: "Specify the third feature for tui-apiman: the Git wrapper in apiman-core and the headless
apiman-cli binary. This feature adds system Git operations to apiman-core for future TUI workflows. It also creates the
apiman-cli binary crate as the workspace composition root."

## Overview

This feature has two parts. The first part is `GitClient` in `apiman-core`. It runs the system `git` program for future
TUI workflows. The second part is the `apiman-cli` crate, which produces the `apiman` binary. The `apiman run` command
runs OpenCollection requests in CI/CD pipelines without a terminal (TTY).

In this document, "feature 001" is the specification in `specs/001-core-engine-foundation`. "Feature 002" is the
specification in `specs/002-proto-http`. "Feature 4" is the future feature that creates `apiman-tui`.

### In Scope

- `GitClient` in `apiman-core` for status, diff, add, commit, push, and pull
- Git integration tests with temporary repositories and local bare remotes
- The `crates/apiman-cli` crate as a workspace member with the binary name `apiman`
- Cargo feature flags that register the enabled protocols into `ExecutorRegistry`
- The `apiman run` command for one request file, one folder, or one collection
- CLI flags for environments, variables, `.env` files, stop-on-failure, timeouts, and RAM limits
- CLI flags for custom CA files, mTLS, proxy use, insecure TLS, cookies, and redirect limits
- CLIG rules for stdout, stderr, colors, and the exit codes 0, 1, and 2
- Text, JSON, and JUnit XML reports with secret redaction, on stdout or in a file
- CLI text and errors from `I18nCatalog`, with English (`en`) as the fallback
- The small changes in `apiman-engine` and `apiman-proto-http` that the CLI flags need (FR-067, FR-084, and FR-098)

### Out of Scope

- The `apiman-tui` crate and TUI libraries such as `ratatui` and `crossterm`
- A `tui` Cargo feature, until Feature 4 creates `apiman-tui`
- GraphQL, gRPC, and WebSocket crates
- Interactive prompts, animated progress, and `$EDITOR` programs
- CLI subcommands for Git, because shell users run `git` directly
- `libgit2` and all other C Git libraries
- Installer scripts and release packages
- cURL import, OpenAPI import, tag filters, and CSV data runs

## Clarifications

### Session 2026-12-30

- Q: Which value applies when a request and a CLI flag both set a timeout or a redirect limit? → A: The lower value. The
  flag value applies fully only when the request and its defaults set no value.
- Q: What must a user do before a collection can read a process environment variable? → A: The user passes
  `--allow-env <NAME>` for each variable. The active environment must also declare the name with `secret: true`.
- Q: What does `GitClient` do when a pull finds a conflict? → A: It leaves the conflict in place and returns a conflict
  error. The status lists the conflicted files. The user resolves the conflict with other Git tools.
- Q: What is the result of a run whose target contains no requests? → A: The run fails with a translated error and exit
  code 1. `apiman` writes no report.
- Q: Which servers receive the certificate of `--client-cert`? → A: Every HTTPS server of the run that requests a client
  certificate. This includes the servers that a redirect selects.

## User Scenarios & Testing *(mandatory)*

The story numbers follow the user description. The priority shows the importance of each story.

### User Story 1 - Run Git Workflows Through the System Binary (Priority: P2)

As a user, I want native Git operations in `apiman-core` so that collections stay in sync with Git.

**Why this priority**: Git workflows are part of the MVP. The CLI runner does not need them, and the TUI does not exist
yet.

**Independent Test**: Run each operation on a temporary repository with a local bare remote. No CLI code is necessary.

**Acceptance Scenarios**:

1. **Given** a temporary Git repository, **When** `GitClient` runs status, **Then** it returns the staged, modified, and
   untracked paths.
2. **Given** a modified YAML file, **When** `GitClient` runs diff, **Then** it returns unified diff text.
3. **Given** modified paths, **When** `GitClient` runs add and commit, **Then** Git records one commit.
4. **Given** a local bare remote, **When** `GitClient` runs push and pull, **Then** the commits transfer correctly.
5. **Given** a missing `git` binary or a path outside a repository, **When** `GitClient` runs, **Then** it returns a
   structured `CoreError`.
6. **Given** two clones with changes to the same line, **When** `GitClient` runs pull, **Then** it returns a conflict
   `CoreError`. The next status lists the conflicted paths.

---

### User Story 2 - Build the CLI With Isolated Cargo Features (Priority: P1)

As a builder, I want feature flags in `apiman-cli` so that headless builds stay small.

**Why this priority**: All CLI stories need this crate. Hidden dependencies are hard to remove later.

**Independent Test**: Build each feature set. Examine the dependency list of each build.

**Acceptance Scenarios**:

1. **Given** a clean workspace, **When** a builder runs `cargo build --release --no-default-features --features http`,
   **Then** the build succeeds without TUI crates.
2. **Given** a clean workspace, **When** a builder runs `cargo build --no-default-features`, **Then** the build succeeds
   with zero protocol crates.
3. **Given** a build without protocols, **When** a user runs an HTTP collection, **Then** `apiman` shows a translated
   error. The exit code is 1.

---

### User Story 3 - Run Collections Headlessly in CI/CD (Priority: P1)

As a test engineer, I want an `apiman run` command so that pipelines execute E2E tests automatically.

**Why this priority**: This story supplies the primary function of the binary.

**Independent Test**: Run collections against a local mock server. Check the request order and the exit code.

**Acceptance Scenarios**:

1. **Given** a collection and a local mock server, **When** a pipeline runs `apiman run`, **Then** the server receives
   the requests in order.
2. **Given** a run in which all requests and assertions pass, **When** the run ends, **Then** the exit code is 0.
3. **Given** a run with a request, assertion, or setup failure, **When** the run ends, **Then** the exit code is 1.
4. **Given** invalid arguments or unknown flags, **When** `apiman` starts, **Then** the exit code is 2. The server
   receives no request.
5. **Given** a folder or one request file in a collection, **When** a pipeline runs it, **Then** the collection
   defaults and folder defaults apply.
6. **Given** a CI secret in an environment variable, **When** the user permits its name, **Then** the request uses the
   value. Each report masks the value.

---

### User Story 4 - Follow CLIG Streams and Color Rules (Priority: P2)

As an automation engineer, I want clean streams so that scripts parse reports safely.

**Why this priority**: Scripts need clean reports. The exit code already gives a basic result without this story.

**Independent Test**: Run each report format with separate files for stdout and stderr. Parse stdout and search both
files for ANSI codes.

**Acceptance Scenarios**:

1. **Given** `--reporter json`, **When** the run ends, **Then** stdout contains only valid JSON. Progress goes only to
   stderr.
2. **Given** `--reporter junit`, **When** the run ends, **Then** stdout contains only valid JUnit XML. Progress goes
   only to stderr.
3. **Given** `NO_COLOR=1`, `TERM=dumb`, `--no-color`, or a stream without a TTY, **When** `apiman` runs, **Then** the
   output contains zero ANSI codes.
4. **Given** `--output` with a valid path, **When** the run ends, **Then** the file contains the complete report. Stdout
   is empty.

---

### User Story 5 - Configure TLS, Proxy, and Secrets From CLI Flags (Priority: P2)

As an enterprise engineer, I want network and secret flags so that tests work behind internal gateways.

**Why this priority**: Company networks block runs without these flags. Public targets work without them.

**Independent Test**: Use a local HTTPS server, a local mTLS server, and a local proxy with test certificates.

**Acceptance Scenarios**:

1. **Given** `--cacert` with a test CA, **When** `apiman` calls a local HTTPS server, **Then** the run passes.
2. **Given** `--client-cert` and `--client-key`, **When** `apiman` calls a local mTLS server, **Then** the run passes.
3. **Given** proxy variables and `--no-proxy`, **When** `apiman` runs, **Then** it connects directly to the server.
4. **Given** `--reporter-skip-all-headers`, **When** the run ends, **Then** the JSON and JUnit XML reports omit every
   header.
5. **Given** a server with an untrusted certificate and no `--insecure` flag, **When** `apiman` runs, **Then** the
   request fails. The exit code is 1.

### Edge Cases

Git:

- **Target directory outside a Git repository**: `GitClient` returns a structured `CoreError` without a panic.
- **No `git` binary in `PATH`**: `GitClient` returns a git-not-found `CoreError`.
- **File name with a leading dash such as `-bad.yml`**: `GitClient` passes `--` before the path. Git uses it as a file.
- **File name with spaces or UTF-8 characters**: The `-z` status format gives the exact path.
- **File name with Git pattern characters such as `[a].yml` or `*.yml`**: `GitClient` selects only the file with that
  exact name.
- **Add of a file whose deletion is staged, but that still exists as an untracked file**: `GitClient` adds the file.
- **Add with the old path of a staged rename**: `GitClient` skips the old path and adds the other paths.
- **Commit with an empty message**: `GitClient` returns a structured `CoreError` and records no commit.
- **Commit with nothing staged**: `GitClient` returns a structured `CoreError` with a different i18n key.
- **Push or pull that needs a password**: `GIT_TERMINAL_PROMPT=0` makes Git fail immediately.
- **SSH program that waits for a passphrase**: The subprocess timeout stops the command. This rule also
  applies when the terminal suspended the process.
- **Repository without a commit**: Status returns the branch name. Diff returns the staged content.
- **Detached `HEAD`**: Status returns no branch name and no error.
- **Branch without an upstream**: Push and pull return a structured `CoreError`.
- **Commit with conflicted files**: `GitClient` returns a structured `CoreError` and records no commit.
- **Pull over local changes that Git refuses**: `GitClient` returns a structured `CoreError`. The local changes stay
  intact.
- **User Git configuration with colors or an external diff tool**: Diff still returns plain unified diff text.
- **`apiman` inside a Git hook with `GIT_DIR` set**: `GitClient` uses the repository of the target path.

CLI input:

- **`--var` without an equals sign**: `apiman` writes a translated error to stderr. The exit code is 2.
- **`--var` with an equals sign in the value**: The first equals sign separates the key from the value.
- **Collection path that does not exist**: `apiman` writes a translated error to stderr. The exit code is 1.
- **Folder or collection with zero requests**: `apiman` writes a translated error to stderr and no report. The exit code
  is 1.
- **No target path after `run`**: `apiman` writes a translated error to stderr. The exit code is 2.
- **Build without protocols and an HTTP request file**: `apiman` ends without a panic. The exit code is 1.
- **Failure in step 1 with `--stop-on-failure`**: Step 2 does not run. The exit code is 1.
- **`--allow-env` with a name that the active environment does not declare**: The collection cannot read the variable.
- **`--allow-env` with a name that has no value**: The `.env` value applies. Without a `.env` value, the step fails with
  an undefined-variable error.
- **`--client-cert` and a redirect to another HTTPS server**: The second server also receives the certificate if it
  requests one.
- **`--timeout` above the timeout of a request**: The request timeout applies.
- **`--max-redirects` and a request with `followRedirects: false`**: The request follows no redirects.
- **Interrupt signal during a run**: `apiman` stops the active request and writes a partial report. The exit code is 1.

CLI output:

- **`NO_COLOR` with an empty value**: `apiman` ignores the variable. The other color rules still apply.
- **`NO_COLOR` with the value `1` or `true`**: `apiman` writes zero ANSI color codes.
- **Stdout in a file with `--reporter json`**: The file contains only valid JSON and zero progress lines.
- **`--quiet` together with `--insecure`**: `apiman` hides progress and all other warnings. It still writes the warning
  about the TLS check.
- **`--output` in a directory that does not exist**: `apiman` writes a translated error to stderr. The exit code is 1,
  and no request runs.
- **`--output` with a device such as `/dev/null`**: `apiman` returns a translated error and does not replace the device.
- **Closed stdout pipe**: `apiman` ends without a panic. The exit code is 1.
- **ANSI screen codes in a server response**: The text report shows the escaped form of these bytes.
- **Locale without a catalog**: `apiman` uses English text and writes a warning to stderr.

## Requirements *(mandatory)*

### Functional Requirements

FR-001 to FR-066 keep the numbers of the user description.

#### Workspace, Binary Name, and Feature Flags

- **FR-001**: The root `Cargo.toml` file MUST include `crates/apiman-cli` as a workspace member.
- **FR-002**: The binary name MUST be `apiman`. All future release presets share this name.
- **FR-003**: `apiman-cli` MUST define the Cargo features `default = ["http"]` and `http = ["dep:apiman-proto-http"]`.
- **FR-004**: `apiman-cli` MUST register `HttpExecutor` and `HttpUiDescriptor` into `ExecutorRegistry` only when the
  `http` feature is on.
- **FR-005**: `apiman-cli` MUST compile without warnings with these flag sets:
  - `--no-default-features`
  - `--no-default-features --features http`
- **FR-006**: The dependencies of `apiman-cli` and `apiman-core` MUST NOT contain TUI crates or C libraries. The
  cryptography provider of `rustls` is the only exception (FR-002 of feature 002).
- **FR-007**: All repository files, comments, and developer logs MUST be in English.
- **FR-008**: All workspace crates MUST pass `cargo fmt --all --check` and
  `cargo clippy --workspace --all-targets -- -D warnings`. `apiman-cli` MUST also pass `cargo clippy` for each feature
  set of FR-005.

#### System Git Wrapper

- **FR-009**: `apiman-core` MUST supply a `GitClient` service that uses `std::process::Command`.
- **FR-010**: The `Cargo.toml` files MUST NOT contain `libgit2` or other C Git bindings.
- **FR-011**: `GitClient` MUST verify that the target path is in a Git repository before it runs a repository command.
- **FR-012**: `GitClient` MUST support status, diff, add, commit, push, and pull.
- **FR-013**: `GitClient` MUST read the output of `git status --porcelain=v1 -z`. It MUST keep spaces and Unicode
  characters in file names.
- **FR-014**: The status operation MUST return a `GitStatus` value with these items:
  - Branch name
  - Staged files
  - Unstaged files
  - Untracked files
- **FR-015**: The diff operation MUST return unified diff text for all changes or for the selected paths.
- **FR-016**: `GitClient` MUST pass file paths from the caller after the `--` separator. This rule prevents option
  injection.
- **FR-017**: `GitClient` MUST pass each argument through `Command::arg`. It MUST NOT start a shell.
- **FR-018**: `GitClient` MUST set `GIT_TERMINAL_PROMPT=0` for each subprocess.
- **FR-019**: `GitClient` MUST use the SSH, GPG, and credential helper configuration of the host environment.
- **FR-020**: `GitClient` MUST enforce a configurable timeout on each subprocess.
- **FR-021**: `GitClient` MUST map each of these failures to a `CoreError`:
  - Missing `git` binary
  - Path outside a repository
  - Timeout
  - Merge conflict
  - Other non-zero exit codes
- **FR-022**: Each Git `CoreError` MUST have an i18n key. The key MUST identify the failure type.
- **FR-023**: `GitClient` MUST escape ANSI sequences and control characters in Git stderr text before it returns an
  error.
- **FR-024**: `GitClient` MUST NOT write to stdout or stderr.

#### CLI Structure and Run Command

- **FR-025**: `apiman-cli` MUST use a small Rust argument parser without unnecessary runtime dependencies.
- **FR-026**: `apiman` MUST supply `--help`, `--version`, and the `run` subcommand.
- **FR-027**: In a headless build, `apiman` without a subcommand MUST print the usage help. The exit code MUST be 0.
- **FR-028**: `apiman run` MUST accept one target path. The target is a collection directory, a folder, or a YAML
  request file.
- **FR-029**: `apiman-cli` MUST use `apiman-engine` for request runs, variable captures, assertions, and reports.
- **FR-030**: `apiman-cli` MUST NOT duplicate the run logic or the assertion logic of `apiman-engine`.
- **FR-031**: `apiman` MUST operate without a TTY and without prompts.
- **FR-032**: `--env <name-or-path>` MUST select the OpenCollection environment of the run.
- **FR-033**: `--var KEY=VALUE` MUST override one runtime variable. Users MUST be able to repeat the flag.
- **FR-034**: `--env-file <path>` MUST load a local `.env` file in addition to the default `.env` file of the
  collection.
- **FR-035**: `--stop-on-failure` MUST stop the run after the first failed request, assertion, or capture.
- **FR-036**: `--timeout <ms>` MUST set the default request timeout in milliseconds. FR-079 defines the priority.
- **FR-037**: `--max-redirects <count>` MUST set the redirect limit of the run. FR-079 defines the priority.
- **FR-038**: `--max-ram-bytes <bytes>` MUST set the RAM limit of `ResponseBody`. A larger body goes to disk.

#### Network, TLS, Proxy, and Security Flags

- **FR-039**: `--cacert <path>` MUST load a custom CA file in PEM format.
- **FR-040**: `--ignore-default-trust-store` MUST turn off the default trust store when the user also supplies
  `--cacert`.
- **FR-041**: `apiman` MUST reject `--ignore-default-trust-store` without `--cacert`. The exit code MUST be 2.
- **FR-042**: `--client-cert <path>` and `--client-key <path>` MUST supply the PEM files for mTLS authentication.
- **FR-043**: `apiman` MUST reject `--client-cert` or `--client-key` when the other flag is absent. The exit code MUST
  be 2.
- **FR-044**: `--no-proxy` MUST make the run ignore the system proxy variables.
- **FR-045**: `--insecure` MUST turn off TLS certificate verification for the run.
- **FR-046**: `apiman` MUST verify TLS certificates when `--insecure` is absent.
- **FR-047**: `--disable-cookies` MUST turn off the cookie jar for the run.
- **FR-048**: `--reporter-skip-all-headers` MUST omit all headers from each report. FR-098 defines the details.
- **FR-049**: `apiman` MUST redact sensitive headers and secret variables in progress text, errors, and reports by
  default.
- **FR-050**: `apiman` MUST escape ANSI sequences in YAML names and response values before it prints them.

#### Output, Colors, Exit Codes, and i18n

- **FR-051**: `--reporter` MUST accept the values `text`, `json`, and `junit`. The default MUST be `text`.
- **FR-052**: `--output <path>` MUST write the report to a file atomically.
- **FR-053**: When `--output` is absent, `apiman` MUST write the report to stdout. During `apiman run`, stdout MUST
  contain only the report.
- **FR-054**: `apiman` MUST write progress, warnings, and errors only to stderr.
- **FR-055**: `--quiet` MUST hide progress and warnings on stderr. It MUST NOT hide errors. It MUST NOT hide the
  warning of FR-093.
- **FR-056**: `--no-color` MUST turn off ANSI colors on stdout and stderr.
- **FR-057**: `apiman` MUST NOT write ANSI colors to a stream without a TTY. The same rule applies when `TERM` is
  `dumb`.
- **FR-058**: `apiman` MUST NOT write ANSI colors when `NO_COLOR` is set and not empty.
- **FR-059**: JSON reports and JUnit XML reports MUST NOT contain ANSI codes or terminal control codes.
- **FR-060**: The exit code MUST be 0 when all requests, assertions, and captures pass.
- **FR-061**: The exit code MUST be 1 when a request, assertion, capture, file load, or runtime step fails.
- **FR-062**: The exit code MUST be 2 when a CLI argument or flag has a syntax error or a validation error.
- **FR-063**: `--locale <code>` and `APIMAN_LOCALE` MUST select the locale. English (`en`) MUST be the fallback.
- **FR-064**: `apiman` MUST load all status labels, summary labels, help text, and error text from `I18nCatalog`.
- **FR-065**: Tests MUST verify that every CLI key and every Git key exists in the English catalog.
- **FR-066**: `apiman` MUST NOT collect or send telemetry data. It MUST NOT need network access, except for the requests
  of the run.

#### Added Requirements

These requirements were not in the user description. They close gaps between the description, the constitution, and
features 001 and 002.

Engine and workspace:

- **FR-067**: `RunOptions` MUST have new fields for these values. The default of each field MUST keep the current engine
  behavior:
  - Redirect limit and proxy toggle
  - Client certificate of the caller
  - Environment file path and additional `.env` file path
- **FR-068**: This feature MUST NOT change the signatures of `ProtocolExecutor` and `ProtocolUiDescriptor`.
- **FR-069**: The workspace MUST set `default-members` to only `apiman-cli`. The quality commands MUST thus use
  `--workspace`.

Run target:

- **FR-070**: `apiman` MUST find the collection root of the target. It MUST use the nearest directory with an
  `opencollection.yml` file. The search MUST start at the target and go up through its parent directories.
- **FR-071**: If the search finds no `opencollection.yml` file, a target directory MUST be the collection root. For a
  target file, its parent directory MUST be the collection root.
- **FR-072**: A target file that is not a request file MUST cause a translated error and exit code 1. Examples are
  `folder.yml` and environment files.
- **FR-073**: A target with zero requests MUST cause a translated error and exit code 1. `apiman` MUST NOT write a
  report for this target. This rule prevents a false success for an incorrect path.

Environments and variables:

- **FR-074**: `--env` MUST use its value as a path when the value contains a path separator or ends with `.yml`. It MUST
  use all other values as an environment name of the collection.
- **FR-075**: `--var` MUST split its value at the first equals sign. An empty key MUST cause exit code 2. An empty value
  is valid. If a key occurs again, the last value MUST apply.
- **FR-076**: A value from `--env-file` MUST replace a value with the same name from the other `.env` file. All other
  priority and redaction rules of `.env` values stay unchanged (FR-029 and FR-052 of feature 001).
- **FR-077**: `--allow-env <NAME>` MUST permit the run to read one process environment variable. Users MUST be able to
  repeat the flag. These rules apply:
  - The flag accepts only one exact name. It does not accept patterns such as `API_*`.
  - The active environment must also declare the name with `secret: true` (FR-093 of feature 001).
  - Without the flag, the run reads no process environment variable for a collection.
- **FR-078**: `--timeout` MUST accept only integers of 1 or more. `--max-redirects` and `--max-ram-bytes` MUST accept
  only integers of 0 or more. Other values MUST cause exit code 2.
- **FR-079**: If a request or its defaults set a timeout or a redirect limit, the lower value MUST apply. If they set no
  value, the flag value MUST apply.

Files from flags:

- **FR-080**: A relative path in a CLI flag MUST start at the current working directory.
- **FR-081**: `apiman` MUST check each file of a CLI flag before the first request. A missing or unreadable file MUST
  cause a translated error and exit code 1.
- **FR-082**: A CLI flag MUST permit its file only for the purpose of that flag. A request MUST NOT be able to upload a
  client key from outside the collection.
- **FR-083**: The certificate of `--client-cert` MUST apply to every HTTPS server of the run. When the user passes this
  flag, the certificates of the environment and the collection MUST NOT apply.
- **FR-084**: `HttpExecutor` MUST also use the certificate of `--client-cert` after a redirect to another HTTPS server.
  Without the flag, the `domain` rule stays unchanged (FR-078 of feature 002).

Reports and streams:

- **FR-085**: The text report MUST contain these items:
  - The status, name, and path of each step
  - The status code and elapsed time of each response
  - Each failed assertion, failed capture, and request error
  - The total counts and the elapsed time of the run
- **FR-086**: `apiman` MUST write the report also when steps fail. If a run cannot start, `apiman` MUST write only an
  error to stderr. Stdout MUST stay empty.
- **FR-087**: Each progress message MUST be a complete line. `apiman` MUST NOT write animations or cursor codes.
- **FR-088**: `apiman` MUST make the color decision for stdout and stderr separately. A file from `--output` MUST NOT
  contain ANSI codes.
- **FR-089**: `apiman` MUST check the `--output` path before the first request. A missing parent directory or a target
  that is not a regular file MUST cause exit code 1.
- **FR-090**: If the write to `--output` fails, an existing file MUST stay intact. The exit code MUST be 1.
- **FR-091**: A closed stdout pipe MUST NOT cause a panic. The exit code MUST be 1 when `apiman` cannot write the full
  report.

Safety:

- **FR-092**: An error about a CLI argument MUST show the flag name. It MUST NOT show the value of `--var`, because the
  value can be a secret.
- **FR-093**: `apiman` MUST write a warning to stderr when the user passes `--insecure`. This rule also applies with
  `--quiet`, because the run has no protection against a false server.
- **FR-094**: After the first interrupt signal, `apiman` MUST cancel the run and write the partial report. The exit code
  MUST be 1. On Unix, the same rule applies to the termination signal.
- **FR-095**: After a second interrupt signal, `apiman` MUST stop immediately. The exit code MUST be 130. On Unix, the
  same rule applies to the termination signal.

Localization and headers:

- **FR-096**: `--locale` MUST have priority over `APIMAN_LOCALE`. A locale without a catalog MUST give English text and
  a warning on stderr. It MUST NOT change the exit code.
- **FR-097**: The usage help of a headless build MUST tell the user that the build has no terminal interface.
- **FR-098**: With `--reporter-skip-all-headers`, each report MUST omit all response headers. For an assertion on a
  header, the report MUST also mask the expected value and the actual value. The assertion expression MUST stay visible.

Git paths and data:

- **FR-099**: `GitClient` MUST use each path from the caller as a literal path. It MUST turn off Git path patterns.
- **FR-100**: `GitStatus` paths MUST be relative to the repository root. Callers MUST be able to pass these paths to
  diff and add without a change.
- **FR-101**: `GitStatus` MUST also list the conflicted files. For a renamed file, it MUST contain the old path and the
  new path.
- **FR-102**: The diff operation MUST compare tracked files with the last commit. It MUST include staged and unstaged
  changes. It MUST NOT include untracked files.
- **FR-103**: Diff text MUST NOT contain color codes. `GitClient` MUST NOT start an external diff tool.
- **FR-104**: The commit operation MUST record only the staged changes. It MUST return different `CoreError` keys for an
  empty message and for an empty stage.
- **FR-105**: Push and pull MUST use the configured upstream of the current branch. Push MUST NOT use force.
- **FR-106**: After a conflict, the pull operation MUST leave the repository in the state that Git made. It MUST NOT
  undo the pull. It MUST return the conflict `CoreError`, and the status MUST list the conflicted files.

Git processes:

- **FR-107**: `GitClient` MUST close the standard input of each subprocess. It MUST NOT let Git start an editor.
- **FR-108**: After a timeout, `GitClient` MUST stop the `git` process and its child processes. An example is `ssh`. It
  MUST also stop suspended processes. On Unix, the rule does not apply to a process that leaves the process group.
- **FR-109**: `GitClient` MUST read stdout and stderr at the same time. A large output MUST NOT block the subprocess.
- **FR-110**: `GitClient` MUST limit the output bytes that it keeps in RAM. It MUST return a structured `CoreError`
  above the limit.
- **FR-111**: `GitClient` MUST ignore inherited variables that select a different repository, such as `GIT_DIR` and
  `GIT_WORK_TREE`.
- **FR-112**: The failure type MUST NOT depend on the language of the user environment.
- **FR-113**: `GitClient` MUST mask user names, passwords, and tokens of remote URLs in error text.

### Key Entities

- **GitClient**: The service that runs the system `git` program for one target path. It has a timeout and an output
  limit.
- **GitStatus**: The state of one repository. It contains the branch name and the staged, unstaged, untracked, and
  conflicted files.
- **Git error key**: The i18n key that identifies one type of Git failure.
- **Run command**: The validated arguments of one `apiman run` call. It becomes one run target and one set of
  `RunOptions`.
- **Run target**: The collection, folder, or request file that the user selects. It always has a collection root.
- **Reporter**: The output format of the report. The values are `text`, `json`, and `junit`.
- **Color decision**: The result of the color rules for one stream. It is on or off.
- **Exit code**: The process result for scripts. The values are 0, 1, and 2. Only a second signal gives the value 130.

## Success Criteria *(mandatory)*

### Measurable Outcomes

SC-001 to SC-012 keep the numbers of the user description.

- **SC-001**: `cargo fmt --all --check` passes with zero changes needed.
- **SC-002**: `cargo clippy --workspace --all-targets -- -D warnings` passes with zero warnings. The same check of
  `apiman-cli` also passes for each isolated feature set.
- **SC-003**: `cargo build --no-default-features` and `cargo build --no-default-features --features http` both succeed
  from the repository root.
- **SC-004**: `cargo tree -p apiman-cli --no-default-features --features http` shows zero TUI, OpenSSL, and `libgit2`
  crates. The `openssl-probe` crate is permitted, because it contains no OpenSSL code.
- **SC-005**: Git integration tests pass for status, diff, add, commit, push, and pull with local bare remotes.
- **SC-006**: CLI integration tests run multi-step collections against a local mock server. They verify the exit codes
  0, 1, and 2.
- **SC-007**: CLI tests verify separate stdout and stderr content for the text, JSON, and JUnit XML reporters.
- **SC-008**: CLI tests find zero ANSI codes with `--no-color`, `TERM=dumb`, `NO_COLOR=1`, and piped streams. On Unix,
  the tests of the first three items use a pseudo-terminal. A control test without these items finds ANSI codes.
- **SC-009**: CLI tests with local servers verify these flags:
  - `--cacert`, `--client-cert`, and `--client-key`
  - `--no-proxy`, `--insecure`, and `--disable-cookies`
- **SC-010**: CLI tests verify secret redaction and `--reporter-skip-all-headers` in the text, JSON, and JUnit XML
  reports.
- **SC-011**: CLI tests verify that `--output` creates a complete file. After a failed write, the old file is unchanged.
- **SC-012**: Automated tests verify that all Git keys and CLI keys exist in the English (`en`) catalog.
- **SC-013**: Automated tests prove that a collection cannot read the file of `--client-key` as an upload.
- **SC-014**: Automated tests prove that a process environment variable stays unreadable without `--allow-env`.
- **SC-015**: Automated tests prove that a `git` command above its timeout ends. No child process stays active.
- **SC-016**: Automated tests prove correct Git results for file names with spaces, Unicode characters, a leading dash,
  and pattern characters.
- **SC-017**: An automated test sends an interrupt signal during a run. It finds a valid partial report and exit code 1.
- **SC-018**: `cargo test --workspace` passes with zero failed tests and zero internet access.

## Assumptions

Contracts from features 001 and 002:

- `apiman-engine` has no fields for the redirect limit, the proxy toggle, the client certificate, or the file paths of
  `--env` and `--env-file`. FR-029 prevents a workaround in the CLI. For this reason, FR-067 extends `RunOptions`.
- Feature 001 applies the lower value when the run and the request both set a timeout. FR-079 keeps this rule and also
  uses it for redirects. A request with `followRedirects: false` thus never follows redirects.
- Captured values keep their priority over `--var` values (FR-029 of feature 001).
- `apiman-engine` supplies the JSON and JUnit XML text. `apiman-cli` formats only the text report from `RunReport`.
- A step with an unregistered protocol gives a report with an error step. The exit code is 1.
- One `apiman run` call uses one `HttpExecutor`. Two calls thus never share cookies.
- Request files can use upload files only from the collection directory. This feature adds no flag for other upload
  paths.
- An environment file from `--env` can be outside the collection. The paths inside that file still start at the
  collection root and obey FR-088 of feature 001.

CLI:

- The constitution requires secret values from process environment variables. The user description has no flag for this
  function. FR-077 adds `--allow-env`, because a hostile collection must not select the names.
- `--var` values are visible in the process list of the computer. The usage help recommends `--allow-env` or
  `--env-file` for secrets.
- With `--client-cert`, any server can redirect the run to a server that then sees the certificate. The private key
  never leaves the computer. A user who needs a host limit uses the environment certificates with their `domain` field.
- File warnings, such as an unknown field, do not change the exit code.
- This feature supplies only the English catalog. Tests use a small secondary catalog to prove the fallback.
- The constitution requires a clear message when a build has no TUI support. FR-097 puts this message in the usage help,
  because FR-027 requires exit code 0.
- Exit codes 0, 1, and 2 apply to each normal end. An immediate stop after a second signal gives exit code 130. Shells
  use this value for a process that an interrupt signal stopped. The plan records this exception to the constitution.
- The constitution permits structured reports only on stdout. `--output` writes the report to a file, because the user
  asks for that file. The plan records this exception to the constitution.

Git:

- `GitClient` is a blocking service, because `apiman-core` has no async runtime. Feature 4 calls it outside the render
  loop.
- The default timeout is 120 seconds, because hooks and remote transfers can be slow. The default output limit is 32
  MiB.
- `GitClient` runs the Git hooks and the merge strategy of the user. It does not change the Git configuration.
- `GitClient` has no operation that undoes a pull. A later feature can add one.
- Diff text is untrusted data. The future TUI must escape it before terminal rendering.
- The tests of the timeout run only on Unix. A manual test on Windows must pass before the first Windows release.
- `GIT_TERMINAL_PROMPT=0` stops only the prompts of Git. The timeout stops other programs that wait for input.

Tests:

- The tests need the system `git` program. They use a separate Git configuration and do not read the configuration of
  the user.
- The tests bind only to the loopback interface and create their certificates locally.
- This feature does not create CI workflow files.
