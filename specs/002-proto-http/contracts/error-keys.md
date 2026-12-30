# Contract: HTTP Error Keys

**Plan**: [../plan.md](../plan.md) | **API**: [http-api.md](./http-api.md)

`HttpExecutor` returns `CoreError::Protocol` with one of these keys. Callers can use the key to identify the failure
type.

## Request errors

The server receives no request for these errors.

| Key | Arguments | Cause |
|-----|-----------|-------|
| `error.http.unsupported_protocol` | `protocol` | The request has another `ProtocolKind`. |
| `error.http.invalid_field` | `field` | A payload field is missing or has an incorrect type. |
| `error.http.invalid_method` | none | The method is not an HTTP token. |
| `error.http.missing_scheme` | none | The URL does not contain `://`. |
| `error.http.invalid_scheme` | `scheme` | The scheme is not `http` or `https`. |
| `error.http.invalid_url` | none | The URL parser rejects the URL. |
| `error.http.url_credentials` | none | The URL contains a user name or password. |
| `error.http.path_parameter` | `name` | The value is `.` or `..`. |
| `error.http.invalid_header_name` | `position` | The header name is not valid. |
| `error.http.invalid_header_value` | `name` | The header value is not valid. |
| `error.http.unsupported_auth` | `auth_type` | The authentication type is not supported. |
| `error.http.auth_field_missing` | `field` | The token or the key name is empty. |
| `error.http.unsupported_body` | `body_type` | The body type is not supported. |
| `error.http.not_a_file` | `path` | The upload path is not a regular file. |

## TLS and proxy settings

| Key | Arguments | Cause |
|-----|-----------|-------|
| `error.http.no_trust_store` | none | The root list is empty, and the insecure TLS toggle is off. |
| `error.http.ca_file` | `path` | The CA file contains no valid certificate. |
| `error.http.client_certificate` | `path` | The certificate or the key is not valid. |
| `error.http.encrypted_key` | `path` | The private key is encrypted. |
| `error.http.pkcs12` | `path` | The certificate uses the PKCS#12 format. |
| `error.http.proxy_config` | none | A proxy variable is not valid. |
| `error.http.unsupported_proxy` | `scheme` | The proxy scheme is not `http`. |

## Network errors

| Key | Arguments | Cause |
|-----|-----------|-------|
| `error.http.dns` | `host` | The host name has no address. |
| `error.http.connect` | `host`, `port` | The TCP connection failed. |
| `error.http.proxy` | `host`, `port` | The proxy failed or refused the tunnel. |
| `error.http.certificate_rejected` | `host` | The server certificate is not trusted. |
| `error.http.tls` | `host` | The TLS handshake failed for another reason. |
| `error.http.transport` | `host` | The connection failed during the transfer. |
| `error.http.upload_changed` | `path` | The upload file changed during the transfer. |
| `error.http.timeout` | `timeout_ms` | The deadline passed. |
| `error.http.redirect_limit` | `limit` | The server sent too many redirects. |
| `error.http.invalid_redirect` | none | The `Location` value is not a valid URL. |

A redirect to another scheme gives `error.http.invalid_scheme`.

## File errors

These failures use the core errors:

| Cause | Error |
|-------|-------|
| The file does not exist. | `CoreError::NotFound` |
| The file is not readable. | `CoreError::Io` |
| The path is not permitted. | `CoreError::OutsideCollection` |

## Argument rules

- `host` in the proxy error is the proxy host. In all other errors, it is the target host.
- `host` never contains a user name, password, path, or query string.
- `scheme` contains only the characters before `://`. For other characters than letters, digits, `+`, `-`, and `.`,
  the executor returns `error.http.invalid_url`.
- `position` starts at 1. The error does not contain the invalid name, because it can contain a secret by mistake.
- No argument contains a header value, a body, a token, a password, or the text of a library error.
