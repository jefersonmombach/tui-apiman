# Research: Git Wrapper and Headless CLI Runner

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-30

This document records each technical decision, the reason, and the rejected alternatives. No clarification stays
open.

## Evidence

Throwaway prototypes tested Git 2.98 and Rust 1.101 on Linux. The repository does not contain the prototypes.

| Check | Result |
|-------|--------|
| Git translates its error text to the language of the user. | Yes, also the conflict text |
| `git pull` creates a conflict for diverged branches without a pull setting. | **No**. It refuses with exit code 128. |
| `git pull --no-rebase` creates the conflict. | Yes, with exit code 1 and the status code `UU` |
| `git add` accepts a path whose deletion is already staged. | **No**. It fails with exit code 128. |
| `git add` accepts a path whose deletion is not staged. | Yes |
| `git add` accepts the old path of a staged rename. | **No**. It fails with exit code 128, also when the list contains the new path. |
| After `git rm --cached`, the status lists the file as deleted and as untracked. | Yes. `git add` accepts this path. |
| `git add` accepts a removed file that `.gitignore` now excludes. | **No**. It fails with exit code 1. The status does not list the file as untracked. |
| `--literal-pathspecs` works when `GIT_ICASE_PATHSPECS` is set. | **No**. Git fails with exit code 128. |
| `--literal-pathspecs` also changes the environment of a Git hook. | Yes |
| A merge commit can have an empty stage. | Yes, when the user keeps the local version |
| A diff against the empty tree works before the first commit. | Yes, with staged and unstaged changes |
| Git error text can contain URL passwords and URL query text. | Yes |
| `SIGKILL` during a commit leaves `.git/index.lock`. | **Yes**. The next Git command then fails. |
| `SIGTERM` to the process group removes the lock and stops the child process. | Yes |
| `SIGTERM` stops a suspended process group. | **No**. The signal waits until `SIGCONT` continues the group. |
| The errors of `lexopt` contain the value of a flag. | **Yes** |
| Feature flags work at the root of a virtual workspace, also with `--workspace`. | Yes |

The prototypes did not test macOS, Windows, or other Git versions.

## R1. Git process

- **Decision**: Start `git` with `std::process::Command`. Read each output stream in its own thread. The calling thread
  waits for both streams until the deadline.
- **Rationale**: `apiman-core` has no async runtime. Two threads prevent a full pipe (FR-109).
- **Rules**:
  - Standard input is the null device (FR-107).
  - After `git` ends, the client waits at most 1 second for the end of the streams. A background process of the user can
    keep a stream open.
  - Above the output limit, the client discards more bytes. It lets `git` finish, and then it returns the error. A
    forced stop could damage a pull (FR-110).
- **Alternatives considered**: `tokio::process` breaks the crate boundary of `apiman-core`.

## R2. Stop after a timeout

- **Decision**: On Unix, start `git` in its own process group. After the timeout, send `SIGTERM` and then `SIGCONT` to
  the group. Send `SIGKILL` to the group after 2 more seconds. Use `rustix` for the signals.
- **Rationale**: The prototype proved that `SIGKILL` alone leaves a lock file. The group also contains `ssh` (FR-108).
  `rustix` is a safe pure-Rust interface, and `tempfile` already uses it. The workspace denies `unsafe` code.
- **Suspended processes**: The terminal suspends a background group when a process in it, such as `ssh`, asks for a
  passphrase. A suspended process does not react to `SIGTERM`. `SIGCONT` lets it do its cleanup.
- **Windows**: Run `taskkill /T /F` from the system directory. No prototype tested this step.
- **Limit**: A process that starts its own session leaves the group. The client cannot stop it.
- **Alternatives considered**:
  - Job objects on Windows are stronger, but they need `unsafe` code or a large dependency.
  - `Child::kill` stops only `git`, not its child processes.

## R3. Git environment

- **Decision**: Set `GIT_TERMINAL_PROMPT=0`, `GIT_EDITOR=:`, and `GIT_SEQUENCE_EDITOR=:`. Keep all other variables, but
  remove these variables:
  - Repository selection: `GIT_DIR`, `GIT_WORK_TREE`, `GIT_IMPLICIT_WORK_TREE`, `GIT_COMMON_DIR`, `GIT_INDEX_FILE`,
    `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_NAMESPACE`, `GIT_PREFIX`, `GIT_SHALLOW_FILE`,
    `GIT_GRAFT_FILE`, and `GIT_REPLACE_REF_BASE`
  - Path patterns: `GIT_GLOB_PATHSPECS`, `GIT_NOGLOB_PATHSPECS`, and `GIT_ICASE_PATHSPECS`
