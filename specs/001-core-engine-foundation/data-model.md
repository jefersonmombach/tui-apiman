# Data Model: Core and Engine Foundation

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-29

This document defines the entities, their fields, and their rules. The [contracts](./contracts/) define the
public functions.

## Domain entities (`apiman-core`)

### ProtocolKind

A text identifier in an `Arc<str>` or a static string.

- The constants are `HTTP`, `GRAPHQL`, `GRPC`, and `WEBSOCKET`.
- A custom identifier contains 1 to 64 characters from `a-z`, `0-9`, and `-`.
- Two values are equal when their text is equal.

### RequestModel

| Field | Type | Rule |
|-------|------|------|
| `name` | text | The file name is the default. |
| `protocol` | `ProtocolKind` | It comes from `info.type`. |
| `folder_path` | relative path | It is empty for a request in the root directory. |
| `headers` | list of `Header` | gRPC uses the `metadata` key for this list. |
| `payload` | `Node` | The protocol section without the headers. |
| `tags` | list of text | |
| `variables` | list of `Variable` | Request variables. |
| `assertions` | list of `Assertion` | |
| `captures` | list of `Capture` | |
| `options` | `RequestOptions` | |

`Header` contains `name`, `value`, and `disabled`. The engine does not send disabled headers.

### RequestOptions

| Field | Default | Source |
|-------|---------|--------|
| `timeout` | none | `settings.timeout` in milliseconds. The value 0 means "not set". |
| `max_redirects` | 5 | `settings.maxRedirects`. If `followRedirects` is false, the value is 0. |
| `use_system_proxy` | true | `config.proxy.disabled` |
| `use_cookie_jar` | true | Run time only |
| `ca_path` | none | Run time only |
| `use_default_trust_store` | true | Run time only |
| `client_certificates` | empty list | `clientCertificates` in the collection and the environment |
| `allow_insecure_tls` | false | Run time only |

The writer MUST NOT write the fields that have the source "Run time only" (FR-085).

`ClientCertificate` contains a domain, an optional passphrase, and the certificate files. The executor
compares the domain with the request host.

### ResponseModel

| Field | Type | Rule |
|-------|------|------|
| `status` | unsigned integer | The protocol crate selects the code. |
| `headers` | list of name and value | The list keeps repeated headers. |
| `elapsed` | duration | |
| `byte_size` | 64-bit integer | It equals the body size. |
| `body` | `ResponseBody` | |

### ResponseBody

A `ResponseBodyWriter` receives chunks and then becomes a `ResponseBody`.

```text
InMemory --(total size exceeds the RAM limit)--> OnDisk --(drop)--> file deleted
```

- The default RAM limit is 10 MiB.
- A size equal to the RAM limit stays in RAM.
- The change to disk is permanent for one body.
- `bytes()` returns `None` for a body on disk. `reader()` works for both states.

### Assertion

| Field | Rule |
|-------|------|
| `expression` | See [assertion-expressions.md](./contracts/assertion-expressions.md). |
| `operator` | The model keeps unknown text. The engine records a failure for it. |
| `value` | Optional text. The engine resolves variables in it. |
| `disabled` | The engine ignores a disabled assertion. |

### Capture

A capture comes from an action with type `set-variable`, phase `after-response`, and scope `runtime`.

- The fields are `variable`, `expression`, and `disabled`.
- Each other action stays in the file. The engine records a warning for it.

### Variable, Environment, and scopes

- `Variable` contains `name`, `value`, `secret`, and `disabled`.
- If a value has variants, the selected variant applies. Without a selection, the first variant applies.
- `Environment` contains `name`, a list of `Variable`, and an optional `.env` path.
- Without a `.env` path or an active environment, the `.env` file in the collection root directory applies.
  If this default file does not exist, the `.env` scope is empty (FR-117).
- A relative `.env` path starts at the collection root directory. A missing file gives `CoreError::NotFound`.
  A missing file with the name `.env.<environment>` in this directory counts as empty (FR-118).
- A disabled variable is not visible to the resolver.

