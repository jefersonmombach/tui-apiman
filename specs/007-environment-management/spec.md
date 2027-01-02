# Feature Specification: Environment Management

**Feature Branch**: `007-environment-management`

**Created**: 2027-01-01

**Status**: Draft

**Input**: User description: "Environment management in the interactive workspace. Today the workspace can only select
an environment with F4. Users must create and edit the files in `environments/` by hand, and the workspace always starts
without an environment unless `--env` is given. Users must be able to create, edit, rename, and delete environments in
the workspace (name and variables, including secret variables), and the workspace must remember the last environment
that was used for each collection. Secrets must not be written to the collection files. All tasks must work with the
keyboard and with the mouse, and all texts must exist in English, Brazilian Portuguese, and Spanish."

## Overview

This feature adds the management of environments to the interactive workspace. Users create, edit, rename, and delete
environments without a text editor. The workspace also remembers the last environment of each collection.

These terms have one meaning in this document:

- **Environment**: A named set of variables of one collection. Each environment is one file in `environments/`.
- **Active environment**: The environment that supplies the variables of each send and each run.
- **Environment selector**: The dialog that shows the environments of the collection. `F4` opens it today.
- **Environment editor**: The window that shows and changes the variables of one environment. It opens from the
  environment selector.
- **Plain variable**: A variable with its value in the environment file.
- **Secret variable**: A variable with a secret mark. The environment file contains its name, but not its value.
- **Secret value**: The value of a secret variable.
- **Secret file**: The file with the secret values of an environment. The environment file can name it. Without this
  name, it is the file `.env` in the collection root. It is not an OpenCollection file.
- **Own secret file**: A secret file with the name `.env.<environment>` in the collection root that the environment file
  names.
- **Credential name**: A name that contains `secret`, `password`, `token`, or `key`, or the name `client_assertion`.
  Uppercase and lowercase are equal.
- **Remembered environment**: The environment that the workspace selects at the next start with the same collection.
- **Mask**: To show the fixed marker `[REDACTED]` in the place of a secret value.

"Feature 001" to "feature 006" are the specifications in the directories `specs/001-*` to `specs/006-*`.

### In Scope

- Create, rename, and delete environments in the workspace
- Add, change, disable, and remove the variables of an environment
- Secret variables, with their values outside the collection files
- Selection of a new environment immediately after its creation
- A remembered environment for each collection
- Keyboard and mouse operation of all these tasks
- Secret values in the secret file, with a check that Git ignores this file
- Translations of all new texts
- User documentation about environments and secret values

### Out of Scope

- Variables of the collection, of folders, and of requests
- Client certificates of an environment
- Creation of value variants and selection of a different variant
- Inheritance between environments and external secret managers
- Duplication, import, and export of environments
- Encryption of the secret file
- Changes to the headless run command, except for a missing own secret file (FR-059)
- Synchronization of environments between computers

## Clarifications

### Session 2027-01-01

- Q: Where does the workspace keep a secret value that the user types in the environment editor? → A: In the secret file
  of the environment, and only if Git ignores this file. If Git does not ignore it, the workspace offers to add it to
  `.gitignore` (FR-023, FR-046 to FR-052).
- Q: What happens when two environments have a secret variable with the same name and get different values? → A: Each
  environment that the workspace creates has its own secret file, for example `.env.dev`. Its values are thus always
  separate (FR-053 to FR-055).
- Q: Where does the environment editor open: in a window above the workspace, or in the panel of the request? → A: In a
  window above the workspace. The open request stays as it is, also with unsaved edits (FR-056, FR-057).
- Q: What happens to the secret file when the user deletes its environment? → A: The permission dialog asks. The default
  deletes only the environment. The other choice also deletes the own secret file (FR-005, FR-058).
- Q: What happens when the own secret file of an environment does not exist, for example after a clone or in CI? → A: It
  counts as an empty file, also in the headless run. This changes FR-118 of feature 001 (FR-059).
- Q: Which additions from the technical plan apply? → A: All of them. They are in FR-006, FR-021, FR-055, FR-060,
  FR-061, and in the edge cases.
