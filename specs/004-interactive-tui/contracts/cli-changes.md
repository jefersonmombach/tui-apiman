# Contract: Changes to the Command Line

**Plan**: [../plan.md](../plan.md)

This contract extends the [command line interface](../../003-git-cli-runner/contracts/cli.md) of feature 003. The
`run` command does not change (FR-002).

## Cargo features of `apiman-cli`

```toml
[features]
default = ["tui", "http"]
all = ["tui", "http"]
tui = ["dep:apiman-tui"]
http = ["dep:apiman-proto-http"]
```

| Build | Content |
|-------|---------|
| `--features "tui,http"` without defaults | Workspace, run command, and HTTP |
| `--features http` without defaults | Run command and HTTP. No `ratatui`, `crossterm`, or `arboard`. |
| `--features tui` without defaults | Workspace without protocols. Each request shows the notice of FR-011. |

## Commands

| Command | Interactive build | Headless build |
|---------|-------------------|----------------|
| `apiman` | Opens the workspace | Main help, as in feature 003 |
| `apiman --collection <path>` | Opens the selected collection | Exit code 2 |
| `apiman <flags>` | Opens the workspace with these flags | Exit code 2, as in feature 003 |
| `apiman --help`, `--version` | As in feature 003 | As in feature 003 |

- `--collection` accepts a directory or a file. The root rules of feature 003 apply. The last value applies.
- `apiman run --collection <path>` gives exit code 2.
- The main help of an interactive build describes the workspace. Only a headless build shows the notice that it has no
  terminal interface.

## Flags without a command

These flags have the same meaning as in the `run` command: `--env`, `--var`, `--env-file`, `--allow-env`, `--timeout`,
`--max-redirects`, `--max-ram-bytes`, `--cacert`, `--ignore-default-trust-store`, `--client-cert`, `--client-key`,
`--no-proxy`, `--insecure`, and `--disable-cookies`.

These flags stay valid only with `run`: `--stop-on-failure`, `--reporter`, `--reporter-skip-all-headers`, and
`--output`.

- The file checks of feature 003 run before the workspace opens. A failure gives exit code 1.
- `--env` with a path uses that file until the user selects a different environment.
- `--insecure` shows a permanent warning in the status bar (FR-054).

## Locale

- `--locale` and `APIMAN_LOCALE` accept `en`, `pt-BR`, and `es` in all commands.
- An unknown locale gives English text and a warning. The workspace shows the warning in the status bar.

## Exit codes of the workspace

| Code | Cause |
|------|-------|
| 0 | The user closed the workspace. |
| 1 | No terminal, a terminal failure, a failed file check, a panic, or a signal |
| 2 | An argument is not valid. |

A failed request in the workspace has no effect on the exit code.
