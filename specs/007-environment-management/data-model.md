# Data Model: Environment Management

**Plan**: [plan.md](./plan.md) | **Research**: [research.md](./research.md)

All types with secret values have a `Debug` form without these values.

## `apiman-core`

### EnvironmentDocument

| Field | Type | Rule |
|-------|------|------|
| `name` | `String` | The file name without `.yml` |
| `path` | `PathBuf` | Canonical path in the collection |
| `tree`, `saved_tree` | `Node` | The tree is the source of truth. |
| `fingerprint` | `Fingerprint` | Content at the time of the read |

`variables()` gives a list of `EnvironmentVariable` in the sequence of the file.

### EnvironmentVariable

| Field | Type | Meaning |
|-------|------|---------|
| `name` | `String` | Name without changes |
| `value` | `Option<String>` | Text in the environment file, or the selected variant |
| `secret`, `disabled` | `bool` | Marks in the file |
| `has_variants` | `bool` | True if `value` is a list. The value is then read-only. |

### Edits of a variable

| Edit | Change of the node |
|------|--------------------|
| Add | New node with an empty name and an empty value, at the end |
| Rename | `name` |
| Value of a plain variable | `value`, in its current form |
| Value of a secret variable | No change, except that a literal `value` goes away |
| Disable, enable | `disabled: true`, or no key |
| Mark as secret | See [files.md](./contracts/files.md#secret-mark) |
| Remove | The node goes away. The secret file does not change. |

### EnvironmentEntry

The list of the selector contains one entry for each `.yml` file in `environments/`.

| Field | Type | Meaning |
|-------|------|---------|
| `name` | `String` | File name without `.yml` |
| `state` | `EnvironmentState` | `Read(EnvironmentSummary)` or `Damaged` |

| Field of `EnvironmentSummary` | Type | Meaning |
|-------------------------------|------|---------|
| `variables` | `usize` | Number for the delete dialog |
| `has_secrets` | `bool` | At least one enabled secret variable |
| `secret_file` | `PathBuf` | The file that applies, relative to the collection root if possible |
| `own_secret_file` | `bool` | True if the file is `.env.<environment>` in the collection root |
| `secret_file_exists` | `bool` | Result at the time of the read |
| `secret_file_shared` | `bool` | True if a different environment uses it, or if a damaged file exists |

### DotenvDocument

| Field | Type | Meaning |
|-------|------|---------|
| `text` | `String` | Content with all comments and line ends |
| `fingerprint` | `Fingerprint` | `Absent` for a new file |

`set(name, value)` changes one entry. `get(name)` gives the value that the parser of feature 001 gives.

### SecretChange

| Field | Type | Meaning |
|-------|------|---------|
| `name` | `String` | Entry in the secret file |
| `value` | `String` | New value |
| `replace` | `bool` | False for the copy after a rename of a variable |

A change exists only in these cases:

- The user typed a value for a secret variable. `replace` is true.
- The user marked a plain variable as secret, and its value is not empty. `replace` is true.
- The user renamed a secret variable that has an entry. `replace` is false, so an existing entry with the new name
  applies. The workspace tells this to the user.

`save_environment` itself moves the secret values that are already in the environment file. See
[research.md](./research.md#r17-secret-value-that-is-already-in-an-environment-file).

### EnvironmentWriteOptions

| Field | Type | Default | Dialog that sets it |
|-------|------|---------|---------------------|
| `file` | `WriteOptions` | no permission | File changed, and deleted comments |
| `add_to_gitignore` | `bool` | `false` | Secret file that Git does not ignore |

### SecretFileState

The values are `NoRepository`, `Ignored`, `Tracked`, `NotIgnored`, and `Unknown`. No permission changes the refusal for
`Tracked` and `Unknown`. See
[research.md](./research.md#r5-check-with-git).

### Validation

| Rule | Error | Time |
|------|-------|------|
| The name of an environment obeys R2. | `InvalidName` | Create, rename |
| No file has the same name in any letter case. | `NameInUse` | Create, rename |
| `environments` is in the collection after the resolution of links. | `OutsideCollection` | Each write |
| The name of a variable is not empty. | `EmptyVariableName` | Save |
| Two enabled variables have different names. | `DuplicateVariable` | Save |
| The secret file can contain the name of a secret variable. | `SecretNameNotSupported` | Save |
| Each secret value in the environment file can move to the secret file (R17). | `LiteralSecret` | Save |
| No secret value is in the environment file. | `LiteralSecret` | Rename |
| The new secret file is not larger than the limit of feature 001. | `LimitExceeded` | Save |

## `apiman-engine`

`RunSession::rename_environment(from, to)` changes the name in the identifier of each stored token. It changes no
captured value and no cookie.

## `apiman-tui`

### RememberedEnvironments

| Field | Type | Rule |
|-------|------|------|
| `entries` | `Vec<(PathBuf, String)>` | Newest first, at most 200, one entry for each collection |

| Change | Effect |
|--------|--------|
| `Select(Some(name))` | Puts the entry in the first place |
| `Select(None)` | Removes the entry |
| `Rename { from, to }` | Changes the name only if it is equal to `from` |
| `Forget(name)` | Removes the entry only if its name is equal to `name` |

### EnvironmentEditor

| Field | Type | Meaning |
|-------|------|---------|
| `document` | `EnvironmentDocument` | Content with the unsaved edits |
| `rows` | `Vec<VariableRow>` | Prepared by `update()` after each edit |
| `secret_file` | `PathBuf` | Name for the title line |
| `cursor`, `part` | `usize`, `EntryPart` | Selected row, and name or value |
| `input` | `Option<TextInput>` | Text field in progress |
| `revealed` | `bool` | True after `F7`. It is false for each new editor. |
| `options` | `EnvironmentWriteOptions` | Permissions of the save in progress |
| `modified` | `bool` | Prepared after each edit |

`AppState::environment_editor` is `None` while no editor is open. The close drops all secret values.

### VariableRow

| Field | Type | Meaning |
|-------|------|---------|
| `variable` | `EnvironmentVariable` | Current content |
| `secret_value` | `Option<String>` | Value of the secret file, or the typed value |
| `typed` | `bool` | True if a save must write `secret_value` |
| `old_name` | `Option<String>` | Saved name after a rename |
| `source` | `SecretSource` | `Process`, `StartOption`, `SecretFile`, `EnvironmentFile`, or `Missing` |
| `shared_with` | `Vec<String>` | Other environments that use the same entry |

### State of a save

```text
Editing ── Ctrl+S ──> Checked ──> Saving ──> Saved ──> Editing
   ^                     │           │
   │                     │           ├── question ──> Dialog ── permission ──> Saving
   │                     │           │                  └── cancel ──> Editing
   │                     │           └── error ──> Editing
   │                     └── credential names ──> Dialog ──> Saving
   └────────────── invalid names ──┘
```

- No path from a cancel or from an error deletes an edit.
- After a save that a close or a quit started, the workspace continues with this action.
- `AppState::credential_names_asked` contains the pairs of environment and variable of the session (FR-026). A pair goes
  in only after "mark as secret" or "keep plain", and not after a cancel.
