# Research: Environment Management

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2027-01-01

This document records each technical decision, the reason, and the rejected alternatives. No clarification stays open.
The user approved the items S1 to S6 of the [plan](./plan.md#specification-updates) on 2027-01-01. The items S7 to S9
come from the analysis on the same day.

## Evidence

Throwaway prototypes ran on Linux. They used the real `apiman-core` crate, the debug build of `apiman`, and the system
`git`. The repository does not contain them.

| Check | Result |
|-------|--------|
| The 23 test values of R4 go through its encoder and come back from the existing `.env` parser without a change. | Yes |
| A new value in an environment file in the form of the writer changes only the line of this value. | Yes |
| Time to read and parse 200 environment files, one of them with 1,000 variables | 23 ms |
| Time to compare two trees with 1,000 variables | 0.2 ms |
| `git check-ignore` reports a tracked file as ignored, if a pattern matches it. | **No** |
| `git check-ignore` accepts a path behind a link, or a path outside the repository. | **No**, exit code 128 |
| A later line `!.env.dev` cancels the line `/.env.*`. | Yes |
| The patterns `/.env.a b` and `/.env.\[x\]` match the files `.env.a b` and `.env.[x]`. | Yes |
| `apiman run --env dev` works if the secret file that `dev` names does not exist. | **No**, exit code 1 |

The last result also applies to an environment that has only plain variables. Item R9 uses this fact.

These facts come from the code and from the official schema:

- The schema permits `secret`, `name`, `description`, `disabled`, and `type` in a secret variable. It does not permit
  `value` there. A plain variable can have `value`, but not `type`.
- The schema requires `name` in an environment file, and it contains `dotEnvFilePath`.
- The resolver expands variables in a value of an environment file. It does not expand them in a value of a `.env` file.
- A `value` in the environment file has priority over the process and the secret file, also for a secret variable.
- The identifier of a stored token contains the name of the environment.
- `F5` and `F6` are global keys. They also work while a window is open.
- A click on a row of the selector makes this environment active and closes the selector.
- The function `is_secret_parameter` already has the rule for credential names. It also accepts `client_assertion`.

## R1. Environment document

- **Decision**: A new type `EnvironmentDocument` in `apiman-core` has the tree, the saved tree, and the fingerprint of
  one file. It has the same save rules as `DefaultsDocument`.
- **Decision**: Each edit identifies a variable by its position and changes only the node of this variable.
- **Rationale**: The node keeps its description, its type, and its unknown fields, also after a rename. FR-012 requires
  this.
- **Alternatives considered**: `merge_list` compares lists by name. A variable with a new name and a new value would
  lose its description.

## R2. Names of environments

- **Decision**: A name is valid only if it is equal to its safe file name. An invalid name gives an error, and no
  character changes automatically.
- **Decision**: In addition to FR-006, the rule refuses the characters `:`, `*`, `?`, `"`, `<`, `>`, and `|`. It also
  refuses a dot at the end and the reserved names of Windows, such as `CON`.
- **Rationale**: The specification says that the name and the file name are equal. A file with such a name cannot exist
  on each system, and teams share collections.
- **Alternatives considered**: Requests replace these characters with a minus sign. For an environment, the name in
  `--env` would then be different from the typed name.

## R3. Secret mark in the file

- **Decision**: The mark removes `value` and writes `secret: true`. A typed value keeps its type in `type`.
- **Decision**: The removal of the mark removes `secret` and writes an empty `value`. A `type` moves back into `value`,
  for example `value: {type: number, data: ""}`.
- **Decision**: A variable with variants cannot get the mark. The workspace shows a notice.
- **Rationale**: These forms are valid in the official schema. The mark would delete the other variants.
- **Alternatives considered**: To move only the selected variant. The other variants can also be secrets, and they would
  stay in the file.

## R4. Write of a secret file

- **Decision**: A new type `DotenvDocument` keeps the text of the file as lines. `set` replaces only the value part of
  the last line with this name. It keeps `export`, the comment at the end, and the line end.
- **Decision**: A name that is not in the file gets a new line at the end.
- **Decision**: The encoder uses the plain form for simple characters. It uses single quotes for other text. It uses
  double quotes with escapes only if the text contains a single quote or a line break.
- **Decision**: The save reads the file again immediately before the change. Changes of a different program to other
  entries thus stay, and no conflict dialog is necessary.
- **Decision**: A new file has the mode `0600`. An existing file keeps its mode.
- **Rationale**: The last line with a name applies in the parser. Single quotes also prevent the expansion of `$` in
  other tools.
- **Alternatives considered**: To write the parsed map. It would delete comments and the sequence.

The tests use these values. The text has the notation of a Rust string:

```text
""                "abc"             "https://a.test/x?y=1"   "a b"            " a "
"a#b"             "a #b"            "#a"                     "a\"b"           "it's"
"'a'"             "\"a\""           "it's \"x\""             "a\\nb"          "it's a\\nb"
"a\nb"            "a\r\nb"          "a\tb"                   "$HOME ${X}"     "{{host}}"
"é 日本"          "a=b=="           "it's\\"
```

A `.env` name accepts only ASCII letters, digits, `_`, `.`, and `-`. A secret variable with a different name gives an
error before the first write.

## R5. Check with Git

- **Decision**: A new function `secret_file_state` gives one of these results:

| Result | Condition | Write of a secret value |
|--------|-----------|-------------------------|
| `NoRepository` | The directory of the file is not in a repository. | Permitted |
| `Ignored` | The file is not in the index, and `git check-ignore` gives exit code 0. | Permitted |
| `Tracked` | `git ls-files` finds the file in the index. | Refused (FR-048) |
| `NotIgnored` | All other files of a repository | After a change of `.gitignore` (FR-047) |
| `Unknown` | Git is not available, or a command fails. | Refused (FR-049) |

- **Decision**: The commands run in the directory of the real file and use only its file name. The function first
  resolves links.
- **Decision**: If the system has no `git` program and no parent directory contains `.git`, the result is
  `NoRepository`.
- **Decision (S7)**: No permission skips the check. With the result `Unknown`, the save gives an error and keeps the
  edits.
- **Rationale**: A path behind a link gives an error in Git. Users without Git and without a repository need no check.
  With the result `Unknown`, Git can already track the file. Principle VIII of the constitution does not permit a write
  to such a file.
- **Alternatives considered**:
  - To read the `.gitignore` files directly. Git has more sources and more rules.
  - To ask for a permission with the result `Unknown`. The user also cannot know if Git tracks the file.

## R6. Change of `.gitignore`

- **Decision**: After the permission, the workspace adds one line to `.gitignore` in the collection root. The line is
  the exact path with `/` at its start, for example `/.env.dev`. Special characters get a backslash.
- **Decision**: The workspace then does the check of R5 again. If the file is still not ignored, it writes no value and
  shows an error.
- **Decision**: If the secret file is outside the collection, the workspace does not offer this change.
- **Rationale**: An exact line has no effect on other files. A `.gitignore` file in a lower directory can cancel the
  line, so the second check is necessary.
- **Alternatives considered**: The line `.env*` also hides files that a team shares, such as `.env.example`.

## R7. Sequence of a save

- **Decision**: A save does these steps in this sequence:
  1. Check the names and the values.
  2. Check the environment file for a conflict and for comments. This step changes no file.
  3. Check the secret file with Git, if a secret value changes.
  4. Write the secret file.
  5. Write the environment file.
- **Decision**: A step that needs a permission stops the save with a typed error. The workspace asks the user, adds the
  permission, and starts the save again.
- **Rationale**: All questions come before the first write. After an error in step 5, the value is in both files, so no
  value is lost (FR-051).
- **Alternatives considered**: To ask all questions in one dialog. Most saves need no question.

## R8. Create, rename, and delete

- **Decision**: A create writes the secret file first and the environment file second. It never replaces a file. It
  keeps an existing secret file and tells this to the user.
- **Decision**: A rename first copies the own secret file to its new name. It then writes the new environment file. At
  the end, it deletes the two old files. An error before the deletes removes the new files.
- **Decision**: The rename does the check of R5 for the new name of the secret file, if the file has a value.
- **Decision (S9)**: The new environment file gets the new name in `name` and, for an own secret file, in
  `dotEnvFilePath`. This also applies if the own secret file does not exist, for example after a clone. Without this
  change, the missing file would no longer be an own file, and each send would fail.
- **Decision**: If a different environment uses the own secret file, the file and `dotEnvFilePath` stay.
- **Decision**: If the new secret file already exists, the rename gives an error with the file name.
- **Decision**: A rename refuses an environment file with a secret value (R17).
- **Decision**: A change of only uppercase and lowercase renames the files directly.
- **Decision**: A delete removes the environment file first and the secret file second.
- **Rationale**: An exact line for `.env.dev` in `.gitignore` does not hide `.env.test`. Without the check, a rename
  could show a secret to Git (SC-010).
- **Alternatives considered**: Two direct renames. An error between them leaves an environment without its secrets.

A damaged file can have a link to any secret file. While one exists, a delete and a rename do not change a secret file.
The rename of a damaged file changes only its file name and writes no content.

## R9. Secret file that does not exist

- **Problem**: Each new environment names its own secret file, and Git ignores this file. After a clone, the file does
  not exist. The earlier text of FR-118 of feature 001 then stops each send and each headless run, also in CI.
- **Decision (S1)**: A missing own secret file counts as an empty file. A missing file with a different name still gives
  the error of FR-118.
- **Decision (S2)**: The workspace offers to create the file only if the environment has a secret variable.
- **Rationale**: FR-118 has the reason "the user selected that file". The workspace, and not the user, selects an own
  secret file. A request with a missing secret still fails, and its error contains the name of the variable.
- **Alternatives considered**:
  - To keep the error. Each CI system must then create an empty file before a run.
  - To write `dotEnvFilePath` only together with the first secret. This contradicts FR-053, and the file `.env` then
    applies to some environments and not to others.

## R10. Source of a secret value

- **Decision**: A job reads the secret file and examines the permitted process variables. It gives each secret variable
  a source: process, start option, secret file, environment file, or missing.
- **Decision**: The editor never receives a value of the process or of the start option.
- **Decision**: The same job compares the secret file with the one of all other environments. It gives the names of the
  environments that use the same entry (FR-052).
- **Rationale**: FR-025 requires the source. The sequence is the one of the resolver. A value in the environment file
  comes first, and then the process, the start option, and the secret file.
- **Alternatives considered**: To calculate the source during a draw. A draw must not read files.

## R11. Editor in the workspace

- **Decision**: The editor has its own state and its own overlay. It does not use `OpenRequest`.
- **Decision**: A dialog, the help, and the log can open above the editor. When they close, the editor comes back.
- **Decision**: While the selector or the editor is open, `update()` refuses a send, a run, a reload, and a change of
  the collection.
- **Rationale**: `OpenRequest` depends on a protocol descriptor and on the tree. A separate state also proves that the
  open request does not change (FR-056).
- **Alternatives considered**: To describe an environment with a `FieldDescriptor`. The list needs a secret mark and a
  source for each entry, and no protocol needs them.

## R12. Selector with the mouse

- **Decision**: The first click on a row selects it. A click on the selected row makes the environment active.
- **Decision**: The selector and the editor have a row of buttons for all other actions.
- **Rationale**: FR-038 requires each action with only the mouse. Today, a click always activates and closes, so a user
  could not rename a different environment.
- **Alternatives considered**: A double click. Terminals do not report it, and no other part of the workspace uses it.

## R13. Session after a change

| Action on the active environment | Session | Masks |
|----------------------------------|---------|-------|
| Save | Stays | Gets the new secret values before the job starts, and the workspace then builds it again |
| Rename | Stays. The stored tokens get the new name. | Stays |
| Delete, or a different selection | `clear_session` | The workspace builds it again |

- **Rationale**: The identifier of a token contains the name of the environment. Without the new name, a rename would
  lose the tokens, and FR-035 does not permit this.
- **Alternatives considered**: To remove the name from the identifier. Feature 006 requires separate tokens for each
  environment.

## R14. Remembered environment

- **Decision**: The file `environments.yml` is in the state directory of the user. `UserDirs` gets the field `state`.
- **Decision**: The key is the canonical path of the collection. The newest entry is the first one, and a write keeps
  200 entries.
- **Decision**: "No environment" removes the entry of the collection. The result at the next start is the same.
- **Decision**: The runtime does the write directly, as it does for the preferences. Each write reads the file again.
- **Decision**: The scan job of a different collection also reads the remembered name. Collection and environment thus
  change in the same step.
- **Rationale**: The preferences file is for choices that a user edits. Background writes could finish in a different
  sequence, and then an old selection would win.
- **Alternatives considered**: A key in `preferences.yml`. Each save of the preferences would then write 200 paths.

The workspace does not remember a collection whose path is not valid UTF-8. A damaged file counts as empty.

## R15. Variables in a secret value

- **Decision**: The workspace shows a notice when a secret value contains a variable, for example `{{host}}`.
- **Rationale**: The resolver does not expand a value of a `.env` file. After a secret mark, such a value would silently
  have a different meaning.
- **Alternatives considered**: To expand secret values. This changes the priority rules of feature 001, and a secret can
  contain the characters `{{`.

## R16. Limits of the promise "only the edited lines"

The writer of feature 001 writes each file in one stable form. A file that a user wrote in a different form gets this
form with the first save. SC-005 thus applies to files that are already in the stable form. The same rule applies to
requests today. Comments need a permission, as FR-017 says.

## R17. Secret value that is already in an environment file

- **Problem**: A `secret: true` variable from a different tool can have a `value`. A save of a different variable would
  write this secret value again, and Git usually tracks the file.
- **Decision (S8)**: `save_environment` removes each such `value` and writes it to the secret file. All checks of R5 and
  R7 apply, so the save writes nothing if the Git rules refuse the secret file.
- **Decision**: The moved value replaces an existing entry of an enabled variable, because it is the value that applies
  today.
- **Decision**: These values cannot move, and the save gives the error `LiteralSecret`: a value with variants, and a
  value of a disabled variable if the secret file has a different value for its name.
- **Decision**: `rename_environment` gives the same error and moves no value. The user first saves the environment.
- **Rationale**: FR-020, SC-010, and principle VIII of the constitution have no exception for such a file. The editor
  shows a warning before the save.
- **Alternatives considered**:
  - To keep the value until the user changes it. This writes a secret value to a file that Git tracks.
  - To move the value during a rename. The rename then needs the steps of a save and their questions.

The Git history still contains the old value. The README tells the user to replace such a credential.
