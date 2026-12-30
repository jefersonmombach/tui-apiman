# tui-apiman

tui-apiman is an API client for the terminal. It uses OpenCollection YAML files, so you can keep your
requests in Git. It also runs collections as automated tests.

The project has no terminal interface, command line program, or network protocol yet. It contains the
two libraries that those parts use.

## Crates

| Crate | Function |
|-------|----------|
| `apiman-core` | Domain models, OpenCollection files, variables, redaction, translations, and protocol traits |
| `apiman-engine` | Collection runs, assertions, captures, and JSON or JUnit XML reports |

`apiman-core` has no network, protocol, terminal, or async runtime dependencies. `apiman-engine` has no
terminal or protocol dependencies.

The documentation of `apiman-engine` contains an example that embeds the engine. To build the
documentation, run this command:

```bash
cargo doc --workspace --no-deps --open
```

## Requirements

You need Rust 1.88 or later, with `rustfmt` and `clippy`.

The first build downloads crates. The tests use no network.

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

The [feature directory](specs/001-core-engine-foundation/) contains the specification, the plan, and
the contracts. To validate the feature, obey the
[quickstart guide](specs/001-core-engine-foundation/quickstart.md).
