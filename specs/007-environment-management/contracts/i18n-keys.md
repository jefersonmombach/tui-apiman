# Contract: Translation Keys

**Plan**: [../plan.md](../plan.md)

Each key exists in `en.yml`, `pt-BR.yml`, and `es.yml` in `crates/apiman-core/i18n/` (FR-044). This contract fixes the
error keys and the key groups. The tasks add the other keys together with their code.

## Errors

[core-environments.md](./core-environments.md#new-errors) has the list of the error keys and their arguments.

## Key groups

| Group | Use |
|-------|-----|
| `tui.environment.*` | Titles, purpose, buttons, sources, and lines of the selector and the editor |
| `tui.dialog.credential_names.*` | Variables with a credential name |
| `tui.dialog.ignore_secret_file.*` | Secret file that Git does not ignore, with the argument `path` |
| `tui.dialog.unchecked_secret_file.*` | Git status that is not available, with the argument `path` |
| `tui.dialog.delete_environment.*` | Name, number of variables, and the text about lost values |
| `tui.dialog.missing_secret_file.*` | Missing secret file, with the argument `path` |
| `tui.choice.*` | `mark_secret`, `keep_plain`, `add_to_gitignore`, `delete_environment`, `delete_with_secrets`, `create_file` |
| `tui.action.*`, `tui.hint.*` | Help overlay and key hints of the new keys |

## Notices

| Key | Arguments |
|-----|-----------|
| `tui.notice.environment_created` | `name` |
| `tui.notice.environment_saved` | `name` |
| `tui.notice.environment_renamed` | `name` |
| `tui.notice.environment_deleted` | `name` |
| `tui.notice.environment_missing` | `name` |
| `tui.notice.environment_window_open` | none |
| `tui.notice.no_environment_selected` | none |
| `tui.notice.secret_file_reused` | `path` |
| `tui.notice.secret_entry_kept` | `name` |
| `tui.notice.secret_has_variables` | `name` |
| `tui.warning.literal_secret` | `name` |
| `tui.warning.remember_environment` | none |

`tui.prompt.environment.text` goes away, because the selector shows its keys as buttons.

## Tests

- The existing tests compare the keys and the arguments of the three catalogs.
- A frame test draws the two windows and all new dialogs with 80 columns and 24 rows in each language (SC-008).
