# Contract: Workspace Screen and Input

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Layout

```text
┌ Collection ────────┐┌ Get user * ─────────────────────────────────┐
│ ▾ Sample           ││ [Request] Params  Headers  Body  Auth       │
│   ▾ users          ││ Method   GET ▾                              │
│     • Get user     ││ URL      {{host}}/users/1                   │
│   ! Damaged        │└─────────────────────────────────────────────┘
│                    │┌ Response: Get user ─────────────────────────┐
│                    ││ Headers [Body] Assertions                   │
│                    ││ 200  35 ms · 1.2 KiB · Formatted · Get user │
│                    ││ {                                           │
│                    ││   "id": 1                                   │
└────────────────────┘└─────────────────────────────────────────────┘
 Enter Open  a New request  A New folder  F5 Send  F6 Run    F1 Help
 Sample | env: dev | TLS CHECK OFF | Saved
```

- The minimum size is 60 columns and 16 rows. Below it, only the resize message appears.
- The first row of the tree is the collection root. It is always open, and it cannot be renamed or deleted. A new item
  goes to the root while this row is selected. A collection without items has no row, and it shows a notice.
- At the start, the first item is selected if it is a request. If it is a folder, the root is selected.
- The Git panel replaces the editor and the response viewer while it is open.
- After a folder run, a list of results appears in the response panel. The selected result supplies the other tabs.
- The panel with the focus has a double border and a bold title. Without color, the selected row uses reversed text. An error has the
  mark `!`, and unsaved edits have the mark `*`. These marks also work without color (FR-007, FR-051).
- A label that is too long ends with `…`. The width comes from `unicode-width`.

## Colors

The file `render/theme.rs` holds every color. The surfaces separate the areas (FR-112):

| Surface | Color | Use |
|---------|-------|-----|
| Title row | Navy with the focus, gray without it | Panels and dialogs |
| Form | Light gray | Editor, response header, dialogs, and the two last rows |
| Paper | Near white | Tree, field values, lists, and the help |
| Canvas | Near black | Response body, diff, and log |
| Selection | Navy with the focus, light blue without it | The selected row of each panel |
| Edit | Light yellow, with a black cursor | The text field that takes the typed text |
| Button | Lighter gray, or navy for the current one | Tabs, dialog buttons, and key names |

| Meaning | Color | Sign without color |
|---------|-------|--------------------|
| Folder, request, damaged item | Gold, teal, red | `▸` or `▾`, `•`, `!` |
| Variable, for example `{{host}}` | Purple | The braces |
| Status 200 to 299, 300 to 399, 400 to 499, 500 to 599 | Green, teal, yellow, red | The number |
| A different status number | The color of the step result | The number |
| Passed and failed assertion | Green, red | `✓`, `✗`, and the word |
| JSON name, text, number, literal | Blue, green, yellow, purple | The JSON syntax. Only the formatted view has these colors. |
| Added row, removed row, position row of a diff | Green, red, cyan | `+`, `-`, `@@` |
| Warning, error, TLS warning | Yellow, red, red | Bold text |

- `COLORTERM` with the value `truecolor` or `24bit` selects the 24-bit colors. Other terminals get the 16 basic colors.
- A dialog has a shadow. Without color, it has none.

## Key hints

The row above the status bar shows a key and a short name for each important action (FR-115). `F1 Help` stays at the right
edge. A hint that does not fit is left out, and the first hints are the most important ones. The hints follow the open
dialog first, then an active edit, then a run, and then the panel with the focus. They stay visible below each dialog.

## Keys

The keys in this table work in all contexts, also in a text field. There is one exception: in a multiline text field,
`Tab` adds a tab character.

| Key | Action |
|-----|--------|
| `F1` | Open the help overlay |
| `F5`, `Ctrl+Enter` | Send the open request |
| `F6` | Run the selected folder. Without a folder, or with the root, run the collection. |
| `Ctrl+C` | Cancel the operation of the panel that has the focus first, such as a search in the response. If that panel has none, cancel the active run or Git action |
| `Ctrl+S` | Save the open request |
| `Ctrl+E` | Edit the body in the external text editor |
| `Ctrl+G` | Open or close the Git panel |
| `Ctrl+R` | Reload the collection |
| `Ctrl+O` | Open a different collection |
| `Ctrl+N` | Create a collection from a folder path. `~` is the home folder, as with `Ctrl+O`. |
| `Ctrl+T` | Hide or show the collection tree |
| `Ctrl+Q` | Quit |
| `F4` | Select the environment |
| `F7` | Show or mask the secrets of the current item |
| `F8` | Open the log viewer |
| `F9` | Open the preferences |
| `Tab`, `Shift+Tab` | Next or previous panel. In a dialog or a form, next or previous field. |
| `Esc` | Close the dialog, or end the edit and keep the text |

