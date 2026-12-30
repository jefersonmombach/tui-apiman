# Data Model: HTTP Protocol Crate

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-30

This document defines the entities of `apiman-proto-http` and their rules. The [contracts](./contracts/) define the
public functions. The entities of `apiman-core` do not change.

## Public entities

### HttpExecutor

| Field | Type | Rule |
|-------|------|------|
| `permitted_paths` | list of paths | The caller supplies it. The default is an empty list. |
| `proxy_rules` | proxy matcher or error | The executor reads the variables at creation. |
| `tls_cache` | map of `SettingsKey` to TLS configuration | At most 8 entries |
| `pool` | list of `IdleConnection` | At most 16 entries |
| `cookies` | cookie jar | One jar for each instance (FR-048) |

The executor is `Send` and `Sync`. A drop closes all idle connections and deletes all cookies.

### HttpUiDescriptor

It contains a fixed list of tabs. [http-api.md](./contracts/http-api.md#ui-descriptor) defines the tabs.

## Internal entities

### HttpRequest

The checked form of one `RequestModel`. The executor creates it before it opens a socket.

| Field | Type | Rule |
|-------|------|------|
| `method` | HTTP method | A valid HTTP token. The case does not change. The default is `GET`. |
| `url` | URL | The scheme is `http` or `https`. It has no user name, password, or fragment. |
| `headers` | list of `RequestHeader` | Enabled headers only |
| `body` | `BodyPlan` | |
| `timeout` | duration | The default is 30 seconds (FR-082). |

`RequestHeader` contains a name, a value, and an origin rule. The rule is "all origins" or "first origin only". These
headers go only to the first origin:

- `Authorization`, `Cookie`, `X-API-Key`, `Api-Key`, and `Host`
- The header of the `apikey` authentication, whatever its name

The list never contains a caller `Proxy-Authorization`, `Content-Length`, or `Transfer-Encoding` header (FR-080, FR-094).

### BodyPlan

| Variant | Content | Length |
|---------|---------|--------|
| `Empty` | none | 0 |
| `Bytes` | shared bytes and a content type | The number of bytes |
| `File` | `UploadFile` and a content type | The file size |
| `Multipart` | boundary and list of parts | The sum of all parts and separators |

Each multipart part contains text or an `UploadFile`. `UploadFile` contains the resolved path and the size.
The executor opens each file one time before the connect step, to prove that it is readable (FR-028).

### SettingsKey

Two requests share a TLS configuration only when all these values are equal:

- The CA path, with its file size and modification time
- The default trust store toggle and the insecure TLS toggle
- The selected client certificate paths, with their file sizes and modification times

### Route

One idle connection serves only requests with an equal route.

| Field | Rule |
|-------|------|
| `origin` | The scheme, host, and port of the target |
| `proxy` | The proxy address, or none |
| `settings` | The `SettingsKey` for HTTPS, or none for HTTP |

### IdleConnection

It contains the route, the `hyper` sender, the connection driver, and the time of the last use.

## State transitions

### One connection

```text
Open -> Busy -> Idle -> Busy
          |       |
          v       v
        Closed  Closed
```

| Change | Condition |
|--------|-----------|
| Open to Busy | The TCP, proxy, and TLS steps are complete. |
| Busy to Idle | The full response arrived, and the upload is complete. |
| Busy to Closed | An error occurs, the deadline passes, or the caller drops the future. |
| Idle to Busy | The route is equal, and the connection is ready. |
| Idle to Closed | The server closed it, it was idle for 60 seconds, or the pool is full. |

The pool examines idle connections only at the next request. No timer runs.

### One request

1. Check the protocol, method, URL, headers, authentication, and body.
2. Select the proxy and the client certificate for the current URL.
3. Get an idle connection or open a new one.
4. Send the request and receive the response head.
5. Store the cookies, if the cookie jar is on.
6. For a redirect inside the limit, apply the redirect rules and go to step 2.
7. Read the body into `ResponseBodyWriter` and return `ResponseModel`.

One deadline covers steps 1 to 7.

## Redirect rules

A step follows a 301, 302, 303, 307, or 308 response with a `Location` header.

| Status | Method | New method | Body |
|--------|--------|------------|------|
| 301, 302 | POST | GET | Removed |
| 301, 302 | other | No change | Sent again |
| 303 | HEAD | HEAD | Removed |
| 303 | other | GET | Removed |
| 307, 308 | all | No change | Sent again |

- When the step removes the body, it also removes the `Content-Type` header.
- A step never adds the `apikey` query pair to a redirect URL.
- When the redirect limit is 0, the executor returns the 3xx response.
- When one more redirect would exceed the limit, the executor returns an error.

## Fixed limits

| Limit | Value |
|-------|-------|
| Default timeout | 30 seconds |
| Idle connections | 16 |
| Idle time | 60 seconds |
| TLS configurations | 8 |
| Upload buffer | 64 KiB |
| Body bytes of a followed redirect | 64 KiB |
