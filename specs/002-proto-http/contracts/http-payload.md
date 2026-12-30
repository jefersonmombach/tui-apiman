# Contract: HTTP Payload

**Plan**: [../plan.md](../plan.md) | **Error keys**: [error-keys.md](./error-keys.md)

`HttpExecutor` reads the `payload` node and the `headers` list of `RequestModel`. The official OpenCollection schema
defines the field names. A field with an incorrect type gives `error.http.invalid_field`.

## Request fields

| Field | Rule |
|-------|------|
| `method` | A missing method means `GET`. The executor does not change the case. |
| `url` | Required. It must contain `://` and the scheme `http` or `https`. |
| `params` | Entries with `type: query` or `type: path`. The executor ignores disabled entries. |
| `body` | One body, or a list of variants |
| `auth` | One authentication section. A missing section means no authentication. |

## URL sequence

1. Reject a URL without `://`.
2. Replace each `:name` path segment that has an enabled path parameter. Percent-encode the value.
3. Parse the URL, and check the scheme.
4. Remove the fragment. Reject a user name or password.
5. Compare each enabled query parameter with the pairs in the URL. One pair matches one entry.
6. Add the entries that have no matching pair. Keep their order.
7. Add the `apikey` pair when its placement is `query`.

The replacement uses a full path segment. `/users/:id` matches `id`. `/users/x:id` does not match.

## Body types

| `type` | Data | Default `Content-Type` |
|--------|------|------------------------|
| `json` | text | `application/json` |
| `xml` | text | `application/xml` |
| `text` | text | `text/plain` |
| `sparql` | text | `application/sparql-query` |
| `form-urlencoded` | list of fields | `application/x-www-form-urlencoded` |
| `multipart-form` | list of parts | `multipart/form-data` with the boundary |
| `file` | list of files | The `contentType` of the file, or `application/octet-stream` |

- A list of variants gives the variant with `selected: true`. Without a selection, it gives the first variant.
- The same rule applies to the `file` list.
- The `file` type supplies raw byte bodies (FR-023). A YAML text value cannot contain all byte values.
- A multipart file field with many paths gives one part for each path.
- The `contentType` of a multipart part applies to that part. The default for a file part is
  `application/octet-stream`.
- Another type gives `error.http.unsupported_body`.

## File paths

| Request source | Base of a relative path | Permitted files |
|----------------|-------------------------|-----------------|
| Collection | Collection root directory | The collection directory and the permitted paths |
| No collection | Current working directory | The permitted paths only |

The rules apply to upload files and mTLS files. They do not apply to the CA path (FR-071).

The executor accepts only regular files. It opens each file for reading before the connect step. A file that it cannot
open gives an error, and the server receives no request (FR-028).

## Authentication

| `type` | Fields | Result |
|--------|--------|--------|
| `basic` | `username`, `password` | `Authorization: Basic <base64>` |
| `bearer` | `token` | `Authorization: Bearer <token>` |
| `apikey` | `key`, `value`, `placement` | The header `key`, or a query pair |

- A missing `basic` field means empty text.
- An empty `token` or `key` gives `error.http.auth_field_missing`. A missing `value` means empty text.
- A missing `placement` means `header`. A value other than `header` or `query` gives `error.http.invalid_field`.
- A header `key` that step 2 of the header rules removes also gives `error.http.invalid_field`.
- Every other type gives `error.http.unsupported_auth`. The text `inherit` also gives this error, because the engine
  replaces it before the call.

## Header rules

The executor makes the request headers in this sequence:

1. Take all enabled caller headers. Keep repeated names.
2. Remove `Content-Length`, `Transfer-Encoding`, and `Proxy-Authorization`.
3. Replace the caller header that has the name of the authentication header.
4. Add `Content-Type` when the body needs it and the caller has none.
5. Add `User-Agent: tui-apiman/<version>` when the caller has none.
6. Add the stored cookies when the cookie jar is on.
7. Add the body length, and add `Host` when the caller has none. The `hyper` connection does not add `Host`.
8. Add `Proxy-Authorization` from the proxy variable only to a request that the proxy reads. This request is a `CONNECT`
   request or a request with the absolute URL form.