- **Rationale**: These rules obey FR-018, FR-107, and FR-111. The host variables for SSH, GPG, and credentials stay
  (FR-019). `GIT_CONFIG_COUNT` also stays, because CI systems use it for host configuration.
- **Alternatives considered**: An empty environment breaks SSH agents and credential helpers.

## R4. Failure types without translated text

- **Decision**: Find the failure type from exit codes and repository state. Read Git text only for the repository check.
  That one command runs with `LC_ALL=C`.
- **Rationale**: The prototype got Portuguese error text. The repository check runs no hooks, so `LC_ALL=C` has no side
  effect there. In a commit, `LC_ALL=C` would change the environment of the user hooks (FR-019, FR-112).
- **Rules**:

| Failure | Detection |
|---------|-----------|
| Missing program | The start of the process gives "not found", and the target directory exists. |
| Outside a repository | `rev-parse --show-toplevel` fails with "not a git repository". |
| Conflict | The command fails, and the next status lists conflicted files. |
| Empty message | The trimmed message is empty. No process starts. |
| Empty stage | The status has no staged file, and `MERGE_HEAD` does not exist. |
| No upstream | The branch has no `remote` value or no `merge` value. |
| Detached `HEAD` | The status has no branch name. |
| Other failure | The exit code is not 0. The error contains the masked Git text. |

- **Alternatives considered**: `LC_ALL=C` for each command is simpler, but it changes the hooks of the user.

## R5. Git commands

