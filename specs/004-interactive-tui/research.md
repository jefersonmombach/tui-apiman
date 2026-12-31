# Research: Interactive Terminal Interface

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-30

This document records each technical decision, the reason, and the rejected alternatives. No clarification stays
open.

## Evidence

Throwaway prototypes ran on Linux with Rust 1.101 and Git 2.98. The repository does not contain the prototypes.

| Check | Result |
|-------|--------|
| `ratatui` 0.30.2, `crossterm` 0.29.0, and `arboard` 3.7.0 compile together. | Yes |
| The program links to a C library other than the system C library. | **No**, also with Wayland support |
| After a drop of `EventStream`, a child process receives all keyboard input. | Yes, in 3 of 3 runs in a pseudo-terminal |
| A new `EventStream` works after the child process. | Yes, in 3 of 3 runs |
| Counting the lines of a 200 MiB file | 0.15 s |
| Searching two words in a 200 MiB file with `aho-corasick` | 0.8 s |
| Scanning a collection of 500 small request files | 6 ms |
| `git restore --staged` works before the first commit. | **No**. It fails with exit code 128. |
| `git reset -q -- <path>` works before the first commit. | Yes |
| `git reset -q -- <new path>` unstages a full rename. | **No**. The old path stays staged as deleted. |
| `git reset -q -- <path>` keeps the state of a conflict. | **No**. The file changes from conflicted to modified. |
| `git diff --no-index -- /dev/null <file>` shows a new file. | Yes, with exit code 1. It also works for empty and binary files. |

These facts come from the code of features 001 to 003:

- `ResponseBody` keeps one open file for each body on disk.
- `run` drops each response. `run_request` applies no defaults of the collection.
- No model field contains `settings.followRedirects`, and the payload does not contain the headers.
- The HTTP executor requires a `type` value in each parameter and in each multipart entry.
- An item without `seq` always sorts after all items with `seq`.

## R1. Feature flags

- **Decision**: `default = ["tui", "http"]`, `all = ["tui", "http"]`, `tui = ["dep:apiman-tui"]`, and
  `http = ["dep:apiman-proto-http"]`. A new protocol adds its name to `all`.
- **Rationale**: Cargo does not compile an optional dependency that no feature enables (FR-094).
- **Effect on tests**: One test of feature 003 expects the main help without a command. In an interactive build, FR-058
  requires an error and exit code 1 without a terminal. The old test applies to headless builds, and a new test applies
  to interactive builds.

## R2. Dependencies of `apiman-tui`

- **Decision**:

| Crate | Version | Features | Use |
|-------|---------|----------|-----|
| `ratatui` | 0.30 | `crossterm_0_29`, `layout-cache` | Widgets and frames |
| `crossterm` | 0.29 | `events`, `event-stream`, `bracketed-paste`, `windows` | Terminal control and input |
| `tokio` | 1 | `rt`, `macros`, `sync`, `time`, `signal` | Event loop and tasks |
| `futures-core` | 0.3 | default | Reads `EventStream` |
| `arboard` | 3.7 | `wayland-data-control` | Native clipboard |
| `base64` | 0.23 | default | OSC 52 |
| `tempfile` | 3 | default | Private directory for the external text editor |
| `unicode-width`, `unicode-segmentation` | 0.2, 1 | default | Width and cursor positions |

- The search in responses compares the bytes in the code of the crate, so `aho-corasick` is not necessary here. Only
  `apiman-core` uses it, for the redaction.
- All other default features stay off. `ratatui` 0.30 needs Rust 1.88, which is the minimum version of the workspace.
- **Alternatives considered**:
  - `ratatui-textarea` supplies a text area, but it cannot mask a part of the text while the user edits it (R9).
  - `etcetera` supplies user directories. The constitution fixes the paths, and the code for them is short.
  - `log` and `tracing` need a global logger. No other crate of the workspace writes logs.
  - The `osc52` feature of `crossterm` has no tmux form and no size limit.

## R3. Architecture and threads

- **Decision**: Use The Elm Architecture. `update(&mut AppState, Action) -> Effects` contains all decisions.
  `render(&AppState, &mut LayoutCache, &mut Frame)` contains all drawing.
- **UI thread**: One current-thread Tokio runtime waits for the first of these events: input, a task message, a signal,
  or the animation timer. The timer exists only while an operation is active.
