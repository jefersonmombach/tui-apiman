# Contract: Translation Keys

**Plan**: [../plan.md](../plan.md)

Each key exists in `en.yml`, `pt-BR.yml`, and `es.yml` in `crates/apiman-core/i18n/` (FR-079). This contract fixes the
error keys and the key groups. The tasks add the other keys together with their code.

## Errors

| Key | Arguments |
|-----|-----------|
| `error.oauth2.unsupported_grant` | `grant` |
| `error.oauth2.unsupported_source` | `source` |
| `error.oauth2.invalid_field` | `field` |
| `error.oauth2.missing_field` | `field` |
| `error.oauth2.invalid_address` | `field` |
| `error.oauth2.reserved_parameter` | `name` |
| `error.oauth2.parameter_place` | `name`, `place` |
| `error.oauth2.provider` | `code`, `description` |
| `error.oauth2.token_status` | `status` |
| `error.oauth2.token_redirect` | `status` |
| `error.oauth2.token_response` | none |
| `error.oauth2.token_missing` | none |
| `error.oauth2.token_characters` | none |
| `error.oauth2.token_timeout` | `timeout_ms` |
| `error.oauth2.no_token` | none |
| `error.oauth2.no_refresh_token` | none |
| `error.oauth2.sign_in_required` | `grant` |
| `error.oauth2.sign_in_cancelled` | none |
| `error.oauth2.sign_in_timeout` | `minutes` |
| `error.oauth2.state_mismatch` | none |
| `error.oauth2.callback_invalid` | none |
| `error.oauth2.random` | none |
| `error.response.too_large` | `limit` |
| `error.write.prefix_needs_collection` | none |

`description` is empty when the identity provider sends no description.

## Warnings

| Key | Arguments |
|-----|-----------|
| `warning.oauth2.insecure_address` | `host` |
| `warning.oauth2.token_call_failed` | none |

## Key groups

| Group | Use |
|-------|-----|
| `ui.http.field.auth_*` | Labels of the descriptor fields in [core-auth.md](./core-auth.md#apiman-proto-http) |
| `tui.token.*` | Token section: labels, states, remaining time, and results |
| `tui.sign_in.*` | Sign-in dialog and browser page |
| `tui.memory.*` | Full form and short form of the indicator, with the argument `megabytes` |
| `tui.action.*`, `tui.hint.*` | Help overlay and key hints of the new keys |
| `tui.notice.token_rejected` | Hint after a 401 response |

## Tests

- The existing tests compare the keys and the arguments of the three catalogs.
- `AuthError::KEYS` has the same test as `CoreError::KEYS`.
- The key list of the HTTP descriptor still equals the keys that the descriptor uses.