- **Decision**: Run each command at the repository root. The paths of the status thus work without a change (FR-100).
  [git-api.md](./contracts/git-api.md#commands) lists the arguments.
- **Status**: Use `--untracked-files=all`, so each untracked path is a file. Use `--no-optional-locks`, so a status does
  not block a different Git command.
- **Diff**: Compare with `HEAD`. Before the first commit, compare with the empty tree. `git hash-object` supplies its
  identifier, so SHA-256 repositories also work. The result contains the staged content and later changes.
- **Add**: Use `--literal-pathspecs add -A --`. An empty path list does nothing, because `git add -A --` would add all
  files. Before the add, remove each path that meets both of these conditions. The prototype proved that Git rejects
  such a path (FR-100).
  - Its deletion is already staged. This includes the old path of a staged rename.
  - The status lists no untracked file at this path or below it. Otherwise, the add would silently ignore a new file.
- **Push**: Read the upstream from the branch configuration. Push `HEAD` to exactly that remote branch. A push without
  arguments obeys `push.default`, which can select a different branch (FR-105).
- **Pull**: Use `pull --no-edit`. Add `--no-rebase` only when the user has no `pull.rebase`, `pull.ff`, or
  `branch.<name>.rebase` value.
- **Reason for `--no-rebase`**: Without a setting, Git refuses to pull diverged branches. Acceptance scenario 6 of User
  Story 1 needs the merge. A user setting always has priority.
- **Alternatives considered**: `--pathspec-from-file` needs standard input, and FR-107 closes it.

## R6. Masks for Git error text

- **Decision**: In each URL, mask all text between `://` and the last `@` of that URL. Mask the query text. In the form
  `user@host:path`, mask the user name. Then escape the control characters, but keep newlines.
- **Rationale**: Git printed `user:p/w@host` in the prototype. A strict URL parser would not find this password. The
  rule can mask too much text, but it does not show a secret (FR-023, FR-113).
- **Alternatives considered**: The `url` crate rejects the damaged URL, and it is a new dependency of `apiman-core`.

## R7. Argument parser

- **Decision**: Use `lexopt` 0.3. One static table defines each flag, its value name, and its help key.
- **Rationale**: `lexopt` has no dependencies. It gives tokens and creates no help text. All text can thus come from
  `I18nCatalog` (FR-025, FR-064).
- **Rules**:
  - `apiman` never prints a `lexopt` error, because it can contain a secret (FR-092). It creates its own error with the
    flag name.
  - An unexpected argument gives an error without the text of the argument.
  - A short first pass finds only `--locale`. An argument error thus uses the correct language.
- **Alternatives considered**:
  - `clap` creates English help and error text, and it is much larger.
  - `pico-args` finds unknown flags only at the end.
  - A parser without a dependency repeats the `--flag=value` and non-UTF-8 rules.

## R8. Runtime and signals

- **Decision**: Run the engine on a Tokio runtime with one thread. A second thread waits for signals. The first signal
  calls `CancelToken::cancel`. The second signal ends the process with exit code 130.
- **Rationale**: The engine runs requests in sequence, so one thread is sufficient. The separate thread also works when
  the main thread waits for a blocked stdout pipe (FR-094, FR-095).
- **Rules**:
  - The signal thread starts before the collection scan.
  - After the run, a cancelled token gives exit code 1, also when all steps passed.
  - The runtime uses `shutdown_background`. A DNS lookup that hangs thus cannot delay the end.
- **Alternatives considered**: A signal task on the runtime thread cannot run while that thread is blocked.

## R9. Run target

- **Decision**: `apiman-cli` finds the root and scans the collection. It finds the item with an equal path in the index.
- **Rationale**: The scan already excludes `folder.yml`, `opencollection.yml`, and environment files. FR-072 thus needs
  no second rule set.
- **Rules**:
  - Resolve the links of the parent directory, but not of the target file. The index contains the path of the link.
  - If the scan found an error in the target file, the run cannot start. `apiman` shows that error.
  - The engine supplies the step count. A report with zero steps gives the error of FR-073.
- **Alternatives considered**: A count in the CLI repeats the step rules of the engine (FR-030).

## R10. New run options

- **Decision**: Extend `RunOptions` and `TlsOptions`. [engine-changes.md](./contracts/engine-changes.md) defines each
  field.
- **Redirect limit**: `RequestOptions::max_redirects` has the default value 5, so it does not show if a file set the
  limit. The function that applies the defaults knows this fact. It selects the lower value there (FR-079).
- **Proxy**: The run uses the system proxy only when the collection and the caller both permit it.
- **Environment file**: The engine reads the caller file directly. It does not add the path to `PathAccess`, because a
  link in the collection could then use that permission (FR-082).
- **Alternatives considered**: `Option<u32>` in `RequestOptions` changes the writer, the HTTP crate, and many tests.

## R11. Client certificate of the caller

- **Decision**: Add `caller_certificate` to `RequestOptions`. When it is set, `HttpExecutor` uses it for each HTTPS
  host. The engine then removes the certificates of the environment and the collection.
- **Rationale**: This field needs no `domain` and no path permission. `with_permitted_paths` would also permit an upload
  of the private key (FR-082). The executor selects the certificate for each redirect step, so FR-084 needs no more
  code.
- **Security**: No collection field can set the value. The resolver does not replace variables in these paths.
- **Alternatives considered**: The domain `*` in `ClientCertificate` gives collection files a new function.

## R12. Reports and the output file

- **Decision**: The engine supplies the JSON and JUnit XML text. The CLI formats the text report from `RunReport`. The
  engine makes its message translation public.
- **Header rule**: With `skip_all_headers`, the engine also masks the values of header assertions (FR-098).
- **Output file**: Add `replace` to the write module of `apiman-core`. It uses the same temporary file and rename steps
  as the collection writer. Before the run, `apiman` creates and deletes an empty temporary file in the target
  directory. This check finds a directory without write permission (FR-089).
- **Links**: If the target is a link, `apiman` replaces the file that the link selects.
- **Alternatives considered**: `PreparedWrite::commit` first reads the old file and rejects a file above 32 MiB.

## R13. Colors

- **Decision**: Use a pure function for the color decision and a small set of ANSI constants. On Windows,
  `anstyle-query` turns on ANSI support for the console.
- **Rationale**: Unit tests can check each rule without a terminal. `std::io::IsTerminal` finds a TTY.
- **Alternatives considered**: Color crates have their own environment rules, which can differ from FR-057 and FR-058.

## R14. Translations

- **Decision**: Add all keys to `crates/apiman-core/i18n/en.yml`. The CLI supplies a `LocaleSource` without catalogs.
- **Rationale**: Features 001 and 002 use this file. A locale without a catalog gives English text and a warning
  (FR-096).
- **Alternatives considered**: A separate CLI catalog needs a second lookup path.

## R15. Test design

- **Decision**: The CLI tests start the real binary. They include the mock server of `apiman-proto-http` with a
  `#[path]` attribute. The Git tests start themselves again as a child process with a separate environment.
- **Rationale**: One mock server prevents a second copy. In edition 2024, `set_var` is `unsafe`. The HTTP tests already
  use the child process method.
- **Rules**:
  - The Git tests set `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_NOSYSTEM`, and `HOME`. They do not read the user configuration.
  - A script with the name `git` simulates a command that hangs.
  - On Unix, the color tests give the binary a pseudo-terminal from `rustix`. With a pipe, the colors are always off, so
    a pipe cannot prove the effect of `--no-color`.
  - Tests that need HTTP have `required-features = ["http"]`.
- **Alternatives considered**: A shared test crate adds a crate that the constitution does not list.