- Q: Can the user permit the write of a secret value if the Git status is not available? → A: No. Git can already track
  the file, and the constitution does not permit such a write (FR-049).
- Q: What happens to a secret value that is already in an environment file? → A: The next save moves it to the secret
  file. A rename refuses this environment until then (FR-020).

## User Scenarios & Testing *(mandatory)*

The priority shows the importance of each story.

### User Story 1 - Create and Use an Environment (Priority: P1)

As a developer, I want to create an environment with variables in the workspace so that I can use the same request
against different servers.

**Why this priority**: Without this story, a new user must know the file format before they can use a variable.

**Independent Test**: Open a collection without environments. Create the environment `dev` with the variable `host`.
Send a request that uses `{{host}}`, and examine the address that the server receives.

**Acceptance Scenarios**:

1. **Given** a collection without environments, **When** the user opens the environment selector, **Then** it tells how
   to create the first environment.
2. **Given** the open selector, **When** the user creates an environment with a valid name, **Then** the workspace
   creates its file and its secret file. It makes this environment active and opens the environment editor.
3. **Given** the open editor, **When** the user adds a variable and saves, **Then** the file contains the variable. The
   next send uses its value.
4. **Given** an environment with the name `dev`, **When** the user creates a different one with this name, **Then** the
   workspace shows a translated error. It changes no file and keeps the typed name.
5. **Given** an active environment, **When** the user looks at the status bar, **Then** it shows the name of this
   environment.

---

### User Story 2 - Edit the Variables of an Environment (Priority: P1)

As a developer, I want to change the variables of an environment so that I can correct an address without a different
program.

**Why this priority**: Values change frequently. An environment that users cannot correct has little value.

**Independent Test**: Open an environment file with comments, a disabled variable, and a field that the workspace does
not know. Change one value, save, and compare the file with its old content.

**Acceptance Scenarios**:

1. **Given** an environment with variables, **When** the user opens the editor, **Then** it shows each variable with its
   name, value, and state. The sequence is equal to the one of the file.
2. **Given** the open editor, **When** the user changes one value and saves, **Then** only this value changes in the
   file.
3. **Given** a variable, **When** the user disables it and saves, **Then** the next send does not use it. The file keeps
   its value.
4. **Given** unsaved edits, **When** the user closes the editor, **Then** the workspace asks the user to save, discard,
   or continue.
5. **Given** two enabled variables with the same name, **When** the user saves, **Then** the workspace shows a
   translated error with the name. It writes no file.
6. **Given** a request with unsaved edits, **When** the user changes an environment and closes the editor, **Then** the
   request still has its edits. One key sends it.

---

### User Story 3 - Use Secret Variables Safely (Priority: P1)

As a developer, I want to mark a variable as secret so that I can share the collection in Git without my credentials.

**Why this priority**: A credential in a Git history is hard to remove. The safe method must be the easy method.

**Independent Test**: Create a secret variable with a known value and send a request that uses it. Search for the value
in each collection file, in the log, and on each screen.

**Acceptance Scenarios**:

1. **Given** the open editor, **When** the user adds a secret variable and saves, **Then** the environment file contains
   its name and its secret mark. It does not contain the value.
2. **Given** a secret variable with a value, **When** the editor shows it, **Then** the value is masked. The action that
   shows secrets makes it visible.
3. **Given** a plain variable with a value, **When** the user marks it as secret and saves, **Then** the environment
   file does not contain the value.
4. **Given** a plain variable with a credential name and a literal value, **When** the user saves, **Then** the
   workspace offers to mark it as secret. The user can also keep it plain.
5. **Given** a secret variable without a value, **When** the editor shows it, **Then** it tells that the value is
   missing and how to supply it.
6. **Given** a secret file that Git ignores, **When** the user types a secret value and saves, **Then** the secret file
   contains the value. The next send uses it.
7. **Given** a secret file that Git does not ignore, **When** the user saves a secret value, **Then** the workspace
   offers to correct `.gitignore`. Without this permission, it writes no value.
