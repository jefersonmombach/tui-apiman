# Contract: Files

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

The format of an environment file does not change. This contract gives the content that the workspace writes.

## New environment

The environment `dev` has these two files:

```yaml
# environments/dev.yml, without this comment
name: dev

dotEnvFilePath: .env.dev
```

The file `.env.dev` is in the collection root and is empty. On Unix, it has the mode `0600`. If it already exists, it
does not change.

## Variables

```yaml
name: dev

variables:
  - name: host
    value: https://dev.example.test
  - name: old_host
    value: https://old.example.test
    disabled: true
  - secret: true
    name: api_token

dotEnvFilePath: .env.dev
```

## Secret mark

| Before | After the mark | After the removal of the mark |
|--------|----------------|-------------------------------|
| `value: abc` | `secret: true`, no `value` | `value: ""` |
| `value: {type: number, data: "5"}` | `secret: true`, `type: number`, no `value` | `value: {type: number, data: ""}` |
| `value` with variants | Not permitted | Not applicable |

- `name`, `description`, and `disabled` stay.
- If a `secret: true` variable already has a `value`, the next save moves it to the secret file (FR-020). A value that
  cannot move gives an error, and the save writes no file.
- All files are valid in the official schema.

## Secret file

The file that applies is `dotEnvFilePath`, or `.env` in the collection root without this key.

| Value | Form in the file |
|-------|------------------|
| Only `A-Z a-z 0-9 _ - . / : @ % + = ,` and not empty | `NAME=value` |
| No single quote and no line break | `NAME='value'` |
| All other values | `NAME="value"`, with the escapes `\n`, `\r`, `\"`, and `\\` |

- A change keeps all other lines, `export`, a comment at the end of the line, and the line ends of the file.
- If a name occurs more than one time, the last line changes.
- A new entry comes after the last line. If the last line has no line end, the workspace adds one.
- An empty text writes `NAME=''`. This entry is a value, as in the resolver.
- The workspace never deletes an entry.

## Git rules for a secret value

| State of the secret file | Result |
|--------------------------|--------|
| Ignored, or no repository | Write |
| Tracked | No write. The message tells the user to remove the file from Git. |
| Not ignored, in the collection | Question. With permission, one line is added to `.gitignore`. |
| Not ignored, outside the collection | No write, with a message |
| Git status not available | No write, with a message |

The line in `.gitignore` is `/` with the path from the collection root, for example `/.env.dev`. The separator is always
`/`. A backslash comes before `\`, `*`, `?`, `[`, `]`, and a space at the end. The file keeps its line ends and all
other lines. If `.gitignore` is a link to a file outside the collection, the workspace does not change it.

## Rename

| Own secret file | Secret file after the rename | `dotEnvFilePath` after the rename |
|-----------------|------------------------------|-----------------------------------|
| Exists, and no other environment uses it | New name | New name |
| Does not exist | No file | New name |
| Exists, and a different environment uses it | No change | No change |

A secret file with a different name and its `dotEnvFilePath` never change. `name` always gets the new name, except in a
damaged file.

## Missing secret file

FR-059 requires this rule. It also applies to the headless run command.

| `dotEnvFilePath` | File does not exist |
|------------------|---------------------|
| Not in the file | No values, as today |
| `.env.<environment>` in the collection root | No values. The file `.env` does not apply. |
| A different path | Error `error.file.not_found`, as today |

For this rule, `<environment>` is the `name` in the environment file. Without this key, it is the file name. For a
rename and a delete, it is always the file name.

## Remembered environments

| System | File |
|--------|------|
| Linux and macOS | `tui-apiman/environments.yml` in `XDG_STATE_HOME`, or in `~/.local/state` |
| Windows | `%LOCALAPPDATA%\tui-apiman\environments.yml` |

```yaml
- collection: /home/ada/work/shop-api
  environment: dev
- collection: /home/ada/work/mail-api
  environment: test
```

- The newest entry is the first one. A write keeps at most 200 entries.
- A collection without an entry starts without an environment.
- On Unix, a new directory has the mode `0700`, and the file has the mode `0600`.
- A damaged file counts as empty. The next selection replaces it.
- An environment from `--env` changes no entry.
- The headless run command does not read or create this file.
