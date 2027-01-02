# Feature Specification: Interactive Terminal Interface

**Feature Branch**: `004-interactive-tui`

**Created**: 2026-12-30

**Status**: Draft

**Input**: User description: "Specify the fourth feature for tui-apiman: the interactive terminal interface. This feature
lets users browse OpenCollection collections, edit requests, run requests, inspect responses, and manage Git changes
inside one interactive terminal screen."

## Overview

This feature adds an interactive workspace to the `apiman` program. The workspace is one terminal screen. Users browse a
collection, edit requests, send requests, read responses, and manage Git changes on this screen.

The workspace operates with only a keyboard. It also operates with a mouse. It stays fast with large collections and
large responses. It masks secrets and shows all text in the selected language.

These terms have one meaning in this document:

- **Workspace**: The full interactive screen for one open collection.
- **Panel**: One area of the workspace that can have the focus.
- **Send**: The action that runs the open request.
- **Mask**: To show the fixed marker `[REDACTED]` in the place of a secret value.
- **RAM limit**: The maximum number of response bytes that the application keeps in RAM.
- **Interactive build**: A build that contains the workspace.
- **Headless build**: A build that does not contain the workspace.

"Feature 001" is the specification in `specs/001-core-engine-foundation`. "Feature 002" is the specification in
`specs/002-proto-http`. "Feature 003" is the specification in `specs/003-git-cli-runner`.

### In Scope

- The workspace with the collection tree, the request editor, the response viewer, and the status bar
- Fast start that does not load the request details
- Tools that create, rename, and delete requests and folders
- Request tabs and fields that come from the metadata of each enabled protocol
- Interactive runs of one request, one folder, or one collection, with live progress and cancellation
- Response status, headers, elapsed time, size, and formatted or raw content
- Smooth scrolling through large collection trees and large responses
- Full keyboard operation, a help overlay, and mouse operation
- Edits of large request content in the external text editor of the user
- Clipboard copy of tokens, headers, and response content in local and remote terminal sessions
- A Git panel for status, file diffs, staging, commit, push, and pull
- An environment selector, secret masking, and protection against unsafe control characters
- Terminal recovery after a normal exit and after an unexpected error
- Translated labels, menus, help text, and errors in English, Brazilian Portuguese, and Spanish
- English as the default language
- Optional inclusion of the workspace, so that headless builds omit it fully

### Out of Scope

- GraphQL, gRPC, and WebSocket protocol support
- The legacy `.bru` file format
- Request scripts and custom plugins
- cURL import, OpenAPI import, and data-driven test runs
- User accounts, cloud sync, and telemetry
- Release installers and distribution packages
- Tools that move or sort requests and folders
- Tools that rename or delete collections
- Edits of environment files, assertions, and variable captures
- Several open requests at the same time
- Git branch changes, merge conflict edits, history views, and stash operations

## Clarifications

### Session 2026-12-30

- Q: Should users be able to create, rename, and delete requests and folders inside the workspace in this feature? → A:
  Yes. Users can create, rename, and delete both requests and folders.
- Q: Which languages should the workspace include when this feature is finished? → A: English, Brazilian Portuguese, and
  Spanish.
- Q: When a user copies a masked value, what should go to the clipboard? → A: The real value. The screen continues to
  show the mask.
- Q: After a run of a folder or a collection, should users be able to open the response body of each request? → A: Yes.
  The workspace keeps the bodies of all requests until the next run, with a total size limit.
- Q: Should users be able to keep several requests open at the same time, each with its own unsaved edits? → A: No. The
  workspace has one open request. A switch with unsaved edits asks the user to save, discard, or cancel.
- Q: Should the workspace start when `TERM` is `dumb`? → A: Yes, without colors. Only a missing interactive terminal
  prevents the start.
- Q: Which method does the automatic clipboard mode use in a tmux session? → A: The remote-compatible method. If the
  tmux settings block it in a local session, the mode uses the local method.
- Q: Can an existing test change when the start without a command opens the workspace? → A: Yes. The test of the help
  without a command applies only to headless builds.
- Q: Where does a new request appear when a different item of the folder has no sequence number? → A: The new request
  also gets no sequence number. Its file name selects its position. The other files do not change.

### Session 2026-12-31

- Q: The first manual test found that the screen is hard to read, and that the key for a new request is not visible.
  How should the screen change? → A: Use more colors to separate the fields and the areas, with the project `tiriva` of
  the same author as the visual reference. The keys of the current panel are always visible (FR-112 to FR-117).
- Q: A server can send a token or a password of the request back. The response then shows it. Should the application
  mask it? → A: Yes, in the workspace and in the reports of the run command (FR-118).
- Q: A click on the method or on the body type shows the next value, but not the possible values. How should a choice
  work? → A: It opens a list of all values, and the user selects one (FR-119).
- Q: Can users create a collection in the workspace? The first scope did not include it. → A: Yes. Users type the folder
  of the new collection. A folder that has requests but no `opencollection.yml` file can also become one (FR-120).
