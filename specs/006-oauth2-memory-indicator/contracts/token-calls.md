# Contract: Token Calls and Sign-In

**Plan**: [../plan.md](../plan.md) | **Engine API**: [engine-oauth2.md](./engine-oauth2.md)

The rules follow RFC 6749, RFC 6750, RFC 7636, and RFC 8252.

## Token call

Each token call is a `POST` request with the body type `form-urlencoded` and the header `Accept: application/json`.

| Call | Address | Body fields, in this order |
|------|---------|----------------------------|
| Client Credentials | Token address | `grant_type=client_credentials`, `scope` |
| Password Credentials | Token address | `grant_type=password`, `username`, `password`, `scope` |
| Authorization Code | Token address | `grant_type=authorization_code`, `code`, `redirect_uri`, `code_verifier` |
| Refresh | Refresh address, or the token address | `grant_type=refresh_token`, `refresh_token` |

- An empty `scope` is not in the body. `code_verifier` is in the body only with PKCE.
- `redirect_uri` is the same text as in the sign-in address.

Client credentials:

| Configuration | Result |
|---------------|--------|
| With a secret, `basic_auth_header` | The header `Authorization: Basic`, with both values encoded for a form first |
| With a secret, `body` | `client_id` and `client_secret` in the body |
| Without a secret | `client_id` in the body |

Extra parameters follow the standard fields. The place selects the header list, the query, or the body.

## Reserved names

The comparison of parameter names is exact. The comparison of header names ignores upper case and lower case.

| Place | Names |
|-------|-------|
| `query`, `body` | `grant_type`, `response_type`, `client_id`, `client_secret`, `code`, `redirect_uri`, `scope`, `state`, `username`, `password`, `refresh_token`, `code_verifier`, `code_challenge`, `code_challenge_method` |
| `header` | `Authorization`, `Content-Type`, `Content-Length`, `Host` |

## Request options

| Option | Value |
|--------|-------|
| `ca_path`, trust store, insecure TLS, client certificates, caller certificate, system proxy | The value of the request |
| `timeout` | The value of the request. Each token call has its own time limit. |
| `max_redirects` | 0 |
| `use_cookie_jar` | `false` |
| `body_limit`, `ram_limit` | 1 MiB |

The CLI flags are already part of the request options. The flag `--max-redirects` has no effect on a token call.

## Response

The engine reads the response in this sequence:

1. A status from 300 to 399 gives `error.oauth2.token_redirect`.
2. A JSON body with the field `error` gives `error.oauth2.provider`. The status has no effect.
3. A different status outside 200 to 299 gives `error.oauth2.token_status`.
4. A body that is not a JSON object gives `error.oauth2.token_response`.
5. An absent or empty `access_token` gives `error.oauth2.token_missing`.
6. An access token with a character outside `0x20` to `0x7E` gives `error.oauth2.token_characters`.

- The engine reads `access_token`, `token_type`, `expires_in`, `refresh_token`, `scope`, `error`, and
  `error_description`. It ignores all other fields.
- The error text goes through the mask by value, the mask by name, and the sanitizer. It has at most 256 characters.
- `scope` and `token_type` are also text from the identity provider. They go through the same steps before the workspace
  shows them.
- A body above 1 MiB gives `error.response.too_large`. The application creates no file.

An address with `http://` and a host that is not local gives the warning `warning.oauth2.insecure_address`.

## Sign-in address

The engine adds these query parameters to the authorization address. Existing parameters of the address stay.

`response_type=code`, `client_id`, `redirect_uri`, `scope`, `state`, `code_challenge`, `code_challenge_method`, and
then the extra parameters

## Callback

| Input | Result |
|-------|--------|
| A `GET` request to the callback path with the correct `state` and a `code` | The sign-in succeeds. |
| The correct `state` and an `error` | The sign-in fails with `error.oauth2.provider`. |
| The callback path with a missing or different `state` | Status 400 and `error.oauth2.state_mismatch`. The wait continues. |
| A different path or method | Status 404. The wait continues without an error. |
| A pasted address | The same rules for its query |
| A pasted text without `://`, `?`, and `code=` | An authorization code without a state value |
| A pasted address without `code` and `error` | `error.oauth2.callback_invalid`. The wait continues. |

The response page:

- It contains only translated text, and it contains no part of the request.
- It has the headers `Content-Type: text/html; charset=utf-8`, `Cache-Control: no-store`, `Connection: close`,
  `Referrer-Policy: no-referrer`, and `Content-Security-Policy: default-src 'none'`.

## Token attachment

| Placement | `auth` section that the executor receives |
|-----------|------------------------------------------|
| Header | `type: apikey`, `key: <header>`, `value: <prefix> <token>`, `placement: header` |
| Header without a prefix | The same, with the value `<token>` |
| Query | `type: apikey`, `key: <name>`, `value: <token>`, `placement: query` |

Before a query placement, the engine removes each pair with the same name from the URL and from `params`.
