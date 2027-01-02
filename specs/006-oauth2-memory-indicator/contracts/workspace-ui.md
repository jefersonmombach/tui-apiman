# Contract: Workspace Screen and Input

**Plan**: [../plan.md](../plan.md) | **Base**: [feature 004](../../004-interactive-tui/contracts/workspace-ui.md)

This contract contains only the additions. All other rules of feature 004 stay the same.

## Authorization tab

```text
┌ Get user ───────────────────────────────────────────────┐
│ Request  Params  Headers  Body  [Auth]  Options         │
│ Type           inherit ▾                                │
│ Inherited from Sample                                   │
│ Token          Active, 59 min                           │
│ Scope          read write                               │
│ Refresh token  Yes                                      │
│ Access token   [REDACTED]                               │
│  t Get token   r Refresh   x Clear   F7 Show            │
└─────────────────────────────────────────────────────────┘
```

- The fields come from the descriptor. The token section follows the fields of a tab with `authorization: true`.
- The token section appears only when the effective authorization is OAuth 2.0.
- A configuration problem replaces the token state, for example an empty necessary field.
- The cursor can move to the access token row. Then `y` copies the token.
- A default value has a weaker style and the mark `(default)`.
- An empty prefix shows `(none)`. `Backspace` in this field restores the default.
- A token without an expiry time shows `Active`. Below one minute, the text is `Active, less than 1 min`.

## Settings of a folder or a collection

- The request panel shows the tabs of `defaults_tabs`. The title is the name of the folder or the collection.
- Save, discard, the prompt for unsaved edits, and the check for literal secrets work as for a request.
- `F5` shows the notice that no request is open.

## Sign-in dialog

```text
╔ Sign in ════════════════════════════════════════════════╗
║ Complete the sign-in in your browser.                   ║
║ Waiting for http://127.0.0.1:8765/callback              ║
║                                                         ║
║ https://idp.example.com/authorize?response_type=code&…  ║
║                                                         ║
║ Paste the callback address or the code:                 ║
║ > _                                                     ║
║                                                         ║
║ [F3 Copy address]  [Enter Continue]  [Esc Cancel]       ║
╚═════════════════════════════════════════════════════════╝
```

- The address uses as many rows as it needs. A long address scrolls with `Up` and `Down`.
- The second row tells the state of the listener: waiting, external address, or port in use.
- A rejected callback or paste shows its error in the dialog. The dialog stays open.
- The dialog closes when the sign-in ends. The status bar then shows the result.
- `Esc` cancels only the sign-in. `Ctrl+C` cancels the run.
- The pasted text stays masked in the input field, because it can contain a code.

## Keys

| Context | Key | Action |
|---------|-----|--------|
| Tree | `e` | Open the settings of the selected folder |
| Tree | `E` | Open the settings of the collection |
| Editor, authorization tab | `t` | Get a token |
| Editor, authorization tab | `r` | Refresh the token |
| Editor, authorization tab | `x` | Clear the token |
| Editor, authorization tab | `F7`, `y` | Show the token, or copy it |
| Sign-in dialog | `F3` | Copy the sign-in address |
| Sign-in dialog | `Enter` | Use the pasted text |
| Sign-in dialog | `Esc` | Cancel the sign-in |
| All | `Ctrl+C` | Also cancels a token action |

- The key table contains all these keys. The help overlay and the key hints read them from there.
- The hints of the tree include `e` and `E`. The hints of the authorization tab include `t`, `r`, and `x`.
- On a different tab, `t`, `r`, and `x` have no effect.

## Mouse

| Target | Effect of a click |
|--------|-------------------|
| A button of the token section | Does its action |
| The access token row | Selects the row |
| A button of the sign-in dialog | Does its action |
| The hints `e` and `E` | Open the settings |

`HitTarget::TokenButton(TokenButton)` is the new target. The sign-in dialog uses the existing target `Button`.

## Operations at the same time

| Active operation | Refused action |
|------------------|----------------|
| Token action | Send, run, a second get or refresh, environment change, reload, a different collection |
| Run | Get and refresh |
| Git pull | None of the token actions |

Show, copy, and clear are always permitted. A refused action shows the notice of feature 004 (FR-101).

## Token warnings

- After a token action, the status bar shows the first warning of the action at the warning level. An error has
  priority.
- If the selected result has a warning of the group `warning.oauth2.*`, the response panel shows it. This rule applies
  to a send and to a run.
- The display of other step warnings does not change.

## Hint after a 401 response

If the selected result used an OAuth 2.0 token and has the status 401, the response panel shows a hint. The hint names
the keys to refresh and to clear the token.

## Status bar

```text
 Enter Open  a New request  F5 Send                     F1 Help
 Sample   env: dev   Saved                            MEM 12 MB
```

The status bar fills its columns in this sequence:

1. The collection name, the environment name, and the TLS warning
2. The full indicator, if it fits. If not, the short form `12 MB`. If that does not fit, no indicator.
3. The status message in the remaining columns

- The indicator is right-aligned. Without color, the sign `|` separates it from the message.
- The indicator is not a click target.
- The position and the click area of `F1 Help` do not depend on the indicator.

Below 60 columns or 16 rows, the resize message uses the upper rows. With 3 or more rows, the two last rows show
`F1 Help` and the indicator. `F1` opens the help overlay also at this size.
