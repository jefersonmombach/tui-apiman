# Contract: Workspace Additions

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

This contract changes the [workspace contract of feature 004](../../004-interactive-tui/contracts/workspace-ui.md). All
rules there stay, except for a click on a row of the environment selector.

## Environment selector

```text
┌ Environment ─────────────────────────────────────────┐
│   no env                                             │
│>* dev                                                │
│   prod                                               │
│ ! old                                  damaged file  │
│                                                      │
│ [Use] [New] [Edit] [Rename] [Delete] [Close]         │
└──────────────────────────────────────────────────────┘
```

- `*` marks the active environment. `!` and a text mark a damaged file.
- Without environments, the selector shows one sentence about their purpose and the key for a new one.
- With `--env <PATH>`, no row has the mark `*`.

| Key | Action |
|-----|--------|
| `Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End` | Move the selection |
| `Enter` | Make the environment active and close the selector |
| `a` | Create an environment |
| `e` | Open the editor. It does not change the active environment. |
| `F2` | Rename |
| `d` | Delete |
| `Esc` | Close |

Edit, rename, and delete on the row "no env" show a notice. Edit on a damaged file shows its error. The prompt for a
name keeps the typed text after an error.

## Environment editor

```text
┌ Environment: dev * ──────────────────────────────────────────────────────┐
│ Secret file: .env.dev                                                    │
│   [x] host                 https://dev.example.test                      │
│   [ ] old_host             https://old.example.test                      │
│ > [x] api_token            [REDACTED]                  secret, file      │
│   [x] admin_password                                   secret, missing   │
│                                                                          │
│ The value comes from the secret file. prod uses the same entry.          │
│ [Add] [Remove] [Secret] [Show] [Save] [Close]                            │
└──────────────────────────────────────────────────────────────────────────┘
```

- The window covers the panels. The key hints and the status bar stay visible.
- `*` after the name is the mark for unsaved edits.
- The line above the buttons explains the selected row: source, shared entry, variants, literal secret, or how to
  supply a missing value.
- Below 80 columns, the source has a short form. Below the width of a value, the text ends with `…`.
- No state depends only on color.

| Key | Action |
|-----|--------|
| `Up`, `Down`, `PageUp`, `PageDown`, `Home`, `End` | Move the selection |
| `Left`, `Right` | Select the name or the value |
| `Enter` | Edit the selected part. After the name of a new variable, the edit of its value starts. |
| `Space` | Disable or enable the variable |
| `a` | Add a variable at the end |
| `d` | Remove the variable |
| `s` | Mark as secret, or remove the mark |
| `F7` | Show or mask the secret values of this environment |
| `u` | Discard all edits, after a question |
| `Ctrl+S` | Save |
| `Esc` | End the text edit, or close the editor |

- The text field of a secret value shows masked characters until `F7`.
- A value of the process or of a start option never appears, also not after `F7`.
- After the close, the focus is in the panel that had it before the selector opened.

## While a window is open

- `F5`, `F6`, `Ctrl+R`, and `Ctrl+O` show a notice and do nothing. This applies to the selector and to the editor.
- The help, the log, and a dialog open above the editor. The editor comes back after them.
- `Ctrl+Q` first asks about the edits of the environment, and then about the edits of the request.
- A run, a pull, and a token action refuse the selector with the existing notices. Edits thus cannot start during them.

## Mouse

| Input | Target | Effect |
|-------|--------|--------|
| Click | Row of the selector | Selects the row |
| Click | Selected row of the selector | Makes the environment active |
| Click | Button | Does the action of the button |
| Click | Name or value of a variable | Selects the part and starts the edit |
| Click | `[x]` or `[ ]` | Disables or enables the variable |
| Wheel | List | Moves the selection by 3 rows |

A click outside the two windows has no effect, as with other dialogs.

## Dialogs

| Dialog | Choices | Selected first |
|--------|---------|----------------|
| Unsaved edits of an environment | Save, discard, cancel | Save |
| File changed on disk | Reload, overwrite, cancel | Cancel |
| Save deletes comments | Continue, cancel | Cancel |
| Variables with a credential name | Mark as secret, keep plain, cancel | Mark as secret |
| Git does not ignore the secret file | Add to `.gitignore`, cancel | Add to `.gitignore` |
| Delete an environment | Delete the environment, delete also the secret file, cancel | Delete the environment |
| Missing secret file | Create the file, cancel | Create the file |

- The dialog for credential names shows all names of one save together. After a cancel, the next save asks again.
- If the Git status is not available, or if Git tracks the secret file, a save shows an error and no dialog.
- The delete dialog shows the name and the number of variables. For a damaged file, it shows only the name.
- The second choice of the delete dialog appears only for an own secret file that no different environment uses. The
  text then tells that these values cannot come back.
- A cancel keeps all edits and writes no file.
- The dialog for a missing secret file opens after the environment becomes active. This includes the start, `--env` with
  a name, and a change of the collection. It does not open for `--env <PATH>`.
- This dialog opens only if the environment has an enabled secret variable. It opens one time for each environment in a
  session.

## Active environment

| Event | Active environment | Remembered |
|-------|--------------------|------------|
| Start with `--env` | The one of the option | No change |
| Start without `--env` | The remembered one, if it exists | No change |
| Different collection | The remembered one of this collection, if it exists | No change |
| Selection with `Enter`, a click, or a button | The selected one | Changes |
| Create | The new one | Changes |
| Rename of the active one | Same environment, new name | New name, if the old name was there |
| Delete of the active one | None | Entry removed, if the name was there |

If a remembered environment does not exist, a notice shows its name. The entry stays until the next selection.

## Log

File actions use the existing event `file_failed` with the operations `create_environment`, `open_environment`,
`save_environment`, `rename_environment`, `delete_environment`, and `create_secret_file`. An entry never contains the
name or the value of a variable. A failed write of the remembered environment is a `file_failed` event with the
operation `remember_environment`.
