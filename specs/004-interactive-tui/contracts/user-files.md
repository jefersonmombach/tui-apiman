# Contract: User Files

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Directories

| Use | Variable | Linux and macOS default | Windows |
|-----|----------|-------------------------|---------|
| Preferences | `XDG_CONFIG_HOME` | `~/.config/tui-apiman` | `%APPDATA%\tui-apiman` |
| Temporary files | `XDG_CACHE_HOME` | `~/.cache/tui-apiman` | `%LOCALAPPDATA%\tui-apiman\cache` |
| Logs | `XDG_STATE_HOME` | `~/.local/state/tui-apiman` | `%LOCALAPPDATA%\tui-apiman\logs` |

- With a variable, the directory is `tui-apiman` below its value. An empty or relative value counts as not set.
- The workspace creates a directory only when it needs it. On Unix, a new directory has the mode `0700`.
- The run command does not read or create these directories.

## Preferences

The file is `preferences.yml` in the preference directory. All keys are optional.

```yaml
language: pt-BR
clipboard: auto
color: true
mouse: true
ram_limit: 10485760
run_size_limit: 209715200
```

- The limits are in bytes and are 0 or more.
- An unknown key has no effect. A save writes only the known keys and does not keep comments.
- A damaged file gives default values and a warning. The workspace replaces the file only when the user saves the
  preferences.

## Logs

- The files are `apiman.log` and `apiman.log.1`. Each file has at most 1 MiB. On Unix, the mode is `0600`.
- Each entry is one line: `<UTC time> <level> <event> <name>=<value> ...`
- Example: `2026-12-30T10:00:00Z INFO run_finished status=passed steps=12 duration_ms=840`
- An entry never contains a body, a header value, a variable value, or a URL.
- The value `error` is the translation key of the error. It is not the translated text.
- `detail` is the text of the operating system, redacted.
- `git_finished` and `git_failed` are for actions of the user. A read of the status or of a diff is not in the log.
- If a write fails, the workspace stops the file log and shows one warning. The log viewer continues to work.

The workspace writes only these events:

| Event | Level | Values |
|-------|-------|--------|
| `workspace_started` | Info | `version` |
| `workspace_stopped` | Info | `reason` |
| `start_warning` | Warning | `error` |
| `collection_scanned` | Info | `items`, `duration_ms` |
| `file_failed` | Error | `operation`, `path`, `error` |
| `run_finished` | Info | `status`, `steps`, `duration_ms` |
| `step_failed` | Warning | `request`, `error` |
| `editor_failed` | Warning | `error` |
| `clipboard_failed` | Warning | `error`, `detail` |
| `terminal_failed` | Warning | `error`, `detail` |
| `git_finished` | Info | `action`, `duration_ms` |
| `git_failed` | Error | `action`, `error` |
| `token_finished` | Info | `action` (feature 006) |
| `token_failed` | Warning | `action`, `error` (feature 006) |

## Temporary files

| File | Location | End of life |
|------|----------|-------------|
| Response body above the RAM limit | `tmp` in the cache directory | Next run, removal by the total limit, or exit |
| Text for the external text editor | A new private directory in `tmp` | The editor closes |

- Without a cache directory, the system temporary directory applies.
- Only the current user can read the files.
- After a forced stop of the process, files can stay. The workspace does not delete them later, because a different
  workspace could use them.
