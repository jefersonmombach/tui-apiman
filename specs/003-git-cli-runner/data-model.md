# Data Model: Git Wrapper and Headless CLI Runner

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-30

This document defines the new entities and their rules. The [contracts](./contracts/) define the functions and flags.

## Git entities in `apiman-core`

### GitClient

| Field | Type | Rule |
|-------|------|------|
| `target` | path | A file or a directory. For a file, the client uses its parent directory. |
| `timeout` | duration | One value for each subprocess. The default is 120 seconds. |
| `output_limit` | bytes | One value for each stream. The default is 32 MiB. |

The client keeps no repository state. Each operation finds the repository root again (FR-011).

### GitStatus

| Field | Type | Rule |
|-------|------|------|
| `branch` | optional text | None for a detached `HEAD`. Before the first commit, it has a value. |
| `staged` | list of `GitChange` | The first status letter is not a space. |
| `unstaged` | list of `GitChange` | The second status letter is not a space. |
| `untracked` | list of paths | The status code is `??`. |
| `conflicted` | list of paths | The status code is `DD`, `AU`, `UD`, `UA`, `DU`, `AA`, or `UU`. |

- All paths start at the repository root (FR-100).
- One file can be in `staged` and `unstaged`. A conflicted file is only in `conflicted`.
- On Unix, a path keeps its exact bytes, also when they are not UTF-8.

### GitChange

| Field | Type | Rule |
|-------|------|------|
| `path` | path | The new path of a renamed file |
| `kind` | `Added`, `Modified`, `Deleted`, `Renamed`, `Copied`, or `TypeChanged` | From the letters `A`, `M`, `D`, `R`, `C`, and `T` |
| `original_path` | optional path | Only for `Renamed` and `Copied` |

### GitError

`CoreError` has a new variant `Git(GitError)`. [i18n-keys.md](./contracts/i18n-keys.md#git-errors) defines the keys.

| Variant | Arguments |
|---------|-----------|
| `ProgramNotFound` | none |
| `NotARepository` | `path` |
| `Timeout` | `command`, `timeout_ms` |
| `Conflict` | `count` |
| `EmptyMessage`, `NothingStaged`, `DetachedHead` | none |
| `NoUpstream` | `branch` |
| `OutputLimit` | `command`, `limit` |
| `UnexpectedOutput` | `command` |
| `CommandFailed` | `command`, `code`, `detail` |

- `command` is the name of the Git command, for example `push`. It contains no arguments.
- `detail` contains the last 4096 characters of the Git text, after the masks and the escape step.
- When stderr is empty, `detail` uses stdout.

## Run entities in `apiman-engine` and `apiman-core`

### RunOptions

| New field | Type | Default | Rule |
|-----------|------|---------|------|
| `environment_file` | optional path | None | It has priority over `environment`. |
| `dotenv_file` | optional path | None | Its values replace equal names of the other `.env` file (FR-076). |
| `max_redirects` | optional number | None | The lower value applies when a file also sets a limit (FR-079). |
| `use_system_proxy` | toggle | On | Off always turns the proxy off. |

### TlsOptions

| New field | Type | Default |
|-----------|------|---------|
| `client_certificate` | optional `CallerCertificate` | None |

### CallerCertificate

It contains the `certificate` path and the `private_key` path. Both are PEM files. `RequestOptions` has the new optional
field `caller_certificate` with this type. Only the caller of the engine can set it.

## CLI entities in `apiman-cli`

### Command

| Variant | Content |
|---------|---------|
| `Help` | Main help or run help |
| `Version` | none |
| `Run` | `RunCommand` |

### RunCommand

| Field | Type | Validation |
|-------|------|------------|
| `target` | path | Exactly one |
| `environment` | optional name or path | A path contains a separator or ends with `.yml` (FR-074). |
| `variables` | map | The key is not empty. The last value of a key applies (FR-075). |
| `dotenv_file`, `ca_path` | optional paths | Absolute after the parser |
| `client_certificate` | optional `CallerCertificate` | Both flags or no flag (FR-043) |
| `permitted_variables` | list of names | ASCII letters, digits, `_`, `.`, and `-` only |
| `timeout_ms` | optional number | 1 or more. A value above the maximum of the type uses the maximum. |
| `max_redirects`, `max_ram_bytes` | optional numbers | 0 or more. A value above the maximum of the type uses the maximum. |
| `reporter` | `Text`, `Json`, or `Junit` | The default is `Text`. |
| `output` | optional path | Absolute after the parser |
| Toggles | on or off | See [cli.md](./contracts/cli.md#run-flags). |

`ignore_default_trust_store` needs `ca_path` (FR-041). The `Debug` output of this type shows no variable values.

### UsageError

It contains an i18n key and the flag name. It never contains a flag value. The exit code is 2.

### ResolvedTarget

It contains the collection and one `RunTarget`. The rules are in
[cli.md](./contracts/cli.md#target-rules).

### Color decision

One value for each stream. It is on only when all these conditions are true:

- The stream is a TTY.
- `--no-color` is absent.
- `TERM` is not `dumb`.
- `NO_COLOR` is not set or is empty.

A report for `--output` always has the value off. The JSON and JUnit XML reports never use colors.

## State transitions

### One Git subprocess

```text
Running -> Ended          (all output received)
Running -> Timeout -> SIGTERM and SIGCONT -> Ended
                         |
                         v (after 2 seconds)
                      SIGKILL -> Ended
```

### One `apiman run` call

```text
Parse -> Check files -> Resolve target -> Run -> Write report -> Exit 0 or 1
  |          |               |             |
  v          v               v             v (first signal)
Exit 2     Exit 1          Exit 1      Cancelled -> Write partial report -> Exit 1
```

- A second signal ends the process from each state.
- A target with zero steps goes from `Run` to exit code 1 without a report (FR-073).