- **Engine thread**: One more thread with its own current-thread runtime runs the requests. Assertions and expressions
  can use much CPU time. They would block the input on the UI thread (SC-011).
- **Blocking work**: Git, file access, the row index, and the search use `spawn_blocking`.
- **Messages**: Tasks send messages through an unbounded Tokio channel. The engine callback must not block. The number
  of messages depends on the number of steps, and response data stays outside the channel in an `Arc`.
- **Frames**: The loop handles all waiting events first, and then it draws at most one frame. An event that changes
  nothing visible draws no frame (SC-013).
- **Alternatives considered**: The multi-thread runtime adds worker threads and more RAM. The boundary test of feature
  003 forbids it.

## R4. Terminal safety

- **Decision**: `TerminalGuard` changes the terminal and restores it in `Drop`. The panic hook uses the same restore
  function. An atomic flag prevents a second restore.
- **Restore sequence**: Disable raw mode, mouse capture, and bracketed paste. Leave the alternate screen. Show the
  cursor.
- **Panic hook**: Restore the terminal, and then call the original hook. If the original hook printed no stack trace,
  print it. The constitution requires the stack trace, and the standard hook prints it only with `RUST_BACKTRACE`.
- **Panic in a task**: The hook also runs for other threads. A panic flag then stops the UI loop before its next frame.
- **Exit code**: `catch_unwind` around the workspace gives exit code 1. The standard value 101 is not a code of
  Principle X.
- **Signals**: `SIGINT`, `SIGTERM`, and `SIGHUP` use the normal exit path. The signal thread of feature 003 calls
  `exit` after the second signal, which skips the restore step. The workspace does not use that thread.
- **Exit path**: Cancel the run and the Git action, wait at most 1 second for the tasks, delete the temporary files,
  and restore the terminal. In raw mode, `Ctrl+C` is a key and not a signal.

## R5. Protocol editor

- **Decision**: Extend `FieldDescriptor` with these values:
  - `secret`: The workspace masks the field (FR-059).
  - `visible_when`: A path and the values that make the field visible (FR-060).
  - `clear_path`: The section that disappears when the user clears a choice. Examples are `auth` and `body`.
  - `entry_choice`: The extra key of a list entry with its options, for example `type`. The first option is the default.
- **Field access**: `RequestDocument::field` and `set_field` read and write the file tree by path. A path that starts
  with `settings.` starts at the file root. Each other path starts in the section of the protocol. A list of variants
  uses the selected variant.
- **Check**: `set_field` reads the full model again. For an invalid value, it returns an error and changes nothing.
- **Literal secrets**: Before a save, the workspace compares each secret field and each sensitive header with
  `RequestDocument::saved_field`. A new or changed value without a variable name stops the save (FR-111). The rule is
  the same as the rule of feature 001 for variables with `secret: true`.
- **Unknown values**: The editor shows a value that no option contains, for example the `file` body type. It keeps this
  value until the user selects a different one.
- **Body types**: Several fields use `body.data`. The editor keeps the text of each field while the request is open.
  After a change of the type, it writes the value of the visible field.
- **Time of the write**: The editor writes a field into the document when the edit of the field ends. It also writes
  before a save, Send, and each prompt about unsaved edits.
- **Alternatives considered**: New model fields for each setting would repeat the file format in the TUI.

## R6. Create, rename, and delete

- **Decision**: Add the operations to `Collection`. Each operation uses `PathAccess::check` first. The caller scans the
  collection again after a success, because an `ItemId` belongs to one scan.
- **Selection**: The TUI keeps the selection, the open folders, and the open request by relative path. A rename maps the
  old path to the new path.
- **File names**: The file name comes from the item name. A minus sign replaces each control character and each of
  `/ \ : * ? " < > |`. The rules also avoid reserved Windows names, `folder.yml`, `opencollection.yml`, and the
  directory `environments`. The `name` field keeps the exact text of the user.
- **No overwrite**: A request uses the no-clobber step of the atomic writer. A new directory uses `create_dir`, which
  fails for an existing name.
- **Rename of a request**: Write the new file first, and then delete the old file. If the delete fails, delete the new
  file. A change of only upper case and lower case uses one rename.
- **Rename of a folder**: Write the new name into `folder.yml`, and then rename the directory. If the rename fails,
  write the old content again. On Unix, `create_dir` reserves the new name before the rename.
