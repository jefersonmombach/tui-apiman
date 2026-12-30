# tui-apiman

tui-apiman is an API client for the terminal. It uses OpenCollection YAML files, so you can keep your
requests in Git. It also runs collections as automated tests.

The project has a headless command line program, `apiman`. It runs collections, folders, and request
files without a terminal interface. The terminal interface is not built yet.

## Crates

| Crate | Function |
|-------|----------|
| `apiman-core` | Domain models, OpenCollection files, variables, redaction, translations, and protocol traits |
| `apiman-engine` | Collection runs, assertions, captures, and JSON or JUnit XML reports |
| `apiman-proto-http` | HTTP and HTTPS requests: methods, bodies, authentication, TLS, client certificates, proxies, redirects, and cookies |
| `apiman-cli` | The `apiman` program. It runs a collection in a terminal, a script, or a continuous integration job |

`apiman-core` also has a Git wrapper. It reads the status and the diff of a repository, and it stages,
commits, pushes, and pulls. It runs the system `git` program.

`apiman-core` has no network, protocol, terminal, or async runtime dependencies. `apiman-engine` has no
terminal or protocol dependencies.

`apiman-proto-http` uses the `rustls` library for TLS. It does not use OpenSSL.

## Command line program

Run a collection, a folder, or a request file:

```bash
apiman run <TARGET>
```

Common options:

- `--env <NAME|PATH>` selects an environment.
- `--var <NAME=VALUE>` sets a variable. The last value wins.
- `--reporter <text|json|junit>` selects the report format. The default is `text`.
- `--output <PATH>` writes the report to a file.
- `--cacert <PATH>` adds a certificate authority file.
- `--insecure` turns off certificate checks. Use it only for test servers.
- `--no-color` turns off the colors.

Run `apiman --help` or `apiman run --help` for all options.

The exit codes are:

| Code | Meaning |
|------|---------|
| 0 | All steps passed. Help and version output also give 0. |
| 1 | A step failed, the run could not start, a signal stopped the run, or a write failed. |
| 2 | An argument is not valid. |
| 130 | A second interrupt stopped the process at once. |

Build the program with the HTTP protocol (the default):

```bash
cargo build -p apiman-cli
```

Build the program without any protocol. Each step then fails with `error.engine.unregistered_protocol`:

```bash
cargo build -p apiman-cli --no-default-features
```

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
cargo clippy -p apiman-cli --all-targets --no-default-features -- -D warnings
cargo clippy -p apiman-cli --all-targets --no-default-features --features http -- -D warnings
cargo test --workspace
cargo test -p apiman-cli --no-default-features
```

The tests need the `git` program on the `PATH`. The Git tests create their own repositories and do not
read your Git configuration. The tests of the pseudo-terminal colors run on Unix only.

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

The [Git wrapper and CLI feature directory](specs/003-git-cli-runner/) contains the specification for the
Git wrapper and the `apiman` program. To validate that feature, obey its
[quickstart guide](specs/003-git-cli-runner/quickstart.md).