8. **Given** the environments `dev` and `prod` from the workspace, **When** the user changes the secret of `dev`,
   **Then** the value in `prod` does not change.
9. **Given** a clone without the secret file of `dev`, **When** the user sends a request that uses only plain variables,
   **Then** the send works. A request that uses a secret variable fails, and the error shows the name of the variable.
10. **Given** an environment file that already contains a secret value, **When** the user saves a change, **Then** the
    secret file contains this value. The environment file does not contain it.
11. **Given** a repository whose Git status is not available, **When** the user saves a secret value, **Then** the
    workspace writes no file. It shows a translated error and keeps the edits.

---

### User Story 4 - Continue with the Last Environment (Priority: P2)

As a developer, I want the workspace to start with the environment that I used before so that I do not select it each
time.

**Why this priority**: It removes one step from each start. Users can work without it, because they can select an
environment.

**Independent Test**: Select different environments in two collections. Close the workspace, open each collection again,
and read the status bar.

**Acceptance Scenarios**:

1. **Given** a collection with the selected environment `dev`, **When** the user opens this collection again, **Then**
   `dev` is active.
2. **Given** two collections with different remembered environments, **When** the user changes between them, **Then**
   each collection gets its own environment.
3. **Given** a remembered environment `dev`, **When** the user starts the workspace with the option for `prod`, **Then**
   `prod` is active. The next start without the option uses `dev`.
4. **Given** a remembered environment that no longer exists, **When** the user opens the collection, **Then** the
   workspace starts without an environment. It shows a translated notice with the name.
5. **Given** a user who selects "no environment", **When** they open the collection again, **Then** no environment is
   active.

---

### User Story 5 - Rename and Delete an Environment (Priority: P3)

As a developer, I want to rename and delete environments so that the list stays correct.

**Why this priority**: Users need these tasks less frequently, and a file manager can do them.

**Independent Test**: Rename the active environment and send a request. Then delete this environment, and examine the
files and the status bar.

**Acceptance Scenarios**:

1. **Given** an active environment, **When** the user renames it, **Then** it stays active under the new name. Its
   variables do not change.
2. **Given** an environment, **When** the user deletes it, **Then** the workspace asks for permission and shows the name
   and the number of variables.
3. **Given** the active environment, **When** the user deletes it, **Then** no environment is active. The values of the
   old session are not available.
4. **Given** a new name that is already in use, **When** the user renames an environment, **Then** the workspace shows a
   translated error. It changes no file.
5. **Given** an environment with its own secret file, **When** the user deletes it with the default choice, **Then** the
   secret file stays. With the other choice, both files disappear.

### Edge Cases

- **Folder without a collection file**: Users can also create environments there. The workspace creates no collection
  file.
- **No `environments` directory**: The first new environment creates it.
- **Name that is not permitted, for example with a path separator or only spaces**: The workspace shows a translated
  error. It does not change the typed name automatically.
- **Two names that differ only in uppercase and lowercase**: The workspace refuses the second name, because some systems
  cannot keep both files.
- **Damaged environment file**: The selector shows the error mark. The user can rename and delete the file, but the
  editor does not open it. A damaged file never stops the work with other environments.
- **File that a different program changed**: A save shows the conflict, as a save of a request does. It never replaces
  the newer content without permission.
- **Save that deletes comments**: The workspace asks for permission, as a save of a request does.
- **Value with variants**: The editor shows the selected value and keeps all variants. Users cannot change this value
  there, and they cannot mark this variable as secret.
- **Secret value with a variable, for example `{{host}}`**: The application uses the text as it is. The workspace shows
  a notice, because it does not replace the variable.
- **Unknown fields, certificates, and unsupported options**: A save keeps them unchanged.
- **Environment from a start option with a path outside the collection**: The editor does not change this file. The
  workspace does not remember it.
- **Secret value that is already in an environment file**: The editor masks it and shows a warning. The next save moves
  it to the secret file (FR-020). A value with variants cannot move. The save then shows a translated error and writes
  no file.