The resolver uses the first value in this order:

| Order | Scope | Expands tokens |
|-------|-------|----------------|
| 1 | Captured values | No |
| 2 | Caller overrides | No |
| 3 | Request variables | Yes |
| 4 | Folder variables, nearest folder first | Yes |
| 5 | Active environment | Yes |
| 6 | `.env` values | No |
| 7 | Collection defaults | Yes |

A secret environment variable has no value in the file. The resolver uses these steps:

1. If the caller permits the name, look in the process environment.
2. Look in the `.env` file.
3. If no value exists, the variable is undefined.

If the caller does not permit the name and the `.env` file lacks it, strict mode returns
`CoreError::ProcessVariableNotPermitted`. The resolver does not examine the process environment in this case.

The token `{{process.env.NAME}}` uses only the `.env` value of `NAME`. If the active environment declares
`NAME` with the `secret: true` flag, the rule for secret variables applies. No other scope applies.

## Collection storage (`apiman-core`)

### Node

| Variant | Content |
|---------|---------|
| Scalar | Text and a flag for plain or quoted source text |
| Sequence | List of `Node` |
| Mapping | Ordered list of key and `Node` |

- Plain text follows the YAML 1.2 core schema for `null`, booleans, and numbers.
- The parser expands aliases into copies, within the limits.
- The parser keeps unknown keys and records a warning for each one.
- The parser rejects duplicate keys, complex keys, custom tags, and more than one document.

### Collection

| Field | Content |
|-------|---------|
| `root` | Canonical directory path |
| `items` | Tree of `IndexItem`, with `ItemId` as identifier |
| `cache` | Documents that the caller opened |

`IndexItem` contains the identifier, kind, path, name, protocol, `seq`, tags, and an optional scan error. It
contains no headers, body, or assertions.

The scan uses these rules:

- It ignores hidden files, `.apiman-*.tmp` files, `node_modules`, and files without the `.yml` extension.
- `opencollection.yml`, `folder.yml`, and the root `environments` directory are not requests.
- A folder without `folder.yml` uses the directory name.
- Items sort by `seq` and then by file name. Items without `seq` come last.
- A file with an invalid `info` section stays in the index with its error.

An item has these states:

```text
Indexed --open--> Loaded --unload--> Indexed
Indexed --open--> CoreError (the item stays Indexed)
```

### RequestDocument

| Field | Content |
|-------|---------|
| `path` | Path of the file |
| `tree` | `Node` tree of the full file |
| `model` | `RequestModel` |
| `warnings` | List of unknown fields, with a path for each field |
| `fingerprint` | Length and hash of the loaded bytes, or `Absent` for a new file |

The writer merges the model into the tree and returns one of these results:

| Condition | Result |
|-----------|--------|
| The tree has no changes. | `Unchanged`, with no file access |
| The model adds or changes the value of a `secret: true` variable. | `CoreError::SecretValue` (FR-120) |
| The target differs from the fingerprint. | `CoreError::WriteConflict`, unless the caller permits it |
| The target contains comments. | `CoreError::CommentLoss`, unless the caller permits it |
| All checks pass. | `Written`, and the document gets a new fingerprint |

### Canonical key order

| Mapping | Order |
|---------|-------|
| Request file | `info`, protocol section, `runtime`, `settings`, `examples`, `docs`, `app` |
| `opencollection.yml` | `opencollection`, `info`, `config`, `items`, `request`, `docs`, `bundled`, `extensions` |
| `folder.yml` | `info`, `items`, `request`, `docs` |
| Environment file | `name`, `extends`, `color`, `description`, `variables`, `externalSecrets`, `clientCertificates`, `dotEnvFilePath` |
| `info` in a request | `name`, `type`, `seq`, `tags`, `description` |
| `http` | `method`, `url`, `headers`, `params`, `body`, `auth` |
| `runtime` | `variables`, `scripts`, `assertions`, `actions` |

An environment file has no `info` section in the official schema. Other mappings use the schema order.
Unknown keys come last, in source order.

### Input limits