- Q: A collection with only folders at its root gives no way to create an item in the root, because a folder is always
  selected. How can users select the root? → A: The first row of the tree is the root, with the name of the collection
  (FR-095, FR-096).

## User Scenarios & Testing *(mandatory)*

The story numbers follow the user description. The priority shows the importance of each story.

### User Story 1 - Browse Large Collections Quickly (Priority: P1)

As a user, I want to open a large collection quickly so that I can find requests without waiting.

**Why this priority**: Users must open a collection before they can do other work. Fast start is also the main
difference from desktop API clients.

**Independent Test**: Open a collection with 500 request files. Select one request, edit it, and save it. No network is
necessary.

**Acceptance Scenarios**:

1. **Given** a collection with 500 request files, **When** the user opens the workspace, **Then** the tree appears in
   the time limit of SC-001.
2. **Given** the collection tree, **When** the user selects one request, **Then** the application loads only that
   request.
3. **Given** an edited request, **When** the user saves it, **Then** the application replaces the file in one safe step.
   The unsaved indicator disappears.
4. **Given** an edited request, **When** the user selects a different request, **Then** the workspace asks the user to
   save, discard, or cancel.
5. **Given** a request file that changed on disk, **When** the user saves an edit, **Then** the workspace asks the user
   to reload, overwrite, or cancel.
6. **Given** a selected folder, **When** the user creates a request with a name and a protocol, **Then** the new request
   appears in that folder. The editor opens it.
7. **Given** a folder with requests, **When** the user deletes it, **Then** the workspace shows the number of requests
   and asks for permission first.

---

### User Story 2 - Operate Everything With Keyboard or Mouse (Priority: P2)

As a user, I want full keyboard and mouse control so that I can work comfortably in any terminal setup.

**Why this priority**: Each story includes its own keyboard actions. This story adds the mouse, the help overlay, and
the proof that all actions have a key.

**Independent Test**: Complete the same set of tasks two times. Use only the keyboard first, and then use the mouse.

**Acceptance Scenarios**:

1. **Given** any workflow in the workspace, **When** the user uses only the keyboard, **Then** the user completes every
   task.
2. **Given** the same workspace, **When** the user clicks a tab, a tree item, or a button, **Then** the workspace does
   the action of that item.
3. **Given** a panel with more content than its height, **When** the user turns the mouse wheel above it, **Then** only
   that panel scrolls.
4. **Given** a user who forgets a shortcut, **When** the user opens the help overlay, **Then** all active shortcuts
   appear.
5. **Given** a text field in edit mode, **When** the user types or pastes letters, **Then** the letters go into the
   field. They do not start shortcuts.
6. **Given** a user who does not know the keys, **When** the workspace opens a collection, **Then** the screen shows the
   key for a new request. A click on that hint opens the name dialog.
7. **Given** a terminal with colors, **When** the user looks at the workspace, **Then** the panel with the focus, the
   fields, the lists, and the response each have a different surface color.

---

### User Story 3 - Send Requests and Inspect Large Responses (Priority: P1)

As a user, I want to send requests and read responses smoothly so that I can debug APIs directly in the terminal.

**Why this priority**: This is the primary function of an API client.

**Independent Test**: Send requests to a local mock server that gives fast, slow, large, and binary responses.

**Acceptance Scenarios**:

1. **Given** a loaded request and an active environment, **When** the user starts Send, **Then** the workspace continues
   to accept input during the wait.
2. **Given** a slow request in progress, **When** the user cancels it, **Then** the request stops. The workspace shows
   the cancelled status.
3. **Given** a response above the RAM limit, **When** the user scrolls through it, **Then** the scroll stays smooth. The
   RAM use stays bounded.
4. **Given** an enabled protocol, **When** the user opens a request of that protocol, **Then** the editor shows the tabs
   and fields of that protocol.
5. **Given** a folder with many requests, **When** the user runs it, **Then** each result appears immediately after its
   request ends.
6. **Given** a request with unsaved edits, **When** the user starts Send, **Then** the application sends the edited
   values. The file on disk does not change.
7. **Given** a sent request that captured a token, **When** the user sends a second request, **Then** the second request
   can use the token.
8. **Given** a completed collection run, **When** the user selects one result, **Then** the response viewer shows the
   headers, body, and assertion results of that request.

---

### User Story 4 - Edit Externally and Copy Across Local or Remote Sessions (Priority: P2)

As a user, I want external editing and reliable copy actions so that I can handle large payloads and remote terminals
easily.

**Why this priority**: Users can complete the primary workflow without these functions. The functions save much time
with large payloads.

**Independent Test**: Edit a body with a test editor program. Copy a header in a local session and in a remote session.

**Acceptance Scenarios**:

1. **Given** a large request body, **When** the user starts external editing, **Then** the external text editor opens
   with the current text.
2. **Given** an external text editor that closes without an error, **When** the workspace returns, **Then** the request
   editor shows the updated text. The terminal operates normally.