- **Comments**: A rename that deletes YAML comments needs the same permission as a save (FR-065).
- **Delete**: The preview counts the requests and the other files. The delete removes a link and not its target.
- **Order**: A new request gets the highest `seq` of its folder plus 1. If a different item has no `seq`, the new
  request also gets none. The file name then selects its position. FR-095 contains this exception.
- **Alternatives considered for the order**: A `seq` value for all other items would change files that the user did not
  edit. A new sort rule would change the order of headless runs.

## R7. Response bodies of a run

- **Decision**: Add `run_in_session` to the engine. A `RunSession` keeps the captured values and the known secrets. A
  `StepObserver` receives each response and supplies the RAM limit of the next step.
- **Unsaved edits**: The caller can supply the open document for a run of one request. The engine applies the same
  defaults, variables, and assertions as for a saved file (FR-069, FR-070).
- **RAM limit**: The observer returns the RAM limit minus the bytes that already stay in RAM (FR-109).
- **Total limit**: After each step of a folder run, the store deletes bodies in the order of FR-108.
- **Files**: `ResponseBody` keeps only the path of the temporary file and opens the file for each read. With an open
  file for each body, a run of many large responses would exceed the limit for open files.
- **Compatibility**: `run` calls the same code with an empty session and an observer that drops each response. Its
  signature does not change.
- **Cookies**: `ProtocolExecutor::clear_session` has an empty default. The HTTP executor deletes its cookies and idle
  connections there (FR-072).

## R8. Response viewer

- **Row**: A row ends at a line end or after 16 KiB. The cut is at a UTF-8 boundary. One very long line thus becomes
  several rows, and each read stays bounded.
- **Row index**: A task reads the body one time and stores the offset of each 256th row. For 200 MiB with lines of 100
  bytes, the index has 8192 entries. The first rows are visible before the index is complete.
- **Window**: The state contains only the visible rows and a margin. A scroll step reads a new window.
- **Formatted view**: A small JSON formatter adds line ends and spaces outside strings. It keeps the key order and the
  exact numbers. Its output is at most 4 times the input. Above that size, or with invalid JSON, the viewer shows the
  raw view.
- **Other formats**: They have the same text in both views.
- **Binary data**: A NUL byte or invalid UTF-8 in the first 8 KiB selects the binary summary (FR-025).
- **Search**: A task reads the body in chunks that overlap by the length of the search text. The search ignores the case
  of ASCII letters. It keeps at most 10,000 match positions and counts the others. It ignores a match in masked text.
- **Alternatives considered**: `serde_json::Value` changes numbers and uses many times the size of the body in RAM.
  A memory map needs `unsafe` code.

## R9. Redaction and sanitization

- **Decision**: `text.rs` is the only path from untrusted text to a widget. It finds the secrets in the raw bytes first.
  Then it replaces them, sanitizes the text, and cuts it to the panel width.
- **Rationale**: Sanitization changes the bytes of a secret. A mask after that step could miss it.
- **Window edges**: `Redactor::spans` returns the positions of all secrets. The window read adds the length of the
  longest secret on both sides. A secret that continues on the next row stays masked (FR-088).
- **Redactor**: `CollectionRunner::redactor` builds it from the environment, the `.env` files, the open request, and the
  session. The Git panel and the log also use it. Each kept response keeps the redactor of its own step.
- **Edit mode**: A masked character appears as `•` in the text input. The input keeps the real text, so the cursor
  stays correct, and no mask can go to a file (FR-063).
- **Variables**: The editor does not mask a value that contains only variable names, for example `{{token}}`.
- **Reveal**: The reveal state belongs to one item. A different item, a new start, or a second key press turns it off.
- **Limit**: Assertion results always stay masked, because the engine keeps only the masked text. The user can reveal
  the same value in the headers or the body.

## R10. Input

- **Decision**: One static table maps each key, context, and action. It also has the translation key of the help text.
- **Text fields**: In a text field, only keys with `Ctrl` or `Alt`, function keys, `Esc`, and movement keys start an
  action. A bracketed paste always becomes text. Outside a text field, the workspace ignores a paste.
- **`Ctrl+Enter`**: The workspace asks for the keyboard enhancement flags when the terminal supports them. `F5` works in
  all terminals.