| Limit | Value |
|-------|-------|
| YAML file size | 32 MiB |
| YAML nesting depth | 64 levels |
| Nodes in one document after alias expansion | 1,000,000 |
| Text bytes in one document after alias expansion | 32 MiB |
| Directory depth | 64 levels |
| `.env` file size | 1 MiB |
| Variable expansion depth | 64 levels |
| Variable expansions in one text | 10,000 |
| Text bytes after variable expansion | 32 MiB |

### Redaction rules

- The header set contains the names in FR-050 and the names that the caller adds. Names use lowercase.
- The value set contains these values:
  - Each non-empty value of a variable with the `secret: true` flag
  - Each non-empty caller override for a variable with the `secret: true` flag
  - Each other caller override of 6 or more characters
  - Each `.env` value of 6 or more characters
  - Each captured value of 6 or more characters
  - Each non-empty certificate passphrase, after variable substitution
- For each value, the set also contains the percent-encoded form and the escaped JSON form (FR-119).
- Secrets that overlap in a text get one marker.
- The redactor does not find other encodings, such as Base64.

### I18nCatalog

- It contains the English map and one optional map for the selected locale.
- The lookup order is the selected locale, English, and then the key itself.
- Keys use lowercase words with dots, such as `error.yaml.invalid_field`.
- Arguments use the form `{name}`.

## Execution entities (`apiman-engine`)

### RunOptions

| Field | Default |
|-------|---------|
| `environment` | none |
| `overrides` | empty map |
| `process_variables` | empty list. It contains the process variable names that the caller permits (FR-093). |
| `stop_on_failure` | false |
| `timeout` | none. If the request also has a timeout, the lower value applies. If both have no timeout, 30 seconds apply. |
| `ram_limit` | 10 MiB |
| `strict_variables` | true |
| `skip_all_headers` | false |
| `sensitive_headers` | empty list |
| `temp_dir` | system temporary directory |
| `tls` | `TlsOptions` with `ca_path`, `use_default_trust_store`, and `allow_insecure_tls`. The defaults are equal to the defaults in `RequestOptions`. |
| `use_cookie_jar` | true |

### RunReport

| Entity | Fields |
|--------|--------|
| `RunReport` | `schema_version`, `name`, `status`, `started_at`, `duration_ms`, `summary`, `warnings`, `steps` |
| `Summary` | Step counts by status, and assertion counts by result |
| `StepResult` | `name`, `path`, `protocol`, `status`, `response`, `assertions`, `captures`, `warnings`, `error` |
| `ResponseSummary` | `status_code`, `duration_ms`, `byte_size`, `headers`, `body_on_disk` |
| `AssertionResult` | `expression`, `operator`, `expected`, `actual`, `passed`, `error` |
| `CaptureResult` | `variable`, `passed`, `error`. It never contains the value. |

`RunReport.warnings` contains the warnings for collection, folder, and environment files. A step contains the
warnings for its request file.

The report limits `actual` to 256 characters. An assertion on the full body (`res.body`) has no `actual`, because
a report must not contain a full response body (FR-095). It masks `actual` and `expected` for a sensitive header. During the
run, the engine keeps up to 4,096 characters of `actual`. The final pass redacts, sanitizes, and then shortens
this text.

If the protocol of a damaged file is unknown, `StepResult.protocol` is empty text.

### Status rules

| Step status | Condition |
|-------------|-----------|
| `passed` | The request completed. All assertions and captures passed. |
| `failed` | An assertion or a capture failed. |
| `error` | The request did not complete. Examples are a timeout, a missing executor, or an undefined variable. |
| `cancelled` | The caller cancelled the run during this step. |
| `skipped` | The step did not start. |

```text
Pending --> Running --> passed | failed | error | cancelled
Pending --> skipped
```

- A run is `cancelled` after a cancellation.
- A run is `failed` when one step is `failed` or `error`. If not, the run is `passed`.
- A status code such as 500 does not fail a step without an assertion.
- After `stop_on_failure`, the report marks the remaining steps as `skipped`.