3. **Given** a response value or a header, **When** the user copies it, **Then** the clipboard receives the text one
   time. The result is the same in local and remote sessions.
4. **Given** a masked token, **When** the user copies it, **Then** the clipboard receives the real value. The screen
   continues to show the mask.

---

### User Story 5 - Manage Collection Changes With Git Inside the Workspace (Priority: P3)

As a user, I want a built-in Git panel so that I can review diffs and share collection updates without leaving the
workspace.

**Why this priority**: Git workflows are part of the MVP. Users can also use Git in a different terminal until this
story is complete.

**Independent Test**: Use a temporary repository with a local remote. Stage, commit, push, and pull from the Git panel.

**Acceptance Scenarios**:

1. **Given** a collection inside a Git repository, **When** the user opens the Git panel, **Then** the staged, unstaged,
   and untracked files appear.
2. **Given** a modified file in the Git panel, **When** the user selects it, **Then** the file diff appears as safe
   text.
3. **Given** staged files and a commit message, **When** the user commits, **Then** Git records one commit. The file
   lists change immediately.
4. **Given** a configured remote repository, **When** the user pushes or pulls, **Then** the workspace accepts input
   during the operation. It shows a clear result at the end.
5. **Given** a pull that changes request files, **When** the pull ends, **Then** the collection tree shows the new
   content. The selected item stays selected if it still exists.

---

### User Story 6 - Stay Safe and Recover Cleanly From Errors (Priority: P1)

As a user, I want protected secrets, safe rendering, and clean crash recovery so that untrusted data never breaks my
terminal.

**Why this priority**: A visible secret or a damaged terminal causes immediate harm. Later stories must build on these
rules.

**Independent Test**: Open a hostile test collection, and then force an application error. Examine the screen, the log
file, and the terminal state.

**Acceptance Scenarios**:

1. **Given** sensitive headers or secret variables, **When** the workspace shows previews or writes logs, **Then** those
   values stay masked.
2. **Given** untrusted text with terminal control characters, **When** the workspace shows it, **Then** the characters
   appear as visible escaped text. The layout does not change.
3. **Given** an unexpected application error, **When** the application stops, **Then** the terminal returns to its
   normal display and input mode. The error text is readable.
4. **Given** a masked value, **When** the user turns on the visibility of secrets, **Then** the value appears. It is
   masked again when the user turns off the visibility or opens a different item.

---

### User Story 7 - Use the Interface in a Preferred Language (Priority: P3)

As a user, I want localized menus and error messages so that I can understand the workspace in my language.

**Why this priority**: English text is sufficient for the first users. All text must still come from the translation
system from the start.

**Independent Test**: Start the workspace in each supplied language. Then use a test language that has some missing
entries. Examine the visible text.

**Acceptance Scenarios**:

1. **Given** a selected language, **When** the workspace opens, **Then** the menus, tabs, buttons, status text, and help
   text use that language.
2. **Given** a missing translation entry, **When** the workspace shows that label, **Then** the English text appears.
3. **Given** a language that is not available, **When** the workspace opens, **Then** the text is in English. The status
   bar shows a warning.
4. **Given** an open workspace, **When** the user selects Brazilian Portuguese or Spanish as the preference, **Then**
   the next start uses that language.

---

### Edge Cases

Screen and terminal:

- **Very small terminal window**: Below 60 columns or 16 rows, the workspace shows only a clear resize message. It
  returns to the normal layout when the window is large enough.
- **Terminal resized during use**: The workspace draws all panels again for the new size. It keeps the focus, the
  selection, and the edits.
- **No interactive terminal**: The input or the output is not a terminal, for example a pipe. The application shows a
  translated error and does not start the workspace.
- **Terminal type `dumb`**: The workspace starts and uses no colors.
- **Termination signal or closed terminal**: The application stops the active work, restores the terminal, and deletes
  its temporary files.

Collections and requests:

- **No collection in the start directory**: The workspace shows a translated message with the path and the way to open a
  collection.
- **Empty collection**: The workspace opens with an empty tree and a translated message.
- **Damaged request file**: The tree shows an error mark on that item. All other items stay available.
- **Request file deleted outside the application**: A reload or a save shows a translated warning. The edits stay in the
  editor. The user can write the file again.
- **File with YAML comments**: A save that deletes comments needs a confirmation from the user.
- **Protocol not in the build**: The editor shows a notice about the unsupported protocol. The user can continue to
  browse the collection.
- **Exit with unsaved edits**: A prompt lets the user save, discard, or cancel the exit.
- **Name already in use**: A create or a rename shows a translated error. No existing file changes.
- **Name with characters that a file name cannot contain**: The name stays visible as the user typed it. The file gets a
  safe name.
- **Folder with other files**: The confirmation for a delete also shows the number of files that are not requests.
- **Delete of a request with unsaved edits**: The confirmation tells the user that the edits are lost.
- **Literal secret in a save**: The workspace shows a translated error and keeps the edits. The user can use a variable
  in its place, or send the request without a save.
