# Data Model: Interactive Terminal Interface

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-30

This document defines the new entities and their rules. The [contracts](./contracts/) define the functions, keys, and
files.

## Additions to `apiman-core`

### FieldDescriptor

| New field | Type | Rule |
|-----------|------|------|
| `secret` | flag | The user interface masks the value. |
| `visible_when` | optional `FieldCondition` | Without a condition, the field is always visible. |
| `clear_path` | optional path | Only for a choice. The user can clear it, and this section disappears. |
| `entry_choice` | optional `EntryChoice` | Only for a key-value list. |

| Entity | Fields | Rule |
|--------|--------|------|
| `FieldCondition` | `payload_path`, `values` | True when the current text at the path is in the list |
| `EntryChoice` | `key`, `options` | A new entry gets the first option. |

### DeletePreview

| Field | Type | Rule |
|-------|------|------|
| `requests` | count | The request files in the item |
| `other_files` | count | All other files, also `folder.yml` files |

### ResponseBody

A body on disk keeps the path and the length. It keeps no open file. A drop deletes the file.

## Additions to `apiman-engine`

### RunSession

| Field | Type | Rule |
|-------|------|------|
| `captured` | names and values | Later runs can use them. |
| `secrets` | known secret values | They only increase until `clear`. |

- The session exists only in RAM. Its `Debug` output has no values.
- A change of the environment, a different collection, or the exit clears it (FR-072).

## Entities of `apiman-tui`

### AppState

| Field | Type | Rule |
|-------|------|------|
| `workspace` | optional `Workspace` | None when no collection is open |
| `focus` | `Tree`, `Editor`, `Response`, or `Git` | One panel has the focus. |
| `overlay` | optional `Overlay` | It receives all input while it is open. |
| `status` | optional message | The last status text and its level |
| `preferences` | `Preferences` | The values after the priority rule of FR-055 |
| `revealed` | optional item | The one item whose secrets are visible |
| `choices` | optional list | What the list changes (a field or a preference), the values, the current value, and the cursor (FR-119) |
| `waiting` | optional action | It continues after the prompt for unsaved edits. |
| `git_action` | optional active action | At most one (FR-085). It continues when the panel closes. |
| `view` | `ViewRows` | The heights and the first rows of the areas in the last frame. A move by a page uses them. |
| `generations` | one number for each task type | A new task increases only the number of its own type. |

The task types are open, file change, scan, redactor, row index, search, copy, run, and Git.

`Overlay` is one of these values: help, environment selector, choice list, preferences, log viewer, name input, path
input, or confirmation.

### Workspace

| Field | Type | Rule |
|-------|------|------|
| `collection` | shared `Collection` | A reload replaces it. |
| `environment` | optional name | The start flag selects the first value. |
| `tree` | `TreeState` | |
| `open` | optional `OpenRequest` | At most one (FR-110) |
| `run` | `RunState` | |
| `results` | `ResponseStore` | The results of the most recent run |
| `git` | `GitPanelState` | |
| `session` | `RunSession` | The engine thread has it during a run. |

### TreeState

| Field | Type | Rule |
|-------|------|------|
| `rows` | list of visible items | The first row is the root, with an empty path. It changes only when a folder opens or closes, or after a scan. |
| `expanded` | set of relative paths | It stays after a reload. |
| `selected` | optional relative path | If the item disappears, the nearest item above it is selected. |
| `offset`, `width`, `visible` | numbers and a flag | FR-006 |

### OpenRequest

| Field | Type | Rule |
|-------|------|------|
| `path` | relative path | A rename changes it. |
| `document` | `RequestDocument` | It contains the edits. |
| `modified` | flag | True when the current document differs from the saved document |
| `tab`, `field` | positions | They count only the visible fields. |
| `list_entry` | optional position | The selected entry of a key-value list |
| `offset` | row | The first visible row of the editor panel |
| `drafts` | content for each clear path | A cleared section comes back from here when its choice is set again. A hidden field keeps its value in the document. |
| `input` | optional `TextInput` | Present only in edit mode |

State transitions:

| From | Event | To |
|------|-------|----|
| Saved | The user changes a value | Modified |
| Modified | The user sets the old value again, or discards | Saved |
| Modified | Save succeeds | Saved |
| Modified | Save finds a changed file | Dialog: reload, overwrite, or cancel |
| Modified | Save would delete comments | Dialog: continue or cancel |
| Modified | Save finds a new literal secret (FR-111) | No change, and an error with the field name |
| Modified | The user opens a different item or collection, creates a request, quits, or pulls | Dialog: save, discard, or cancel |
| Any | Cancel in a dialog | No change |

