# Feature Specification: HTTP Protocol Crate

**Feature Branch**: `002-proto-http`

**Created**: 2026-12-30

**Status**: Draft

**Input**: User description: "Specify the second feature for tui-apiman: the apiman-proto-http crate.
This feature adds HTTP/REST protocol support to the Cargo workspace."

## Overview

This feature defines the `apiman-proto-http` crate. The crate implements `ProtocolExecutor` and
`ProtocolUiDescriptor` from `apiman-core` for HTTP and HTTPS. It enforces the TLS rules, proxy rules,
timeout limits, and redirect limits. It streams each response into `ResponseBody`. The tests run full
collections through `apiman-engine` against a local mock server.

In this document, "feature 001" is the specification in `specs/001-core-engine-foundation`.

### In Scope

- The `crates/apiman-proto-http` crate as a workspace member
- `HttpExecutor`, which implements `ProtocolExecutor` for HTTP and HTTPS requests
- `HttpUiDescriptor`, which implements `ProtocolUiDescriptor` with i18n keys
- TLS through `rustls`, with custom CA files and mTLS
- The `basic`, `bearer`, and `apikey` authentication types
- System proxy rules, the cookie jar toggle, the timeout limit, and the redirect limit
- Response streams into `ResponseBody` with the configured RAM limit
- Unit tests and integration tests that use a local mock server

### Out of Scope

- Changes to `apiman-core` trait signatures or to the `apiman-engine` runner logic
- GraphQL, gRPC, and WebSocket code
- `apiman-tui`, terminal screens, keyboard shortcuts, and mouse input
- `apiman-cli`, CLI flags, exit codes, and installer scripts
- OpenSSL and all other C TLS libraries
- All other authentication types, such as `digest`, `oauth1`, `oauth2`, `awsv4`, `ntlm`, and `wsse`
- Git commands and request scripting
- Tests that call external internet hosts

## Clarifications

### Session 2026-12-30

- Q: Which authentication types does `HttpExecutor` support? → A: `basic`, `bearer`, and `apikey`. Every other type
  returns a `CoreError`.
- Q: Does `HttpExecutor` decompress a compressed response body? → A: No. It stores the exact bytes that it receives.
- Q: Which local files can `HttpExecutor` read when a request does not come from a collection? → A: Only the paths that
  the caller explicitly permits.
- Q: How does the `domain` of a client certificate match a request host? → A: By the exact host name, or by a leading
  `*.` wildcard for one label.
- Q: What does `HttpExecutor` do with a URL that has no scheme? → A: It returns a missing-scheme `CoreError` and sends
  no request.
- Q: Does `HttpExecutor` add a `User-Agent` header when the request has none? → A: Yes. It adds
  `tui-apiman/<version>`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Build HTTP Support in Isolation (Priority: P1)

As a developer, I want an isolated HTTP crate so that builds exclude unwanted protocols.

**Why this priority**: All other stories need this crate. The crate boundaries are hard to correct later.

**Independent Test**: Build the crate alone and examine its normal dependencies.

**Acceptance Scenarios**:

1. **Given** a clean workspace, **When** a developer runs `cargo test -p apiman-proto-http`, **Then** all
   tests pass.
2. **Given** the normal dependencies of `apiman-proto-http`, **When** a developer runs `cargo tree`,
   **Then** the list contains no OpenSSL, TUI, or other protocol crates.
3. **Given** the normal dependencies of `apiman-proto-http`, **When** a developer runs `cargo tree`,
   **Then** the list does not contain `apiman-engine`.

---

### User Story 2 - Run HTTP Methods and Payloads (Priority: P1)

As a test engineer, I want complete REST method and body support so that collections test real APIs.

**Why this priority**: This story supplies the primary function of the crate.

**Independent Test**: Send each method and each body type to a mock server. Examine the data that the
server receives.

**Acceptance Scenarios**:

1. **Given** a mock server, **When** `HttpExecutor` sends GET, POST, PUT, PATCH, DELETE, HEAD, or OPTIONS,
   **Then** the `ResponseModel` matches the server response.
2. **Given** a JSON, raw text, form-urlencoded, or multipart body, **When** `HttpExecutor` sends it,
   **Then** the server receives a valid payload.
3. **Given** a multipart file field, **When** `HttpExecutor` uploads it, **Then** it streams the bytes from
   disk.
4. **Given** `basic`, `bearer`, or `apikey` authentication, **When** `HttpExecutor` sends the request, **Then**
   the server receives the correct credentials.
5. **Given** an unsupported authentication type, **When** `HttpExecutor` runs, **Then** it returns a `CoreError`.
   The server receives no request.

---

### User Story 3 - Stream Large Responses With Bounded RAM (Priority: P2)

As a user, I want large responses on disk so that HTTP payloads stay inside the RAM limit.

**Why this priority**: Low RAM use is a primary goal of the project. Small responses already work without
this story.

**Independent Test**: Read responses below, at, and above the RAM limit from a mock server.

**Acceptance Scenarios**:

1. **Given** a response larger than the RAM limit, **When** `HttpExecutor` reads it, **Then** the bytes go to
   a temporary file.
2. **Given** a chunked response with no `Content-Length` header, **When** `HttpExecutor` reads it, **Then** it
   records the exact byte size.
3. **Given** a `ResponseBody` handle with a temporary file, **When** the caller drops the handle, **Then** the
   temporary file disappears.

---

### User Story 4 - Apply Corporate TLS, mTLS, and Proxy Rules (Priority: P2)

As an enterprise engineer, I want custom TLS and proxy options so that requests pass internal gateways.

**Why this priority**: Company networks block requests without these options. Safe TLS defaults also
protect all other users.

**Independent Test**: Use a local HTTPS server, a local mTLS server, and a local proxy with test
certificates.

**Acceptance Scenarios**:

1. **Given** a local HTTPS server with a test CA, **When** `RequestOptions` supplies that CA file, **Then**
   the request succeeds.
2. **Given** a missing or invalid CA file, **When** `HttpExecutor` runs, **Then** it returns a structured
   `CoreError`.
3. **Given** the default `RequestOptions`, **When** the server uses an untrusted certificate, **Then**
   `HttpExecutor` rejects the connection.
4. **Given** the opt-in insecure TLS toggle, **When** `HttpExecutor` runs, **Then** it accepts the untrusted
   test certificate.
5. **Given** an mTLS server, **When** `RequestOptions` supplies a valid client certificate, **Then** the
   request succeeds.
6. **Given** a local proxy in the system proxy variables, **When** proxy use is on, **Then** `HttpExecutor`
   sends the traffic through that proxy.
7. **Given** a local proxy in the system proxy variables, **When** proxy use is off, **Then** `HttpExecutor`
   connects directly to the server.

---

### User Story 5 - Protect Credentials and Handle Errors Safely (Priority: P2)

As a security reviewer, I want safe redirects and safe error text so that requests do not leak secrets.

**Why this priority**: A leaked credential causes direct harm to users. CI systems often store error text
where many people can read it.

**Independent Test**: Cause redirects and failures with known secret values. Search the second request and
the error text for those values.

**Acceptance Scenarios**:

1. **Given** a cross-origin redirect, **When** `HttpExecutor` follows it, **Then** it removes the
   `Authorization` and `Cookie` headers of the request.
2. **Given** a request with `Authorization` or `Cookie` headers, **When** the request fails, **Then** the error
   text omits those values.
3. **Given** a malformed URL or a slow server, **When** `HttpExecutor` runs, **Then** it returns a structured
   `CoreError` with an i18n key.

---

### User Story 6 - Run HTTP Collections Through the Engine (Priority: P3)