- **Save fails**: The workspace shows the error and keeps the edits. The file on disk stays intact.

External text editor:

- **Editor not configured or not found**: The workspace stays intact and shows a translated error.
- **Editor exits with an error code**: The workspace keeps the previous body text and tells the user.
- **Request without a text body**: The workspace shows a translated notice and does not start the editor.
- **Editor gives text that is not valid**: The workspace keeps the previous body text and shows a translated error.
- **Run in progress during external editing**: The run continues. The workspace shows the result after the editor
  closes.

Responses:

- **Binary response**: The viewer shows the size and a notice about binary content. It does not show the bytes.
- **Response above the RAM limit**: The user can scroll to the end of the response. No temporary file remains after the
  application closes.
- **Response with one very long line**: The viewer shows only the visible part. The scroll stays smooth.
- **Empty response body**: The viewer shows the status, the headers, and a translated notice about the empty body.
- **Run with more response data than the total limit**: The run continues. The results without a body show a translated
  notice.
- **Full disk during a large response**: The run ends with a translated error. The workspace stays available.

Git and clipboard:

- **Push or pull fails because of authentication or the network**: The Git panel shows the sanitized error. The
  workspace does not wait for a password prompt.
- **Pull finds a conflict**: The Git panel lists the files with a conflict. It tells the user to resolve the conflict
  with a different Git tool.
- **Pull with unsaved edits**: The workspace asks the user to save, discard, or cancel before the pull starts.
- **Branch without a remote branch**: Push and pull show a translated message about the missing configuration.
- **Unsafe control sequences in folder names or headers**: The workspace shows escaped text and keeps the layout.
- **Clipboard not available**: The workspace shows a translated notice and continues.
- **Text too large for the remote clipboard**: The workspace shows a translated notice. It does not copy incomplete
  text.

## Requirements *(mandatory)*

### Functional Requirements

FR-001 to FR-051 keep the numbers of the user description.

#### Workspace Layout and Navigation

- **FR-001**: An interactive build MUST open the workspace when the user starts the application without a command.
- **FR-002**: The workspace MUST NOT change the behavior of the headless run command. This rule includes its output and
  its exit codes. The mask of FR-118 and the languages of FR-102 are the exceptions for the output.
- **FR-003**: The workspace MUST show four main areas: the collection tree, the request editor, the response viewer, and
  the status bar.
- **FR-004**: The status bar MUST show the collection name, the active environment name, and the current status message.
- **FR-005**: Users MUST be able to move the focus between panels with keyboard shortcuts and with mouse clicks.
- **FR-006**: Users MUST be able to change the width of the collection tree. Users MUST also be able to hide and show
  it.
- **FR-007**: The panel with the focus MUST have a clear indicator. The indicator MUST stay readable without color.

#### Collection Browsing and Request Editing

- **FR-008**: When a collection opens, the application MUST load only the tree and the basic names.
- **FR-009**: The application MUST load the full details of a request only when the user selects that request or runs
  it.
- **FR-010**: The workspace MUST build the editor tabs and fields from the metadata of each enabled protocol. A new
  protocol MUST NOT need a change in the workspace.
- **FR-011**: The editor MUST show a clear translated message when the build does not include the protocol of a request.
- **FR-012**: Users MUST be able to edit request fields, headers, parameters, and body text in the workspace.
- **FR-013**: A modified request MUST have an unsaved indicator until the user saves the request or discards the edits.
- **FR-014**: The workspace MUST warn the user before it discards unsaved edits. This rule applies when the user selects
  a different request, creates a request, opens a different collection, or quits.
- **FR-015**: Users MUST be able to select the active environment from the environments of the collection.
- **FR-016**: Users MUST be able to open the current request body in their external text editor. If the request shows
  several text bodies, the selected one MUST open. Without a selected one, the first one MUST open.
- **FR-017**: The workspace MUST release the screen and the keyboard while the external text editor runs. It MUST
  restore the workspace when the editor closes.

#### Request Execution and Response Inspection

- **FR-018**: The workspace MUST accept keyboard and mouse input while a request, a folder, or a collection runs.
- **FR-019**: The workspace MUST show a progress indicator during a run. For a folder or a collection, it MUST show the
  completed count and the total count.
- **FR-020**: Users MUST be able to cancel an active run at any time. The workspace MUST keep the results of the
  completed requests.
- **FR-021**: The response viewer MUST show the status, elapsed time, size, headers, body, and assertion results.
- **FR-022**: The workspace MUST draw only the visible part of a large tree and a large response body.
- **FR-023**: A response above the RAM limit MUST stay readable from temporary disk storage. The application MUST NOT
  load the full response into RAM.
- **FR-024**: Users MUST be able to search for text in the response body. Users MUST be able to go to the next match and
  the previous match.
- **FR-025**: The viewer MUST show a summary with the size and the content type when a response contains binary data.