- **Two environments from a different tool with the same secret file**: They share the values with equal names. The
  editor tells this before the save.
- **Secret file that does not exist, for example after a Git clone**: The file counts as empty (FR-059). If the
  environment has an enabled secret variable, the workspace shows a translated message with the file name. It offers to
  create the file. It does not use the values of a different file.
- **New environment whose own secret file already exists**: The environment uses this file with its old values. The
  workspace tells this to the user.
- **Removed or renamed secret variable**: The old entry stays in the secret file, because requests can also use it. A
  renamed variable gets a copy of the value.
- **Secret value that the secret file cannot contain**: The workspace shows a translated error and writes no file.
- **Secret file outside the collection**: The access rules of feature 001 apply. Without permission, the workspace does
  not write the value.
- **Secret value that the secret file and the process environment both supply**: The existing sequence applies. The
  editor tells which source supplies the value, but it does not show the value.
- **Long or hostile text in a name or a value**: The workspace shows it without control characters, and the layout stays
  correct.
- **Large environment**: The editor draws only the visible rows.
- **Link in the `environments` directory to a file outside the collection**: The workspace does not change the target.
- **Storage of the remembered environments that cannot be written**: The selection still applies to the session. The
  workspace shows one warning.

## Requirements *(mandatory)*

### Functional Requirements

Create, rename, and delete:

- **FR-001**: Users MUST be able to create an environment in the workspace with a name.
- **FR-002**: After the create, the new environment MUST be active, and the environment editor MUST open.
- **FR-003**: Users MUST be able to rename an environment. A rename MUST change the file name and the name in the file.
  If the environment file names its own secret file, the rename MUST also change this name as FR-055 says. It MUST keep
  all other content.
- **FR-004**: Users MUST be able to delete an environment. The workspace MUST ask for permission before each delete.
- **FR-005**: The permission dialog MUST show the name and the number of variables. Its default choice MUST delete only
  the environment and keep the secret file.
- **FR-058**: The dialog MUST also offer to delete the own secret file. It MUST tell that these values cannot come back.
  It MUST NOT offer this choice if a different environment uses the file.
- **FR-006**: A name MUST NOT be empty, contain a path separator, or contain a control character. A name MUST be unique
  in the collection, without regard to uppercase and lowercase. The workspace MUST also refuse each name that a file
  cannot have on Linux, macOS, or Windows, for example `CON` or a name with `:`.
- **FR-007**: Create and rename MUST NOT overwrite an existing file.
- **FR-008**: These actions MUST NOT change files outside the collection. This rule also applies to links.
- **FR-009**: The environment selector MUST show how to create an environment. If the collection has none, it MUST also
  explain the purpose of an environment in one sentence.

Variables:

- **FR-010**: Users MUST be able to add, rename, change, disable, enable, and remove a variable.
- **FR-011**: The editor MUST show the variables in the sequence of the file. A new variable MUST be the last one.
- **FR-012**: A save MUST change only the edited variables, except for the move of a secret value (FR-020). It MUST keep
  the sequence, the unknown fields, and the unsupported options.
- **FR-013**: A variable name MUST NOT be empty. An environment MUST NOT get two enabled variables with the same name.
- **FR-014**: A value MUST accept variables, for example `{{host}}/v1`. The editor MUST show the typed text and not the
  result.
- **FR-015**: A saved change of the active environment MUST apply to the next send and the next run. It MUST NOT delete
  the captured values and the cookies of the session.
- **FR-016**: The workspace MUST ask the user before it discards unsaved edits of an environment. This rule applies to
  the close of the editor and to quit.
- **FR-017**: The rules of feature 004 for write conflicts and for comments MUST also apply to environment files.
- **FR-056**: The environment editor MUST open in a window above the workspace. The open request, its unsaved edits, and
  its response MUST NOT change.
- **FR-057**: When the editor closes, the focus MUST return to the panel that had it before. While the editor is open,
  the workspace MUST NOT start a send or a run.