These keys work outside a text field:

| Key | Action |
|-----|--------|
| `Up` `k`, `Down` `j`, `Left` `h`, `Right` `l` | Move. In the tree, left closes and right opens a folder. |
| `PageUp`, `PageDown` | Move one page |
| `Home` `g`, `End` `G` | First or last row |
| `[`, `]` | Previous or next tab |
| `Left`, `Right` in the editor | Move between the switch, the name, and the value of a list entry |
| `Left`, `Right` in the response | Move a body that is wider than the panel. If it fits, change the tab. |
| `Enter` | Open, edit, or press the selected item |
| `Space` | Enable or disable a list entry, change a toggle, open the list of a choice, stage, or unstage |
| `Up`, `Down` in a dialog | Previous or next choice |
| `y` | Copy the selected value. In the body, copy the full body. |
| `?` | Open the help overlay |

| Panel | Key | Action |
|-------|-----|--------|
| Tree | `a`, `A` | Create a request or a folder in the selected folder, or in the root |
| Tree | `F2`, `d` | Rename or delete |
| Tree | `<`, `>` | Change the width |
| Tree | `/` | Find an item by name. The folders of a hidden item open. |
| Editor | `a`, `d` | Add or remove a list entry |
| Editor | `u` | Discard the unsaved edits, after a confirmation |
| Editor | `Backspace` | Clear a choice that has a `clear_path`. The row `(none)` of its list does the same. |
| Response | `/`, `n`, `N` | Search, next match, or previous match |
| Response | `v` | Change between the formatted view and the raw view |
| Response | `r` | Select a result of a folder run |
| Response | `Y` | Copy the visible rows |
| Git | `c` | Edit the commit message. `F10` creates the commit. |
| Git | `p`, `P` | Pull or push |
| Git | `Left`, `Right` | Move a diff that is wider than its area. The signs `+` and `-` stay visible. |
| Git | `r` | Read the status and the diff again |

- After the name of a list entry, `Enter` starts the edit of an empty value.
- The current match of a search has the color of a selection. The panel moves to it, also to the right.
- `Enter` on a choice opens the list of its values below the field, or above it without space below. `*` marks the
  current value. `Up` and `Down` move, `Enter` selects, and `Esc` closes the list without a change (FR-119).
- In the preferences, the language, the clipboard, and the limits open the same list. `Esc` in the list goes back to
  the form. The color and the mouse are on or off, so they change at once.
- In a multiline text field, `Enter` adds a line. `Esc` ends the edit.
- `Ctrl+E` opens the selected multiline text field. Without a selected one, it opens the first visible one. If none is
  visible, a notice appears.
- An action that FR-101 does not permit shows a notice and changes nothing.
- A test proves that no context has the same key two times. It also proves that each action has a key.

## Mouse

| Input | Target | Effect |
|-------|--------|--------|
| Click | Panel | Moves the focus |
| Click | Tree request | Selects and opens it |
| Click | Tree folder | Selects it, and opens or closes it |
| Click | Tab, button, result, Git file, or list entry | Does the action of the item |
| Click | Field | Starts the edit. A choice opens its list. |
| Click | Row of a list of choices | Selects the value and closes the list. A click outside of the list only closes it. |
| Click | Environment name in the status bar | Opens the environment selector |
| Click | Key hint | Does the action of the key, also while a dialog is open |
| Wheel | Any scroll area | Moves only this area by 3 rows. The focus stays. |

A click outside an open dialog has no effect, except on a key hint and with an open list of choices.

## Dialogs

| Dialog | Choices | Selected first |
|--------|---------|----------------|
| Unsaved edits | Save, discard, cancel | Save |
| File changed on disk | Reload, overwrite, cancel | Cancel |
| Save deletes comments | Continue, cancel | Cancel |
| Delete | Delete, cancel | Cancel |
| Quit during a Git action | Wait, stop the action, cancel | Wait |

- The delete dialog shows the number of requests and other files. It also warns about unsaved edits.
- `Esc` always means cancel. After a cancel, nothing changes.
- For a new request, the dialog for unsaved edits appears before the name dialog.

## Copy

- The clipboard receives the real value. The status message tells the user when the text contains a secret (FR-080).
- `Y` copies the text of the rows without a mask, a line mark, or an escape form.
- The native clipboard accepts a body of at most 32 MiB. A larger body gives a notice.