#### Keyboard, Mouse, and Clipboard Operation

- **FR-026**: Users MUST be able to complete every workspace action with only the keyboard.
- **FR-027**: The same keys MUST do the same navigation in all panels. The keys MUST cover these actions:
  - Move up, down, left, and right
  - Change the tab
  - Send, save, and quit
- **FR-028**: The help overlay MUST list all active keyboard shortcuts and navigation controls.
- **FR-029**: Mouse clicks MUST operate tabs, tree items, buttons, the environment selector, and panels.
- **FR-030**: The mouse wheel MUST scroll the collection tree, the request editor, the response viewer, and the Git
  panel.
- **FR-031**: Users MUST be able to copy a selected value, a header, or response text to the clipboard.
- **FR-032**: Clipboard copy MUST operate in local terminal sessions and in remote terminal sessions.
- **FR-033**: Users MUST be able to select the clipboard mode as a preference. The modes are automatic, local-only, and
  remote-compatible.
- **FR-034**: Each copy action MUST write to the clipboard through only one method.

#### Integrated Git Panel

- **FR-035**: The workspace MUST supply a Git panel when the open collection belongs to a Git repository.
- **FR-036**: The Git panel MUST show the current branch name and the staged, unstaged, and untracked files.
- **FR-037**: Users MUST be able to see the diff of each modified file in the Git panel.
- **FR-038**: Users MUST be able to stage files, unstage files, enter a commit message, and create a commit.
- **FR-039**: Users MUST be able to pull from and push to the configured remote repository.
- **FR-040**: The workspace MUST accept input while a Git action runs. After a Git action that changes files, it MUST
  refresh the collection tree.
- **FR-041**: The workspace MUST show a clear translated message when the collection has no Git repository. The same
  rule applies when Git is not available.

#### Safety, Diagnostics, and Internationalization

- **FR-042**: The workspace MUST mask sensitive headers and secret variable values by default. This rule applies to
  response previews, request previews, and diagnostic logs.
- **FR-043**: Users MUST be able to show a masked secret temporarily with an explicit action.
- **FR-044**: The workspace MUST neutralize unsafe control characters in all untrusted text before it shows the text.
  Examples are collection names, Git diffs, and responses.
- **FR-045**: The application MUST NOT write diagnostic messages to the terminal while the workspace is open.
- **FR-046**: The application MUST write diagnostic logs to a log file of the user. The workspace MUST supply a log
  viewer that the user can open.
- **FR-047**: The application MUST keep preferences, cache data, and log files in the standard user directories.
- **FR-048**: The application MUST restore the normal terminal display and input state after a normal exit. The same
  rule applies after an unexpected error or a termination signal.
- **FR-049**: Every label, menu item, dialog prompt, help entry, and error message MUST come from the translation
  system.
- **FR-050**: The workspace MUST show the English text when the active language has no entry for a text.
- **FR-051**: The workspace MUST NOT use colors when the user turns off terminal colors.

#### Added Requirements

These requirements were not in the user description. They close gaps between the description, the constitution, and
features 001 to 003. FR-095 to FR-110 and FR-112 to FR-120 come from the clarifications. FR-111 comes from the
analysis of the tasks.

Start and preferences:

- **FR-052**: Without a collection path, the workspace MUST open the collection of the current directory. It MUST use
  the collection root rules of feature 003. Users MUST be able to select a different path at the start.
- **FR-053**: At the start of the workspace, users MUST be able to use the same options as in the headless run command
  for these items:
  - The environment, variables, and `.env` files
  - Permitted process environment variables
  - Timeouts, redirect limits, and the RAM limit
  - Certificates, proxy use, cookies, and insecure TLS
- **FR-054**: The status bar MUST show a permanent warning while TLS verification is off.
- **FR-055**: Start options MUST have priority over environment variables. Environment variables MUST have priority over
  saved preferences.
- **FR-056**: Users MUST be able to save these preferences: language, clipboard mode, color use, mouse use, RAM limit,
  and total size limit of a run.
- **FR-057**: A missing or damaged preference file MUST NOT stop the start. The workspace MUST use the default values
  and show a warning for a damaged file.
- **FR-058**: Without an interactive terminal, the application MUST NOT open the workspace. It MUST show a translated
  error and return a failure exit code.

Editing and saving:

- **FR-059**: Protocol metadata MUST identify each field that contains a secret. The workspace MUST mask these fields
  without knowledge of the protocol.
- **FR-060**: Protocol metadata MUST tell when a field applies. The editor MUST show only the fields that apply to the
  current values. An example is the body type.
- **FR-061**: For each list of headers or parameters, users MUST be able to add, change, remove, enable, and disable
  entries.
- **FR-062**: A save MUST change only the edited values. All other fields and values of the file MUST stay the same.
  This rule includes fields that the editor does not show.