As a test engineer, I want `apiman-engine` to run `HttpExecutor` so that E2E flows pass variables across
requests.

**Why this priority**: This story proves the full result of features 001 and 002. It is last because it
needs the other stories.

**Independent Test**: Run a sample collection with `apiman-engine` and `HttpExecutor` against a mock
server. Validate both report formats.

**Acceptance Scenarios**:

1. **Given** a two-step collection, **When** step 1 returns a token, **Then** step 2 sends that token.
2. **Given** assertions on status, header, body, and time, **When** the run completes, **Then**
   `apiman-engine` produces valid JSON and JUnit XML reports.

### Edge Cases

Requests:

- **Unsupported URL scheme such as `ftp://`**: `HttpExecutor` returns an invalid-scheme `CoreError`.
- **URL without a scheme such as `localhost:3000/users`**: `HttpExecutor` returns a missing-scheme `CoreError` and
  sends no request. The i18n key is different from the invalid-scheme key.
- **Same query parameter in the URL and in the parameter list**: `HttpExecutor` sends the parameter one time.
- **Path parameter with no value in the parameter list**: `HttpExecutor` keeps the URL segment unchanged.
- **Empty file in a multipart field**: `HttpExecutor` sends a valid part with zero bytes.
- **Missing file in a multipart field**: `HttpExecutor` returns a not-found `CoreError` and sends no request.
- **Upload file outside the collection directory**: `HttpExecutor` returns a `CoreError` unless the caller
  permits the path.
- **Upload file for a request without a collection**: `HttpExecutor` returns a `CoreError` and sends no request, unless
  the caller permits the path.
- **Authentication and a caller header with the same name**: `HttpExecutor` sends only the authentication value.
- **Caller `User-Agent` header**: `HttpExecutor` sends only the caller value.
- **URL with a user name or password**: `HttpExecutor` returns a `CoreError` and sends no request.
- **Caller `Proxy-Authorization` header**: `HttpExecutor` does not send the header.
- **`bearer` authentication without a token**: `HttpExecutor` returns a `CoreError` and sends no request.

Responses:

- **Invalid UTF-8 bytes in a response body**: `ResponseBody` stores the raw bytes without an error.
- **Compressed response body such as `gzip`**: `ResponseBody` stores the compressed bytes. `ResponseModel` keeps the
  `Content-Encoding` header.
- **Response size equal to the RAM limit**: `ResponseBody` keeps the bytes in RAM.
- **Response size 1 byte above the RAM limit**: `ResponseBody` writes the bytes to disk.
- **Repeated `Set-Cookie` headers**: `ResponseModel` keeps every `Set-Cookie` value.
- **Server disconnects during the body**: `HttpExecutor` returns a transport `CoreError` and deletes the
  temporary file.

Redirects and cookies:

- **Redirect loop above the redirect limit**: `HttpExecutor` stops and returns a redirect-limit `CoreError`.
- **Redirect limit of 0**: `HttpExecutor` returns the 3xx response and does not follow `Location`.
- **3xx response without a `Location` header**: `HttpExecutor` returns the 3xx response.
- **Redirect to an unsupported scheme**: `HttpExecutor` returns an invalid-scheme `CoreError`.
- **Cross-origin redirect with an `Authorization` header**: `HttpExecutor` removes the header on the second
  request.
- **`Set-Cookie` response while cookies are off**: The next request sends no stored cookie.

TLS, limits, and cancellation:

- **Custom CA without the default trust store**: `HttpExecutor` rejects a server certificate that only the
  default trust store accepts.
- **No default trust store and no custom CA**: `HttpExecutor` returns a TLS configuration `CoreError`. The result is the
  same when the default trust store is empty.