- **Avoided keys**: `Ctrl+H`, `Ctrl+I`, `Ctrl+J`, `Ctrl+M`, and `Ctrl+[` are equal to other keys in many terminals.
- **Mouse**: `render()` stores each region and its target in the `LayoutCache`. A click uses the last region that
  contains the position. An open dialog adds a region for the full screen, so no click goes to a panel below it.
- **Mouse preference**: When it is off, the workspace does not start mouse capture (FR-079).

## R11. Clipboard

- **Decision**: One function selects exactly one method for each copy action.

| Mode | Condition | Method |
|------|-----------|--------|
| `native` | always | Native clipboard |
| `osc52` | always | OSC 52 |
| `auto` | `SSH_CONNECTION` or `SSH_TTY` is set | OSC 52 |
| `auto` | `TMUX` is set | OSC 52. If the tmux settings block it, native clipboard. |
| `auto` | none of these variables | Native clipboard |

- **tmux**: The default settings of current tmux versions ignore OSC 52 from programs. The workspace reads two
  settings with `tmux show-options`:
  1. If `set-clipboard` is `on`, use the plain sequence.
  2. If `allow-passthrough` is `on` or `all`, use the DCS form.
  3. In all other cases, OSC 52 is blocked. In an SSH session, a notice names the necessary tmux setting.
- **Size**: The encoded text can have at most 74,994 bytes, which is a common terminal limit. Above it, the workspace
  copies nothing and shows a notice (FR-081).
- **Time of the write**: The UI thread writes the sequence between two frames.
- **Native clipboard**: One `arboard` object lives until the exit, because the program that copied the text supplies it
  on X11 and Wayland.
- **Not verified**: The tmux rules come from its documentation. tmux is not on the development computer.

## R12. External text editor

- **Decision**: Do these steps:
  1. Write the text to a file in a new private directory. The file suffix comes from the editor hint.
  2. Drop the `EventStream`, and restore the terminal.
  3. Start the editor in a blocking task, and wait for it.
  4. Enter the workspace mode again, create a new `EventStream`, and draw a full frame.
  5. After exit code 0, read the file. Delete the directory in all cases.
- **Target**: The editor opens the visible field of the type `MultilineText` that has the selection. Without a
  selection, it opens the first visible field of this type in descriptor order. If none is visible, a notice appears.
  The workspace thus needs no knowledge of the protocol.
- **During the edit**: The loop continues to handle task messages, but it draws no frame. A run thus continues.
- **Signals**: `Ctrl+C` in the editor sends `SIGINT` to all programs of the terminal. The workspace ignores it during
  the edit. `SIGTERM` and `SIGHUP` still close the workspace.
- **Command**: `VISUAL` has priority over `EDITOR`. The value can have arguments and quotes, for example
  `code --wait`. The workspace splits the text itself and uses no shell.
- **Text**: The text returns without a change, also its line ends. Text that is not UTF-8 or is larger than 32 MiB gives
  an error, and the old text stays.

## R13. User directories and preferences

- **Decision**: Use the directory table of the constitution, also on macOS. Logs go to `XDG_STATE_HOME`. A variable with
  a relative path counts as not set, as the XDG standard requires.
- **Preferences**: One flat YAML file. The YAML parser of `apiman-core` reads it, and `write::replace` writes it.
- **Temporary files**: Responses go to `tmp` in the cache directory. On many Linux systems, the system temporary
  directory is in RAM, which would break the RAM limit.
- **Missing directories**: The workspace also starts without a home directory. It then uses the system temporary
  directory, saves no preferences and no log file, and shows a warning.

## R14. Logs

- **Decision**: A small logger writes to `apiman.log`. Above 1 MiB, it renames the file to `apiman.log.1`. The log
  viewer shows the last 1000 entries from RAM.
- **Content**: An entry has a time, a level, a fixed English event name, and redacted values. It contains no body, no
  header value, and no variable value. `user-files.md` lists all events.
- **Access**: On Unix, the file has the mode `0600`, and the directory has the mode `0700` (FR-090).

## R15. Git panel

- **Unstage**: `git --literal-pathspecs reset -q -- <paths>`. For a rename, the list contains both paths. The function
  refuses a file with a conflict, because the command would undo the conflict state (FR-083, FR-087).
- **Untracked files**: `git diff --no-index -- /dev/null <path>` with the options of the normal diff. Exit code 1 is a
  success here.