- **FR-063**: The workspace MUST NOT write the mask marker to a file in the place of a secret value.
- **FR-064**: If the file changed on disk after the load, the workspace MUST let the user reload, overwrite, or cancel.
- **FR-065**: If a save deletes YAML comments, the workspace MUST ask the user for permission first.
- **FR-066**: Users MUST be able to reload the collection from disk. The reload MUST keep the selection, the open
  folders, and the unsaved edits. An open request without unsaved edits MUST show the new content of its file.
- **FR-067**: The temporary file for the external text editor MUST be accessible only to the current user. The
  application MUST delete it after the editor closes.
- **FR-068**: The workspace MUST insert pasted text as text. It MUST NOT use pasted characters as shortcuts.

Runs and responses:

- **FR-069**: Send MUST use the current values in the editor, with unsaved edits. It MUST NOT write the request file.
- **FR-070**: Send MUST apply the same inherited settings, variables, and assertions as the headless run command.
- **FR-071**: A folder run or a collection run MUST use the saved files. If the open request has unsaved edits, the
  workspace MUST tell the user that the run does not include them.
- **FR-072**: Captured values and cookies MUST stay available for later runs in the same session. The workspace MUST
  delete them when the user changes the environment, opens a different collection, or quits.
- **FR-073**: The workspace MUST permit only one active run. A second run command MUST show a notice and MUST NOT stop
  the active run.
- **FR-074**: The response viewer MUST show the name of the request that produced the response.
- **FR-075**: Users MUST be able to select a formatted view or a raw view of the body. A body above the RAM limit MUST
  have only the raw view.
- **FR-076**: A search MUST NOT block input. Users MUST be able to cancel a search. A search in a body above the RAM
  limit MUST keep the RAM use bounded.
- **FR-077**: The application MUST delete the temporary files of the kept responses when the next run starts. It MUST
  also delete them at the exit.

Input and clipboard:

- **FR-078**: The workspace MUST supply arrow keys and Vim-style keys for navigation. In a text field, letter keys MUST
  only enter text.
- **FR-079**: Users MUST be able to turn off mouse use, so that the terminal can select text itself.
- **FR-080**: A copy action MUST copy the real value of a masked secret. The screen MUST continue to show the mask. The
  status message MUST tell the user that the text contains a secret. It MUST NOT show the value.
- **FR-081**: If the application cannot copy the full text, it MUST show a notice. It MUST NOT copy incomplete text.

Git:

- **FR-082**: The Git panel MUST show the changes of the full repository. A commit can thus never contain a staged file
  that the panel hides.
- **FR-083**: The Git panel MUST list files with a conflict separately. The workspace MUST NOT resolve or undo a
  conflict.
- **FR-084**: The Git panel MUST show the content of an untracked file as added text.
- **FR-085**: The workspace MUST permit only one active Git action. If the user quits during a Git action, the workspace
  MUST let the user wait or stop the action.
- **FR-086**: If the open request has unsaved edits, the workspace MUST ask the user to save, discard, or cancel before
  a pull.
- **FR-087**: Unstage MUST keep the changes in the working files.

Safety, logs, and resources:

- **FR-088**: The workspace MUST also mask known secret values in response bodies, Git diffs, error messages, and the
  log viewer. This rule also applies when a secret continues on the next visible line.
- **FR-089**: The visibility of secrets MUST turn off when the user opens a different item. It MUST be off at each
  start. It MUST NOT have an effect on logs.
- **FR-090**: The log file MUST be accessible only to the current user. It MUST have a maximum size.
- **FR-091**: Logs MUST NOT contain request bodies or response bodies.
- **FR-092**: The workspace MUST draw the screen only after an event or a state change. A progress animation MUST run
  only during the related operation.
- **FR-093**: The workspace MUST NOT start network access without an action from the user.
- **FR-094**: Headless builds MUST NOT contain any part of the workspace. The translated texts are the only exception,
  because all builds use the same translation files. Without a command, a headless build MUST keep the behavior of
  feature 003.

Create, rename, and delete:

- **FR-095**: Users MUST be able to create a request in the collection or in a folder. They MUST be able to select one
  of the enabled protocols. The new request MUST be the last item of its folder. There is one exception. If a different
  item of the folder has no sequence number, the new request MUST also have none. Its file name then selects its
  position. A create MUST NOT change other request files. The first row of the tree MUST be the collection root, so that
  users can select it also when it contains only folders.
- **FR-096**: Users MUST be able to create a folder in the collection or in a different folder.
- **FR-120**: Users MUST be able to create a collection from a folder path, also when no collection is open. A folder
  that does not exist MUST be created. A folder that exists MUST keep all its files. The name of the folder MUST become
  the name of the collection. The create MUST NOT overwrite an `opencollection.yml` file. After the create, the
  workspace MUST open the new collection. An error MUST keep the typed path.
- **FR-097**: Users MUST be able to rename a request or a folder. A rename MUST change the name in the tree and the name
  on disk. It MUST keep all other content and the unsaved edits.
