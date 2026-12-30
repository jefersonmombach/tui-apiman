# Research: HTTP Protocol Crate

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-30

This document records each technical decision, the reason, and the rejected alternatives. No clarification stays
open.

## Evidence

A throwaway prototype tested the dependencies and the connection design on Linux with Rust 1.101. The repository does
not contain the prototype.

| Check | Result |
|-------|--------|
| The dependency set compiles. | Yes |
| The dependency tree contains the OpenSSL library, TUI crates, or engine crates. | No |
| The pooled client closes a cancelled download. | Yes |
| The pooled client stops a cancelled upload while the file source waits. | Yes |
| The pooled client stops a cancelled upload while the server does not read. | **No**, after 2 seconds |
| The self-driven connection stops the same upload. | Yes, immediately |
| The self-driven connection serves 3 sequential requests. | Yes, with 1 connection |
| The self-driven connection detects that the server closed it. | Yes |
| The self-driven connection returns a response that arrives before the upload ends. | Yes |

"Pooled client" means `hyper_util::client::legacy::Client`. The prototype did not test TLS, proxies, macOS, or
Windows.

## R1. HTTP client

- **Decision**: Use `hyper` 1.13 with only HTTP/1.1. Use `hyper-util` for TCP connections, proxy rules, and proxy
  tunnels.
- **Rationale**: This feature needs control of each redirect. The client certificate, proxy, headers, and cookies can
  change at each redirect (FR-051, FR-076 to FR-078). `hyper` also reports typed errors.
- **Alternatives considered**:
  - `reqwest` 0.13 hides the connect steps, so error types are hard to identify. Its TLS features always include a
    second certificate verifier.
  - `ureq` 3 blocks a thread. A dropped future cannot stop it.
  - HTTP/2 is optional in the specification.

## R2. Connection ownership and cancellation

- **Decision**: Use `hyper::client::conn::http1` directly. The future of `execute` polls the connection. A small pool
  keeps idle connections and their drivers.
- **Rationale**: The pooled client starts a background task for each connection. The prototype proved that this task
  keeps a stopped upload alive after the caller drops the future. That result breaks FR-037 and the
  `ProtocolExecutor` contract.
- **Rules**:
  - A connection goes back to the pool only after the full response arrives and the upload ends.
  - Before reuse, the executor polls the connection one time. It discards a connection that is not ready.
  - The pool keeps at most 16 idle connections. It does not reuse a connection after 60 idle seconds.
  - If a reused connection closes before `hyper` writes the request, the executor opens a new connection one time.
  - The executor does not repeat a request that `hyper` started to write.
- **Alternatives considered**: A cancel signal inside the socket wrapper also works. It keeps the background tasks and
  adds more states.

## R3. Cryptography provider

- **Decision**: Use `rustls` 0.23 with the `ring` provider. Pass the provider explicitly to each configuration.
- **Rationale**: `ring` is stable and small. An explicit provider does not change the global state of the
  application.
- **Effect**: `ring` contains C and assembly code. A build from source needs a C compiler. A user of a release archive
  does not need one.
- **Alternatives considered**:
  - `aws-lc-rs` also contains C code, and it is larger.
  - `graviola` 0.4 needs no C compiler. It has these disadvantages:
    - It fully supports only `x86_64` and `aarch64`.
    - It needs processor features such as AVX2 and ADX. Without them, it panics.
    - It needs Rust 1.89, and its authors call the project very new.
  - `rustls-rustcrypto` needs no C compiler, but it has only a pre-release. Its authors do not permit production use.
- **Later change**: Only `tls.rs` uses the provider, so a later feature can replace it.

## R4. Trust store

- **Decision**: Use `rustls-native-certs` for the default trust store. Add the certificates of the custom CA file.
- **Rationale**: It reads the operating system store, as the specification assumes. One root list supports the default
  store, the custom CA, or both (FR-040, FR-041).
- **Rules**:
  - The executor loads the store at the first HTTPS request. An HTTP request does not load it.
  - The executor ignores a system certificate that it cannot read. An empty root list gives a `CoreError`, unless the
    insecure toggle is on.
  - The executor reads the CA file only for an HTTPS target. An invalid CA file gives a `CoreError`, also with the
    insecure toggle.
  - The insecure toggle replaces only the certificate check. The TLS signature check stays active.
- **Effect**: On Linux, this crate uses `openssl-probe`. That crate only finds certificate paths. It contains no
  OpenSSL code, and it links no C library. SC-004 permits it.
- **Alternatives considered**:
  - `webpki-roots` does not contain the private CAs of a company.
  - `rustls-platform-verifier` makes "custom CA only" more difficult. On Linux, it also uses `rustls-native-certs`.

## R5. Client certificates

- **Decision**: Select the certificate for each redirect step by the target host. Make the certificate part of the
  settings key.
- **Rationale**: Hosts with different certificates never share a connection (FR-078). The key also contains the size
  and the modification time of each file. A new certificate file thus creates a new configuration.