- **No trust store with the insecure TLS toggle**: `HttpExecutor` connects, because it does not verify the certificate.
- **Invalid CA file with the insecure TLS toggle**: `HttpExecutor` returns a `CoreError` for an HTTPS target.
- **Invalid CA file for an HTTP target**: `HttpExecutor` sends the request and does not read the CA file.
- **No client certificate matches the host**: `HttpExecutor` connects without a client certificate.
- **Request above the timeout limit**: `HttpExecutor` stops the transfer and returns a timeout `CoreError`.
- **Caller cancels a slow upload or download**: The dropped future releases the socket and the temporary file.

## Requirements *(mandatory)*

### Functional Requirements

FR-001 to FR-060 keep the numbers of the user description.

#### Crate Structure and Dependencies

- **FR-001**: The root `Cargo.toml` file MUST include `crates/apiman-proto-http` as a workspace member.
- **FR-002**: The normal dependencies MUST contain only `apiman-core` and minimal network crates. These crates MUST be
  pure Rust, except the cryptography provider of `rustls`.
- **FR-003**: The normal dependencies MUST NOT contain `apiman-engine`, TUI crates, or other protocol crates.
- **FR-004**: Only the dev-dependencies can contain `apiman-engine` and a local mock server.
- **FR-005**: The crate MUST use `rustls` for TLS. It MUST NOT link OpenSSL or any other C TLS library.
- **FR-006**: The crate MUST enable only the minimal required features of Tokio and the HTTP client.
- **FR-007**: All source code, comments, and documentation MUST be in English.
- **FR-008**: The crate MUST pass `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`.

#### Executor and UI Descriptor Contracts

- **FR-009**: `HttpExecutor` MUST implement `ProtocolExecutor` for `ProtocolKind::HTTP`. It MUST have `Send`
  and `Sync` bounds.
- **FR-010**: `HttpExecutor` MUST have a public constructor. Callers MUST be able to add the executor to
  `ExecutorRegistry`.
- **FR-011**: `HttpUiDescriptor` MUST implement `ProtocolUiDescriptor` for `ProtocolKind::HTTP`. It MUST NOT
  contain terminal rendering code.
- **FR-012**: `HttpUiDescriptor` MUST supply i18n keys for the method, URL, parameters, headers, body,
  authentication, and options.
- **FR-013**: `HttpUiDescriptor` MUST supply editor hints for JSON, XML, and plain text bodies.
- **FR-014**: `HttpExecutor` MUST return a structured `CoreError` for a request with another `ProtocolKind`.

#### HTTP Methods, URLs, and Headers

- **FR-015**: `HttpExecutor` MUST support the GET, POST, PUT, PATCH, DELETE, HEAD, and OPTIONS methods.
- **FR-016**: `HttpExecutor` MUST send a custom method that is a valid HTTP token. It MUST return a `CoreError`
  for an invalid token.
- **FR-017**: `HttpExecutor` MUST validate the target URL. It MUST accept only the `http` and `https` schemes.
  It MUST NOT add a scheme to a URL without `://`. It MUST return a missing-scheme `CoreError` for that URL.
- **FR-018**: `HttpExecutor` MUST add each enabled query parameter to the URL query. It MUST percent-encode
  each added name and value.
- **FR-019**: `HttpExecutor` MUST return a `CoreError` for an invalid header name or an invalid header value.
- **FR-020**: `ResponseModel` MUST contain every value of a repeated response header, in the received order.
- **FR-021**: `ResponseModel` MUST contain response header names in lowercase. All header name comparisons
  MUST ignore case.

#### Request Body Handling

- **FR-022**: `HttpExecutor` MUST support requests without a body.
- **FR-023**: `HttpExecutor` MUST support raw text bodies and raw byte bodies. A `Content-Type` header from the
  caller MUST have priority.
- **FR-024**: `HttpExecutor` MUST send JSON and XML bodies as unchanged UTF-8 bytes.
- **FR-025**: `HttpExecutor` MUST support `application/x-www-form-urlencoded` bodies.
- **FR-026**: `HttpExecutor` MUST support `multipart/form-data` bodies with text fields and file fields.
- **FR-027**: `HttpExecutor` MUST stream each multipart file from disk. It MUST NOT load the full file into
  RAM.
