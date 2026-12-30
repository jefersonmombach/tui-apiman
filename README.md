# tui-apiman

tui-apiman is an API client for the terminal. It uses OpenCollection YAML files, so you can keep your
requests in Git. It also runs collections as automated tests.

The project has no terminal interface and no command line program yet. It contains the libraries for
those parts. It also contains a library for the HTTP and HTTPS protocol.

## Crates

| Crate | Function |
|-------|----------|
| `apiman-core` | Domain models, OpenCollection files, variables, redaction, translations, and protocol traits |
| `apiman-engine` | Collection runs, assertions, captures, and JSON or JUnit XML reports |
| `apiman-proto-http` | HTTP and HTTPS requests: methods, bodies, authentication, TLS, client certificates, proxies, redirects, and cookies |

`apiman-core` has no network, protocol, terminal, or async runtime dependencies. `apiman-engine` has no
terminal or protocol dependencies.

`apiman-proto-http` uses the `rustls` library for TLS. It does not use OpenSSL.

The documentation of `apiman-engine` contains an example that embeds the engine. The documentation of
`apiman-proto-http` contains an example that registers the HTTP protocol with the engine. To build the
documentation, run this command:

```bash
cargo doc --workspace --no-deps --open
```

## Requirements

You need Rust 1.88 or later, with `rustfmt` and `clippy`.

A build from source needs a C compiler, such as `gcc` or `clang`. The `ring` library contains C and
assembly code. `rustls` uses `ring` for cryptography.

The first build downloads crates. The tests use no internet access. The HTTP tests use only the
loopback interface of the computer.

## Quality commands

Run these commands from the repository root. Each command must return exit code 0.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

To examine the oldest supported compiler, run this command:

```bash
cargo +1.88 test --workspace --locked
```

To measure the time of a collection scan, run this command:

```bash
cargo test --release -p apiman-core --test scan -- --ignored
```

## Specification

The [engine feature directory](specs/001-core-engine-foundation/) contains the specification, the plan,
and the contracts. To validate the feature, obey the
[quickstart guide](specs/001-core-engine-foundation/quickstart.md).

The [HTTP feature directory](specs/002-proto-http/) contains the specification for the HTTP protocol.
To validate that feature, obey its [quickstart guide](specs/002-proto-http/quickstart.md).