- **FR-018**: The editor MUST show an unsaved change with the same mark as the request editor.

Secret variables:

- **FR-019**: Users MUST be able to mark a variable as secret and to remove this mark.
- **FR-020**: The workspace MUST NOT write a secret value to an environment file or to a different OpenCollection file.
  If an environment file already contains a secret value, the next save MUST move it to the secret file. If the value
  cannot move, the save MUST write no file and show an error. A rename MUST refuse such an environment with an error.
- **FR-021**: When users mark a plain variable as secret, the next save MUST move its value from the environment file to
  the secret file. A variable with variants MUST NOT get the mark.
- **FR-022**: When users remove the secret mark, the value MUST become empty. The workspace MUST NOT copy the secret
  value to the environment file.
- **FR-023**: Users MUST be able to type a secret value in the environment editor. A save MUST write it to the secret
  file of the environment.
- **FR-046**: In a Git repository, the workspace MUST write a secret value only if Git ignores the secret file.
- **FR-047**: If Git does not ignore the secret file, the workspace MUST offer to add it to the `.gitignore` file of the
  collection. If the user refuses, the workspace MUST NOT write the value. It MUST keep the edits.
- **FR-048**: If Git already tracks the secret file, the workspace MUST NOT write the value. It MUST tell the user to
  remove the file from Git first.
- **FR-049**: Outside a Git repository, the workspace MUST write the value without this check. If it cannot get the Git
  status, it MUST NOT write the value. It MUST show an error and keep the edits.
- **FR-050**: A write of the secret file MUST change only the entry of the edited variable. It MUST keep all other lines
  and comments. A new secret file MUST be readable only by its owner, if the system supports this.
- **FR-051**: The workspace MUST write the secret file before the environment file. An error in one of the two writes
  MUST NOT lose a value.
- **FR-053**: Each environment that the workspace creates MUST have its own secret file with the name
  `.env.<environment>`. The environment file MUST name this file. The create MUST NOT change an existing secret file.
- **FR-054**: While an environment with its own secret file is active, the application does not read the common file
  `.env`. The editor MUST show the name of the secret file that applies.
- **FR-055**: A rename MUST also rename the own secret file, if no other environment uses it. The environment file MUST
  then name the new file. If the own secret file does not exist, the environment file MUST also get the new name. If the
  secret file contains a value, the rules FR-046 to FR-049 MUST also apply to its new name.
- **FR-059**: If the own secret file of an environment does not exist, the application MUST use it as an empty file.
  This rule also applies to the headless run. A different missing secret file MUST give an error, as in feature 001.
- **FR-060**: If a secret value contains a variable, the workspace MUST tell the user that it does not replace this
  variable.
- **FR-052**: An environment from a different tool keeps its secret file. If a different environment uses the same entry
  of this file, the editor MUST tell this before the save.
- **FR-024**: The editor MUST mask secret values. The action that shows secrets in the request editor MUST also work
  here, and it MUST apply only to the selected environment.
- **FR-025**: The editor MUST show for each secret variable if a value is available and which source supplies it.
- **FR-026**: If a plain variable has a credential name and a literal value, a save MUST offer to mark it as secret.
  Users MUST be able to keep it plain. After one of these two answers, the workspace MUST NOT ask again for this
  variable in the session. A cancel is not an answer, so the next save MUST ask again.
- **FR-027**: The workspace MUST mask a new secret value in all responses, logs, and messages before its first use.
- **FR-028**: The log MUST NOT contain the name or the value of a variable.

Active and remembered environment:

- **FR-029**: The workspace MUST remember the last environment that the user selected for each collection. "No
  environment" is also a selection.
- **FR-030**: The workspace MUST keep this information in the user directories and not in the collection. It MUST
  contain only the location of the collection and the name of the environment.
- **FR-031**: At the start and after a change of the collection, the remembered environment MUST become active.
- **FR-032**: The start option for an environment MUST have priority. It MUST NOT change the remembered environment.
- **FR-033**: If the remembered environment does not exist, the workspace MUST start without an environment. It MUST
  show a translated notice with the name.