- **Cancel**: The wait loop of the Git process also checks a cancel flag. It uses the stop step of the timeout, so no
  lock file stays (FR-085).
- **Refresh**: After each action, the panel reads the status again. After a pull, the workspace also scans the
  collection again. An open request without unsaved edits loads its file again.

## R16. Start

- **Decision**: `--collection <path>` selects the collection. The flags of FR-053 are valid without a command.
- **Rationale**: With a plain path argument, an incorrect command name would look like a path.
- **First frame**: The scan of 500 files took 6 ms, so it runs before the first frame. All other files load later.
- **Without a collection file**: The root rule of feature 003 selects the current directory. If it also has no request,
  the workspace shows the message about the missing collection.
- **`TERM=dumb`**: The workspace starts without colors. Only a missing TTY on stdin or stdout prevents the start.

## R17. Translations

- **Decision**: `apiman-core` embeds `en.yml`, `pt-BR.yml`, and `es.yml`. The CLI and the workspace use the same source.
- **Selection**: The workspace uses the flag, then `APIMAN_LOCALE`, and then the preference. The run command ignores the
  preference (FR-104).
- **Render loop**: `get` returns borrowed text. Text with arguments is built in `update()` when a value changes.
- **Tests**: All catalogs have the same keys and the same argument names. A test also draws each screen in each
  language at 80 columns and 24 rows.
- **Cost**: The headless program also contains the catalogs, because FR-103 includes its texts.
  FR-094 permits this exception.

## R18. Tests

- **Decision**: Most tests send actions to `update()` and compare a `TestBackend` buffer. A fake protocol with unusual
  fields proves that the workspace has no knowledge of HTTP.
- **Terminal tests**: The tests of `apiman-cli` start the real binary in a pseudo-terminal with `rustix`. They check the
  exit, each signal, and temporary files. A panic test in `apiman-tui` starts its own test program in a pseudo-terminal.
  Its fake protocol causes a panic on each thread, so the release contains no test hook. The test of the external text
  editor uses the same method.
- **Memory tests**: A counting allocator compares the number of allocations that one frame makes for small data and large
  data. It also compares the peak bytes (`bytes_max`) for 20 MiB and 200 MiB responses. The allocator is the crate
  `allocation-counter`, which counts the allocations of each thread. Change of 2026-12-30: the first choice, `stats_alloc`,
  counted bytes of the whole process; it was replaced because the counts must be per thread, and the `unsafe` code stays in
  the crate, not in this workspace.
- **Time limits**: Tests with a time limit run only in a release build, as in feature 001.

## R19. Colors and key hints

- **Decision**: The theme paints a surface for each type of area. It uses the visual language of the project `tiriva`:
  navy title rows, gray forms, near white fields, dark canvases, and filled buttons. A row of key hints is always
  visible.
- **Reason**: In the first manual test, the user did not find the key for a new request. All areas also had the same
  background, so a field did not look different from a label.
- **Contrast**: A unit test calculates the WCAG 2 contrast ratio for each text style of the 24-bit palette. The gray of
  secondary text is darker than the gray of `tiriva`, because that gray has a ratio of 3.7 to 1.
- **Basic colors**: The user can change the 16 basic colors, so no test can prove their contrast.
- **Key hints**: Each hint names a command, and the key comes from the key table. A test sends the key of each hint to
  the same state and compares the action.
- **Status number**: A request without an assertion passes with each status. The label color thus uses the range of the
  number, and not only the step result.
- **Alternatives**: Colored text on the terminal background needs less code. But its contrast depends on the terminal
  theme, and the areas stay hard to separate. A menu bar uses a full row and hides the keys behind one more step.

## R20. Credentials that a server sends back

- **Decision**: The engine reads the secret fields of the descriptor from the resolved request. It adds their values to
  the secrets of the session before the send. All reports and responses of the session then use them.
- **Encoded form**: A base64 text of `user:password` gives the password to each reader. Only the HTTP crate knows this
  form, so `ProtocolExecutor::derived_secrets` supplies it.
- **Length**: A secret field has the same rule as a variable with `secret: true`. Its value is masked with each length.
  A password of one letter thus masks that letter in the full response.
- **Alternative**: A list of field names in the engine is simple. But then the engine knows the protocol (FR-059).