- **FR-028**: `HttpExecutor` MUST return a `CoreError` when an upload file does not exist or is not readable. It
  MUST NOT send that request.

#### Response Streams and Bounded RAM

- **FR-029**: `HttpExecutor` MUST read each response body in bounded chunks.
- **FR-030**: `HttpExecutor` MUST write each chunk to `ResponseBody` with the RAM limit of the
  `ExecutionContext`.
- **FR-031**: `HttpExecutor` MUST NOT hold a full response above the RAM limit in RAM.
- **FR-032**: The response bytes MUST go to disk when the total byte count exceeds the RAM limit.
- **FR-033**: `ResponseModel` MUST contain the exact status code, headers, elapsed time, and received byte
  count.
- **FR-034**: Responses to HEAD requests, 204 responses, and 304 responses MUST have zero body bytes. They MUST
  NOT create a temporary file.
- **FR-035**: `HttpExecutor` MUST support chunked responses without a `Content-Length` header.
- **FR-036**: `HttpExecutor` MUST keep binary bytes and non-UTF-8 bytes unchanged. It MUST NOT decompress a
  response body.
- **FR-037**: When the caller drops the future, `HttpExecutor` MUST stop the transfer. It MUST also delete the
  temporary file.

#### TLS, mTLS, Proxy, Cookies, and Limits

- **FR-038**: `HttpExecutor` MUST verify TLS certificates by default on every HTTPS request.
- **FR-039**: `HttpExecutor` MUST skip TLS verification only when `RequestOptions` explicitly permits it.
- **FR-040**: `HttpExecutor` MUST load custom CA certificates in PEM format from the CA path in
  `RequestOptions`.
- **FR-041**: `HttpExecutor` MUST trust only the custom CA when `RequestOptions` turns off the default trust
  store.
- **FR-042**: `HttpExecutor` MUST support mTLS with a certificate file and a private key file in PEM format.
- **FR-043**: For an HTTPS target, `HttpExecutor` MUST return a structured `CoreError` when a CA file or an mTLS file is
  missing or invalid. An mTLS file counts only when its `domain` matches the host. An HTTP target uses none of these
  files.