- **FR-034**: A rename MUST also change the remembered name. A delete MUST remove it.
- **FR-035**: A rename of the active environment MUST keep the values of the session. A delete of the active environment
  MUST delete them, as a change of the environment does.
- **FR-036**: The workspace MUST keep the information of at most 200 collections. It MUST remove the oldest information
  first.
- **FR-037**: The headless run command MUST NOT use the remembered environment.

Operation:

- **FR-038**: Users MUST be able to do each task of this feature with only the keyboard. They MUST also be able to do
  each task with only the mouse, except for typed text.
- **FR-039**: A click on the environment name in the status bar MUST open the environment selector.
- **FR-061**: The first click on a row of the selector MUST only select this row. A click on the selected row MUST make
  its environment active.
- **FR-040**: The key hints and the help MUST show the keys of the selector and of the editor.
- **FR-041**: During a run, the workspace MUST NOT create, change, rename, or delete an environment. During a pull, the
  same rule applies. It MUST show a notice.
- **FR-042**: The editor and the selector MUST work in the smallest window of feature 004 and without color.
- **FR-043**: The workspace MUST draw only the visible rows of the selector and of the editor.
- **FR-044**: All new texts MUST come from the translation system. Each text MUST exist in English, Brazilian
  Portuguese, and Spanish.
- **FR-045**: The README MUST explain how to create an environment, how to use its variables, and where to keep secret
  values.

### Key Entities

- **Environment**: A name, a list of variables, and optional settings that this feature keeps unchanged. It belongs to
  one collection.
- **Variable**: A name, a value, a secret mark, and an enabled state. A secret variable has no value in the environment
  file.
- **Secret value**: The value of one secret variable, with its source. It never belongs to an OpenCollection file.
- **Remembered environment**: The location of one collection and the name of one environment, or "no environment".

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A new user creates an environment with one variable and sends a request with it in less than 2 minutes.
  They need no documentation and no different program.
- **SC-002**: A user changes one value of an existing environment and sends the request again in less than 20 seconds.
- **SC-003**: After a restart, 100 percent of the collections in the test start with the last selected environment.
- **SC-004**: In the automated tests, a known secret value is in none of these places: the OpenCollection files, the
  log, the screens with masks, and the reports.
- **SC-005**: A save of one value changes only the lines of this variable, for each environment file in the test set.
- **SC-006**: The selector and the editor react to a key in less than 100 milliseconds with 200 environments and 1,000
  variables.
- **SC-007**: Each task passes one automated test with only the keyboard and one with only the mouse.
- **SC-008**: All new texts fit in a window of 80 columns and 24 rows in the three languages.
- **SC-009**: All existing tests of features 001 to 006 pass. A test can change only if this feature changes the
  behavior that it examines.
- **SC-010**: In the automated tests, no secret value goes to a file that Git tracks or that Git can add.

## Assumptions

- The file format of environments does not change. Files of this feature also work in other OpenCollection tools.
- The name of an environment is equal to its file name without the extension, as in feature 001.
- The sequence of sources for a secret value does not change: the permitted process variables, and then the secret file.
- The remembered environment belongs to one computer and one user. Git does not share it.
- The location on disk identifies a collection. A collection that the user moves starts without a remembered
  environment.
- The user that runs the workspace has write permission for the collection.
- The workspace cannot know if a plain value is a secret. It uses the name as a sign, and the user decides.
- The editor of requests already has lists with a name, a value, and a switch. Users expect the same keys for variables.

### Dependencies

- This feature changes FR-118 of feature 001 for a missing own secret file (FR-059).
- Feature 001 supplies the environment files, the secret file, the masks, and the safe writes. It has no function that
  writes an environment file or a secret file. This feature needs these additions.
- Feature 003 supplies the Git status. It has no check for ignored files. This feature needs this addition.
- Feature 004 supplies the selector, the dialogs, the preferences, and the rules for conflicts.
- Feature 006 deletes its tokens when the environment changes. The delete of the active environment must do the same.