- **Rules**:
  - The executor keeps at most 8 TLS configurations. It discards the oldest one.
  - A PKCS#12 file or an encrypted key gives a `CoreError` only when its `domain` matches the host (FR-079).
  - The executor checks the certificate files before it connects.

## R6. Proxies

- **Decision**: Use the `Matcher` of `hyper-util` for the proxy rules and `NO_PROXY`. Read the variables one time, when
  the caller creates the executor.
- **Rationale**: The matcher follows the rules of `curl`. It accepts uppercase and lowercase names. It also ignores
  `HTTP_PROXY` in a CGI process, because a client can set that variable there.
- **Rules**:
  - An HTTP target uses the absolute URL form. An HTTPS target uses a `CONNECT` tunnel.
  - `Proxy-Authorization` goes only to the proxy. The executor ignores a caller header with that name (FR-080).
  - An invalid proxy variable gives a `CoreError`. The executor does not connect directly (FR-096).
  - The matcher silently ignores an invalid value. The executor thus checks the raw values before it creates the matcher.
  - A SOCKS proxy or an `https://` proxy gives a `CoreError`.
- **Tests**: `std::env::set_var` is unsafe in edition 2024. The proxy tests thus start a child process with the
  variables.

## R7. Redirects

- **Decision**: Use one loop in `executor.rs`. Each step makes a new request from the original data and the current
  URL.
- **Rationale**: One loop makes the rules of FR-072 to FR-078 visible and easy to test.
- **Rules**:
  - After a cross-origin redirect, the removed headers do not come back on a later redirect.
  - A caller `Host` header applies only to the first origin.
  - A step reads the response body of a followed redirect only up to 64 KiB. Then it closes the connection.
  - The elapsed time and the deadline include every step.

## R8. URLs and parameters

- **Decision**: Use the `url` crate. Check for `://` before the parse step. Replace path parameters in the raw text
  before the parse step.
- **Rationale**: The parser reads `localhost:3000` as the scheme `localhost`, so the first check is necessary.
- **Rules**:
  - The executor compares decoded names and values to find duplicate query parameters (FR-065).
  - The parser removes the path segments `.` and `..`. A path parameter with one of these values gives a `CoreError`,
    because it would change the target path.
  - A user name or password in the target URL gives a `CoreError` (FR-092). FR-091 does not permit an
    `Authorization` header from the URL, and silent removal would hide the problem.
  - The executor ignores a user name or password in a redirect URL.

## R9. Files

- **Decision**: Make the path absolute, resolve all links, and then compare it with the permitted directories. Open the
  resolved path.
- **Rationale**: This sequence stops `..` segments and symbolic links that leave the collection (FR-070).
- **Rules**:
  - A permitted directory includes all files in it.
  - The executor accepts only regular files.
  - It reads the file size first and sends exactly that number of bytes. A smaller file gives a `CoreError`.
- **Remaining limit**: Another local process can replace a directory between the check and the open step. The
  specification protects against collections, not against local processes.

## R10. Request bodies and headers

- **Decision**: Keep a body plan that describes the parts. Make a new stream from the plan for each redirect step.
- **Rationale**: A 307 or 308 redirect sends the body again and reads the files again (FR-074).
- **Rules**:
  - The plan gives the exact `Content-Length`, also for multipart bodies.
  - The executor ignores the caller headers `Content-Length` and `Transfer-Encoding`. A wrong value can corrupt the
    connection.
  - If a caller `multipart/form-data` header has no boundary, the executor adds the boundary.
  - If that header has a boundary, the executor uses it.

## R11. Cookies

- **Decision**: Use `cookie_store` 0.22 without default features, behind a standard mutex.
- **Rationale**: It implements the domain, path, expiry, and `Secure` rules. The default features add file formats that
  this crate does not need.
- **Rules**: The executor adds stored cookies to a caller `Cookie` header. If a name occurs in both, only the caller
  value goes to the server.
- **Alternatives considered**: The public suffix list needs a large data file and regular updates. The plan records
  this limit as a risk.

## R12. Response data

- **Decision**: Write each `hyper` data frame to `ResponseBodyWriter` directly.
- **Rationale**: `hyper` limits the read buffer, so each frame has a limited size. A short synchronous file write is
  simpler than a second thread.
- **Rules**: Header values that are not UTF-8 use the Unicode replacement character. `ResponseModel` stores text
  headers, so it cannot keep these bytes.

## R13. Errors

- **Decision**: Use `CoreError::Protocol` with static `error.http.*` keys. Use the core errors for missing files and
  files outside the collection.
- **Rationale**: The feature needs no change to `CoreError`. The connect steps run separately, so each step knows its
  failure type.
- **Rules**: See [error-keys.md](./contracts/error-keys.md).

## R14. Test tools

- **Decision**: Write the mock server and the mock proxy with `hyper` and `tokio-rustls`. Create certificates with
  `rcgen`.
- **Rationale**: Both libraries are already in the build. The tests need raw control for early responses and closed
  connections.
- **Alternatives considered**: A mock server library such as `wiremock` adds more crates. It also hides the socket,
  which these tests must control.