After "save" in the last dialog, the waiting action continues only when the save succeeds.

### RunState

| State | Fields |
|-------|--------|
| `Idle` | none |
| `Active` | `kind` (Send, folder, or collection), `completed`, `total`, `cancel`, `started` |
| `Cancelling` | the same fields |

- Only `Idle` permits a new run (FR-073).
- `Active` and `Cancelling` do not permit create, rename, delete, a pull, or a change of the environment. They also do
  not permit a reload or a different collection (FR-101).
- `Cancelling` becomes `Idle` when the engine returns. The results of completed steps stay.

### ResponseStore

| Field | Type | Rule |
|-------|------|------|
| `entries` | list of `StoredResult` | In step order |
| `ram_limit` | bytes | For all bodies of the run together |
| `total_limit` | optional bytes | None for Send. The default for other runs is 200 MiB. |

| `StoredResult` field | Type | Rule |
|----------------------|------|------|
| `index` | number | The position of the step in the run. Added on 2026-12-31: it links a stored body to the report step. |
| `result` | `StepResult` | Redacted and sanitized. A run in progress holds only the status; the report is put in place when the run ends. |
| `headers` | names and values | The real values, for copy and reveal |
| `body` | `Kept`, `Removed`, or `None` | `Removed` shows a notice. `None` means that no response exists. |
| `redactor` | `Redactor` | The secrets of the session after this step |

- While the total is above the limit, delete the oldest body of a passed step. If none is left, delete the oldest body
  of a different step.
- The start of a run deletes all entries.

### ResponseView

| Field | Type | Rule |
|-------|------|------|
| `entry` | position in the store | |
| `tab` | `Body`, `Headers`, or `Tests` | |
| `mode` | `Formatted` or `Raw` | A body on disk has only `Raw`. |
| `kind` | `Text`, `Binary`, or `Empty` | |
| `index` | `RowIndex` | The offset of each 256th row, and the row count when it is known |
| `window` | list of prepared rows | The visible rows and a margin |
| `top`, `left` | row and column | `left` changes only for a text that is wider than the panel. |
| `mark` | optional row, column, and width | The current match of the search |
| `selected` | optional position | The selected row in the `Headers` tab or the `Tests` tab. `y` copies it. |
| `search` | optional `SearchState` | Text, match positions, count, current match, and progress |

### GitPanelState

| Field | Type | Rule |
|-------|------|------|
| `availability` | `Unknown`, `Ready`, `NoRepository`, or `NoGit` | FR-041 |
| `status` | `GitStatus` | The full repository (FR-082) |
| `selected` | group and path | The groups are conflicted, staged, unstaged, and untracked. |
| `diff` | optional text with row offsets | At most the output limit of `GitClient` |
| `diff_left` | column | The first visible column of the diff |
| `diff_top` | row | The first visible row of the diff. The first row of the file list is in `ViewRows`. |
| `message` | `TextInput` | The commit message. It stays after a failed commit. |

An active action does not permit a reload or a different collection. An active pull also does not permit a run, a
create, a rename, or a delete (FR-101).

### TextInput

| Field | Type | Rule |
|-------|------|------|
| `lines` | list of texts | One line for a single-line field |
| `cursor` | line and grapheme | |
| `masked` | flag | Characters of a secret appear as `•`. |

A single-line field replaces each pasted line end with a space.

### Preferences

| Field | Type | Default |
|-------|------|---------|
| `language` | optional locale | none, which gives English |
| `clipboard` | `auto`, `native`, or `osc52` | `auto` |
| `color` | flag | on |
| `mouse` | flag | on |
| `ram_limit` | bytes | 10 MiB |
| `run_size_limit` | bytes | 200 MiB |

- An invalid value of one field gives the default of that field and one warning.
- Color is on only when the preference, `--no-color`, `NO_COLOR`, and `TERM` all permit it.
- A new language applies at the next start. All other changes apply immediately or at the next run.

### LogEntry

| Field | Type | Rule |
|-------|------|------|
| `time` | Unix time | |
| `level` | `Error`, `Warning`, or `Info` | |
| `event` | fixed English text | Developer logs are in English. |
| `values` | names and texts | Redacted and sanitized before storage |

### LayoutCache

| Field | Type | Rule |
|-------|------|------|
| `regions` | list of `Rect` and `HitTarget` | Each frame empties the list and uses its memory again. |

`HitTarget` is one of these values: panel, tree row, tab, response tab, field, list entry, button, environment selector,
result row, Git file, Git diff, Git message, key hint, scroll area, or dialog background. The last region below the
pointer applies.