- **FR-044**: `HttpExecutor` MUST obey the `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, and `NO_PROXY` variables by
  default.
- **FR-045**: `HttpExecutor` MUST ignore all proxy settings when `RequestOptions` turns off proxy use.
- **FR-046**: `HttpExecutor` MUST use a cookie jar only when `RequestOptions` keeps cookies on.
- **FR-047**: When cookies are off, `HttpExecutor` MUST NOT send stored cookies. It MUST NOT store `Set-Cookie`
  values.
- **FR-048**: Separate collection runs MUST NOT share cookies. Each `HttpExecutor` instance MUST have its own
  cookie jar.
- **FR-049**: `HttpExecutor` MUST apply the timeout of `RequestOptions` to the connect phase and to the total
  request. The total includes all redirects and the full response body.
- **FR-050**: `HttpExecutor` MUST enforce the redirect limit of `RequestOptions`. It MUST NOT follow redirects
  when the limit is 0.
- **FR-051**: `HttpExecutor` MUST remove the `Authorization`, `Proxy-Authorization`, and `Cookie` headers of the
  request on a cross-origin redirect. FR-076 and FR-088 add more headers.
- **FR-052**: `HttpExecutor` MUST have one connection pool. It MUST use an open connection again for sequential requests
  with the same origin and identical client settings.

#### Error Mapping and Security Rules

- **FR-053**: `HttpExecutor` MUST map each of these failures to a `CoreError`:
  - DNS, connect, and transport failures
  - Timeout and redirect failures
  - TLS failures
  - URL, header, and file failures
- **FR-054**: Each returned error MUST have an i18n key. The key MUST identify the failure type.
- **FR-055**: Error text MUST NOT contain literal `Authorization`, `Proxy-Authorization`, `Cookie`, or
  `Set-Cookie` values. FR-081 and FR-089 add more values.
- **FR-056**: Error text and diagnostic logs MUST NOT contain the query string of a URL. This rule protects
  secret query values that the crate cannot identify.
- **FR-057**: The crate MUST NOT write to stdout or stderr.
- **FR-058**: The crate MUST NOT collect or send telemetry data.
- **FR-059**: The English (`en`) catalog MUST contain the text of every HTTP error key and every UI key.
- **FR-060**: Tests MUST verify that every HTTP error key and every UI key exists in the English catalog.

#### Added Requirements

These requirements were not in the user description. They close gaps between the description, the
constitution, feature 001, and the official OpenCollection schema.

Authentication:

- **FR-061**: `HttpExecutor` MUST support the `basic`, `bearer`, and `apikey` authentication types of the official
  schema.
- **FR-062**: `HttpExecutor` MUST return a `CoreError` for every other authentication type. It MUST NOT send that
  request (FR-115 of feature 001).

Request data:

- **FR-063**: `HttpExecutor` MUST NOT send disabled headers, parameters, form fields, or multipart fields.
- **FR-064**: `HttpExecutor` MUST replace each `:name` segment of the URL path with the matching path parameter.
  It MUST percent-encode the value.
- **FR-065**: `HttpExecutor` MUST NOT send a query parameter twice when the URL query already contains the same
  name and value. Each pair in the URL query MUST match only one entry in the parameter list.
- **FR-066**: When the caller supplies no `Content-Type` header, `HttpExecutor` MUST set the value that matches
  the body type.
- **FR-067**: `HttpExecutor` MUST support the `file` body type of the official schema. It MUST stream that file
  from disk.
- **FR-068**: `HttpExecutor` MUST send only the selected variant when a request contains many body variants.

File safety:

- **FR-069**: When the request comes from a collection, `HttpExecutor` MUST resolve a relative file path from the
  collection root directory.
- **FR-070**: `HttpExecutor` MUST NOT read upload files or mTLS files outside the collection directory. The
  caller can explicitly permit another path. Without a collection, `HttpExecutor` MUST read only the permitted paths.
- **FR-071**: FR-070 MUST NOT apply to the CA path. Only the caller can supply that path.

Redirects, TLS, and proxies:

- **FR-072**: On a 303 response, `HttpExecutor` MUST change the method to GET and remove the body. A HEAD request
  MUST stay a HEAD request.
- **FR-073**: On a 301 or 302 response to a POST request, `HttpExecutor` MUST change the method to GET and remove
  the body.
- **FR-074**: On a 307 or 308 response, `HttpExecutor` MUST keep the method and send the body again. It MUST read
  uploaded files from disk again.
- **FR-075**: Two URLs have the same origin only when the scheme, host, and port are equal.
- **FR-076**: `HttpExecutor` MUST also remove the `X-API-Key` and `Api-Key` headers on a cross-origin redirect.
  Feature 001 classifies these headers as sensitive.
- **FR-077**: After a cross-origin redirect, `HttpExecutor` MUST send only the stored cookies that match the new
  URL.
- **FR-078**: `HttpExecutor` MUST send a client certificate only to a host that matches the `domain` of that
  certificate. It MUST do this check for each redirect. These rules define a match:
  - The comparison ignores case and does not include the port.
  - A `domain` without a wildcard matches only the same host name.
  - A leading `*.` matches exactly one label. `*.example.com` matches `api.example.com`. It does not match
    `example.com` or `a.b.example.com`.
  - The first matching certificate in the list applies.
- **FR-079**: `HttpExecutor` MUST return a `CoreError` when the certificate for the host uses PKCS#12 or an encrypted
  private key. FR-078 selects that certificate. `HttpExecutor` MUST NOT connect without the certificate.
- **FR-080**: `HttpExecutor` MUST NOT send a `Proxy-Authorization` header to a target server. It MUST ignore a caller
  header with that name. The proxy credentials MUST come only from the proxy variables.
- **FR-081**: Error text MUST NOT contain a user name or password from a target URL or a proxy URL.
- **FR-082**: When `RequestOptions` has no timeout, `HttpExecutor` MUST use a timeout of 30 seconds.

Authentication details:

- **FR-083**: For `basic`, `HttpExecutor` MUST send the user name and password in an `Authorization` header with the
  `Basic` scheme. A missing user name or password MUST count as empty text.
- **FR-084**: For `bearer`, `HttpExecutor` MUST send the token in an `Authorization` header with the `Bearer` scheme.
- **FR-085**: For `apikey`, `HttpExecutor` MUST send the key in a header or in the URL query. The `placement` field
  selects the location. The default location is a header.
- **FR-086**: `HttpExecutor` MUST return a `CoreError` for a missing or empty `bearer` token or `apikey` name. It MUST
  NOT send that request.
- **FR-087**: The authentication value MUST replace a caller header with the same name.
- **FR-088**: On a cross-origin redirect, `HttpExecutor` MUST remove the `apikey` header, whatever its name. It MUST
  NOT add an `apikey` query parameter to a redirect URL.
- **FR-089**: Error text MUST NOT contain a password, token, or key from the authentication section.

Default headers:

- **FR-090**: `HttpExecutor` MUST add the header `User-Agent: tui-apiman/<version>` when the request has no enabled
  `User-Agent` header. The version MUST be the crate version. The value MUST NOT contain user data or system data.
- **FR-091**: `HttpExecutor` MUST NOT add other headers, except the headers that these items need:
  - The HTTP protocol and the proxy
  - The request body
  - The authentication section and the cookie jar

Strict input rules:

- **FR-092**: `HttpExecutor` MUST return a `CoreError` for a target URL with a user name or password. It MUST NOT send
  that request. It MUST ignore a user name or password in a redirect URL.
- **FR-093**: `HttpExecutor` MUST return a `CoreError` for a path parameter with the value `.` or `..`. These values
  would change the target path.
- **FR-094**: `HttpExecutor` MUST ignore the caller headers `Content-Length` and `Transfer-Encoding`. It MUST calculate
  the body length itself.
- **FR-095**: `HttpExecutor` MUST add the stored cookies to a caller `Cookie` header. If a name occurs in both, it MUST
  send only the caller value.
- **FR-096**: When proxy use is on, `HttpExecutor` MUST return a `CoreError` for an invalid proxy variable. The same rule
  applies to a SOCKS proxy and an `https://` proxy. It MUST NOT connect directly instead.

