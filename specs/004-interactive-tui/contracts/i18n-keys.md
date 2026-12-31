# Contract: Translation Keys

**Plan**: [../plan.md](../plan.md)

The files `en.yml`, `pt-BR.yml`, and `es.yml` are in `crates/apiman-core/i18n/`. This contract fixes the key groups,
the error keys, and the tests. The tasks add the other keys together with their code.

## Key groups

| Group | Use |
|-------|-----|
| `tui.panel.*` | Panel titles |
| `tui.action.*` | Help overlay and buttons. The key table names them. |
| `tui.context.*` | Titles of the groups in the help overlay |
| `tui.status.*` | Messages in the status bar |
| `tui.dialog.*` | Titles, texts, and choices of the dialogs |
| `tui.editor.*`, `tui.response.*`, `tui.git.*`, `tui.log.*`, `tui.preferences.*` | Texts of one panel or overlay |
| `tui.notice.*` | Text in a panel without content, for example an empty body |
| `tui.error.*` | Errors of the workspace |
| `cli.help.*` | New help texts of the workspace and `--collection` |

The labels of protocol tabs and fields stay in the group of the protocol, for example `ui.http.*`.

## Error keys

| Key | Arguments |
|-----|-----------|
| `error.file.name_in_use` | `name` |
| `error.file.invalid_name` | none |
| `error.git.cancelled` | `command` |
| `error.engine.invalid_draft` | none |
| `tui.error.not_a_terminal` | none |
| `tui.error.terminal` | `detail` |
| `tui.error.no_collection` | `path` |
| `tui.error.editor_not_set` | none |
| `tui.error.editor_not_found` | `program` |
| `tui.error.editor_failed` | `code` |
| `tui.error.editor_text` | none |
| `tui.error.editor_no_body` | none |
| `tui.error.secret_literal` | `field` |
| `tui.error.clipboard` | none |
| `tui.error.clipboard_too_large` | `limit` |
| `tui.error.clipboard_tmux` | `setting` |
| `tui.error.preferences` | `path` |
| `tui.error.preference_value` | `name` |
| `tui.error.log_file` | `path` |

## Tests

- Each catalog has the same keys, and each text has the same argument names (SC-009).
- Each `tui.` key in the source exists in the English catalog, and each `tui.` key in the catalog is in use.
- With a test language that has missing entries, the screen shows the English text (FR-050).
- No text in `apiman-tui` reaches a widget without a key. Symbols and data of the user are the exceptions.