- **FR-098**: Users MUST be able to delete a request or a folder. The workspace MUST ask for permission before each
  delete. The confirmation for a folder MUST show the number of files that the delete removes.
- **FR-099**: Create and rename MUST NOT overwrite an existing file or folder.
- **FR-100**: Create, rename, and delete MUST NOT change files outside the collection. This rule also applies to links.
- **FR-101**: The workspace MUST NOT permit conflicting actions at the same time. It MUST show a notice for each action
  that it does not permit. These rules apply:
  - During a run or a pull, users cannot create, rename, or delete items.
  - During a run, users cannot start a pull or change the environment.
  - During a pull, users cannot start a run.
  - During a run or a Git action, users cannot reload the collection, or open or create a different
    collection.

Languages:

- **FR-102**: The application MUST supply English (`en`), Brazilian Portuguese (`pt-BR`), and Spanish (`es`).
- **FR-103**: Each supplied language MUST have an entry for every user-facing text of the application. This rule
  includes the texts of the headless run command.
- **FR-104**: The saved language preference MUST apply only to the workspace. The headless run command MUST keep the
  language selection of feature 003.
- **FR-105**: Accents and long labels MUST NOT cause a damaged layout. The workspace MUST shorten a label that does not
  fit.

Results of a run:

- **FR-106**: After a run of a folder or a collection, users MUST be able to open the response of each request. The
  application MUST keep these responses until the next run starts.
- **FR-107**: The kept responses of a folder run or a collection run MUST have a total size limit. The default limit
  MUST be 200 MiB. Users MUST be able to change it as a preference. The limit MUST NOT apply to Send.
- **FR-108**: Above the total size limit, the application MUST first remove the oldest bodies of passed requests. It
  MUST then remove the oldest bodies of failed requests. The other results MUST stay available.
- **FR-109**: The RAM limit MUST apply to all kept bodies of one run together. The application MUST keep the other
  bodies in temporary disk storage.

Open request:

- **FR-110**: The workspace MUST have only one open request. The prompt for unsaved edits MUST let the user save,
  discard, or cancel. After a cancel, the open request and its edits MUST stay the same.

Literal secrets:

- **FR-111**: A save MUST NOT add or change a literal secret in a request file. This rule applies to each secret field
  and to each sensitive header. These rules also apply:
  - A value without a variable name, for example without `{{token}}`, is a literal secret. An empty value is not.
  - The workspace MUST show a translated error with the field name and MUST keep the edits.
  - A literal secret that is already in the file MUST NOT prevent a save of other values.
  - Send MUST accept a literal secret, because it writes no file.

Visual clarity:

- **FR-112**: With colors, each type of area MUST have its own surface color: a form, a field or a list, and received
  content. The title row of the panel with the focus MUST have a color that no other panel title has.
- **FR-113**: With 24-bit colors, each text MUST have a contrast ratio of at least 4.5 to 1 with its surface. In a
  terminal without 24-bit colors, the workspace MUST use only the 16 basic colors.
- **FR-114**: A color MUST NOT be the only sign of a state. Each colored state MUST also have a mark, a word, or a
  number. Without colors, the workspace MUST show the same texts.
- **FR-115**: A row above the status bar MUST show the most important keys of the current panel, dialog, or text field.
  The keys MUST come from the key table. A click on a hint MUST do the action of its key.
- **FR-116**: A text field in edit mode MUST show its cursor and MUST look different from a selected field. A text that
  is wider than the field MUST scroll, so that the cursor stays visible.
- **FR-117**: An empty panel MUST tell the user which key to press next.
- **FR-119**: A field or a preference with a fixed set of values, such as the method or the language, MUST show the list of all values
  when the user opens it with a key or a click. The list MUST mark the current value. The value MUST change only when
  the user selects a row. If the user can clear the field, the list MUST have a row for that. A new selection MUST
  bring the cleared content back.

Credentials of a request:

- **FR-118**: The application MUST mask the value of each secret field of a sent request in the response and in the
  reports. This rule applies to a literal value and to the value of a variable. It MUST also mask the encoded form that
  the protocol sends, for example the base64 text of basic authentication. The length of the value has no effect.

### Key Entities

- **Workspace**: The state of one interactive session. It has one open collection, one active environment, and one
  focused panel.
- **Tree item**: One folder or request in the collection tree. It has a name, a position, and an optional error mark.
- **Open request**: The request in the editor. It has the saved values, the edited values, and the unsaved indicator.
- **Protocol metadata**: The description of the tabs and fields of one protocol. It also identifies the secret fields.
- **Run**: One execution of a request, a folder, or a collection. It has a progress count, a state, and results.
- **Response view**: The visible part of one kept response. It has a scroll position, a view mode, and a search.
- **Git panel state**: The branch name, the file lists, the selected diff, and the commit message.
- **Preferences**: The saved selections of the user (FR-056).
- **Session data**: The captured values and cookies of the current session. The application never writes them to disk.
- **Log entry**: One diagnostic message with a time and a level. It contains no secret values.