### Key Entities

- **HttpExecutor**: The component that runs one HTTP request. It owns one connection pool and one cookie jar.
- **HttpUiDescriptor**: The metadata that a future interface uses to show an HTTP request editor.
- **HTTP payload**: The `http` section of a request file. It contains the method, URL, parameters, body, and
  authentication.
- **Client settings**: The TLS, mTLS, and proxy values that select a connection in the pool.
- **Cookie jar**: The stored cookies of one `HttpExecutor` instance. It exists only in RAM.
- **Permitted paths**: The files and directories outside the collection that the caller permits. Without a collection,
  they are the only readable upload files and mTLS files.
- **HTTP error key**: The i18n key that identifies one type of HTTP failure.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --check` passes with zero changes needed.
- **SC-002**: `cargo clippy --all-targets -- -D warnings` passes with zero warnings for every workspace crate.
- **SC-003**: `cargo test -p apiman-proto-http` passes with zero failed tests and zero internet access.
- **SC-004**: `cargo tree -p apiman-proto-http -e normal` shows zero OpenSSL, TUI, engine, or other protocol
  crates. The `openssl-probe` crate is permitted, because it contains no OpenSSL code.
- **SC-005**: Mock server tests cover all seven standard HTTP methods and one or more custom methods.
- **SC-006**: Mock server tests cover raw, JSON, form-urlencoded, and streamed multipart payloads.
- **SC-007**: Automated tests prove the disk write above the RAM limit. They also prove temporary file deletion
  on drop.
- **SC-008**: Local TLS tests prove these results:
  - Default rejection of an untrusted certificate
  - Success with a custom CA
  - Success with mTLS
  - No client certificate for a host that does not match the `domain`
  - Success with the opt-in insecure TLS toggle
- **SC-009**: Local proxy tests prove proxy use by default. They also prove direct connections when proxy use is
  off.
- **SC-010**: Automated tests prove cookie jar isolation, redirect limits, and header removal on cross-origin
  redirects.
- **SC-011**: Automated tests prove that error text omits `Authorization`, `Cookie`, and secret query values.
- **SC-012**: E2E tests through `apiman-engine` run a multi-step HTTP collection. They validate the JSON report
  and the JUnit XML report.
- **SC-013**: Automated tests prove that a collection cannot upload a file outside its directory without
  permission from the caller. They prove the same rule for a request without a collection.
- **SC-014**: `cargo test --workspace` passes with zero failed tests and no changes to `apiman-core` traits.
- **SC-015**: Mock server tests cover the three supported authentication types. They also prove that an unsupported
  type sends no request.
- **SC-016**: Mock server tests prove the default `User-Agent` header and its replacement by a caller header.

## Assumptions

Contracts from feature 001:

- `RequestOptions` has one timeout field and no separate connect timeout. The one value limits both the connect
  phase and the total request (FR-049).
- `apiman-engine` enforces the same timeout. A report can thus contain the timeout key of the engine or of
  `HttpExecutor`.
- `ExecutionContext` does not identify a run. For this reason, the caller creates one `HttpExecutor` instance for
  each run that needs isolated cookies (FR-048).
- The caller supplies permitted paths when it creates `HttpExecutor`, because `ExecutionContext` has no field for
  them.
- Without a collection, a relative file path starts at the current working directory. FR-070 still applies to the
  result.
- `RequestModel` does not contain the `forwardAuthorizationHeader`, `omitHeaders`, `httpVersion`, and `encodeUrl`
  settings. `HttpExecutor` thus does not apply them.
- New text in the English catalog of `apiman-core` is not a trait change. `apiman-engine` already keeps its keys
  in that catalog.

HTTP behavior:

- Bruno writes query parameters to the URL and also to the parameter list. FR-065 prevents duplicate parameters
  for these files.
- HTTP/1.1 is mandatory. HTTP/2 is optional and can wait for a later feature.
- `HttpExecutor` does not add an `Accept-Encoding` header. The byte count and the stored bytes are the bytes of the
  received body (FR-036).
- Body assertions and body captures do not work on a compressed body. The collection author must not request
  compression for those requests.
- The elapsed time starts before the connect phase. It ends after the last body byte.
- A 4xx or 5xx status is a valid response, not an error.

TLS and proxies:

- The default trust store is the trust store of the operating system. Company computers usually have their private
  CAs there.
- `rustls` needs a cryptography provider. A provider is not a TLS library, and it can contain C or assembly code.
  The plan selects the provider and records the reason.
- On Linux, the trust store crate uses `openssl-probe` to find certificate paths. That crate links no C library.
- `HttpExecutor` also reads the lowercase proxy variables, because many Linux tools use them.
- `HttpExecutor` supports HTTP proxies. A SOCKS proxy or an `https://` proxy gives a structured
  `CoreError` (FR-096).

Tests:

- The tests create their certificates locally or use fixed test certificates. They contain no real credentials.
- The tests bind only to the loopback interface.
- This feature does not create CI workflow files.