## Success Criteria *(mandatory)*

### Measurable Outcomes

SC-001 to SC-010 keep the numbers of the user description.

- **SC-001**: The workspace appears in less than 200 milliseconds for a collection of 500 request files. The application
  reads no request body in this time.
- **SC-002**: Users can browse, edit, send, inspect responses, and commit Git changes with only the keyboard.
- **SC-003**: Users can navigate, change tabs, change the focus, send, and scroll with the mouse.
- **SC-004**: With a 200 MiB response, each scroll step appears in less than 100 milliseconds. The RAM use is no more
  than 10 MiB above the RAM use with a 20 MiB response.
- **SC-005**: Text from the external text editor returns without a change in 100 percent of the test cases. The terminal
  operates normally after each exit.
- **SC-006**: The terminal returns to its normal mode in 100 percent of the test cases with an unexpected application
  stop.
- **SC-007**: Tests find zero secret values in the default workspace screens and in the diagnostic logs.
- **SC-008**: Tests with hostile files, diffs, and responses find zero control characters from untrusted text on the
  screen. The layout stays correct.
- **SC-009**: Tests confirm that every visible text has an entry in English, Brazilian Portuguese, and Spanish. With an
  incomplete test language, the missing texts appear in English.
- **SC-010**: Headless builds contain zero interactive interface components. The headless program file is smaller than
  the interactive program file.
- **SC-011**: The workspace shows the effect of a key or a click in less than 100 milliseconds. This limit also applies
  during a run, a search, and a Git action.
- **SC-012**: A cancelled run stops in less than 1 second.
- **SC-013**: The workspace draws zero screens during 10 seconds without an event or an active operation.
- **SC-014**: Zero temporary files remain after a normal exit, an unexpected error, or a termination signal.
- **SC-015**: In a save test for one changed value, the Git diff contains only the lines of that value. The test uses a
  file that the application wrote before.
- **SC-016**: After a collection run with 100 MiB of response data, the RAM use for the kept bodies is at or below the
  RAM limit.
- **SC-017**: All existing tests of features 001 to 003 continue to pass. The test of the help without a command applies
  only to headless builds.
- **SC-018**: For each panel, dialog, and text field, 100 percent of the visible key hints do their action.

## Assumptions

Users and environment:

- Users have a terminal with screen control and UTF-8 text. A window of 80 columns and 24 rows shows all panels.
- The time limits apply to a release build on a typical developer computer with a local disk. The operating system has
  already read the files one time.
- The operating system or the user can stop a program without a warning. The application cannot restore the terminal or
  delete files in that case.

Scope:

- A delete is permanent. Users can get a file back only from Git or from a backup.
- The workspace opens one collection at a time. It keeps only the responses of the most recent run.
- The workspace does not watch the files on disk. Users reload the collection with an explicit action.
- A later change can add a language without a change in the workspace.
- The workspace does not read the language of the operating system. Without a selection, the language is English.
- Shortcuts are fixed in this feature. Users cannot change them.

Behavior:

- The environment variables `VISUAL` and `EDITOR` select the external text editor. `VISUAL` has priority.
- Other programs on the computer can read the clipboard. The workspace does not clear the clipboard after a copy.
- The external text editor shows the real body text, because the user starts it with an explicit action.
- Request fields show variable names and not their values. The user thus sees `{{token}}` and not the secret.
- The constitution defines the values of the clipboard mode and the standard user directories.
- The automatic clipboard mode uses the remote-compatible method in a remote session and in a tmux session. If the tmux
  settings block this method in a local session, the mode uses the local method. It also uses the local method in all
  other sessions.
- Some terminals ignore a remote clipboard request and give no answer. The workspace cannot find this failure.
- The default RAM limit stays 10 MiB (FR-024 of feature 001).
- Git actions use the time limit and the credential rules of feature 003. A password prompt is never possible.
- A search ignores the case of ASCII letters only. Users can go to the first 10,000 matches. The workspace only counts
  the other matches.
- The formatted view applies only when its text is at most 4 times the size of the body. Other bodies have the raw view.
- The external text editor and the local clipboard accept at most 32 MiB of text. The remote clipboard accepts at most
  74,994 bytes of encoded text.

Dependencies on the existing features:

- The collection run of feature 001 gives a report without the response body. The engine needs an addition for FR-021,
  FR-069, FR-070, FR-072, and FR-106.
- The Git service of feature 003 cannot unstage a file. It also gives no diff for untracked files. It needs additions
  for FR-038 and FR-084.
- The protocol metadata of feature 001 has no mark for secret fields and no rule for fields that apply. FR-059 and
  FR-060 need this addition. The HTTP metadata of feature 002 must supply the new values.
- The collection index of feature 001 has no list of environments. FR-015 needs this addition.
- The collection service of feature 001 can write a new request file. It cannot create, rename, or delete folders, and
  it cannot rename or delete request files. FR-096 to FR-098 need these additions.
- These additions MUST NOT change the results of the headless run command.
