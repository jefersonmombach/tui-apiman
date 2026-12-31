# tui-apiman

tui-apiman is an API client for the terminal. It uses OpenCollection YAML files, so you can keep your
requests in Git. It also runs collections as automated tests.

The project has one program, `apiman`. Without a command, it opens the interactive workspace. With the
`run` command, it runs collections, folders, and request files in a script or in a continuous integration
job.

## Crates

| Crate | Function |
|-------|----------|
| `apiman-core` | Domain models, OpenCollection files, variables, redaction, translations, and protocol traits |
| `apiman-engine` | Collection runs, assertions, captures, and JSON or JUnit XML reports |
| `apiman-proto-http` | HTTP and HTTPS requests: methods, bodies, authentication, TLS, client certificates, proxies, redirects, and cookies |
| `apiman-tui` | The interactive workspace: collection tree, request editor, response viewer, and Git panel |
| `apiman-cli` | The `apiman` program. It opens the workspace, or it runs a collection without it |

`apiman-core` also has a Git wrapper. It reads the status and the diff of a repository, and it stages,
commits, pushes, and pulls. It runs the system `git` program.

`apiman-core` has no network, protocol, terminal, or async runtime dependencies. `apiman-engine` has no
terminal or protocol dependencies. `apiman-tui` has no protocol dependencies.

`apiman-proto-http` uses the `rustls` library for TLS. It does not use OpenSSL.

## Interactive workspace

Open the workspace with the collection of the current folder, or with a different one:

```bash
apiman
apiman --collection <PATH>
```

The window needs at least 60 columns and 16 rows. The row above the status bar shows the most important
keys. Press `F1` to read all keys. These keys work in each panel:

| Key | Action |
|-----|--------|
| `Tab`, `Shift+Tab` | Go to the next or the previous panel |
| `F5` | Send the open request, also with unsaved edits |
| `F6` | Run the selected folder, or the collection |
| `Ctrl+C` | Cancel the active operation |
| `Ctrl+S` | Save the open request |
| `Ctrl+E` | Edit the body in the program of `$VISUAL` or `$EDITOR` |
| `Ctrl+G` | Open the Git panel |
| `F4` | Select the environment |
| `F7` | Show or mask the secrets of the current item |
| `Ctrl+Q` | Quit |

`Ctrl+N` creates a collection from a folder path, and `Ctrl+O` opens a different one. In the tree, `a` creates a
request and `A` creates a folder. All tasks also work with the mouse.

The workspace has the languages English, Brazilian Portuguese, and Spanish. Select one with `--locale en`,
`--locale pt-BR`, or `--locale es`, or press `F9` to save a language.

The workspace uses these files. The paths are for Linux:

| File | Content |
|------|---------|
| `~/.config/tui-apiman/preferences.yml` | The preferences |
| `~/.local/state/tui-apiman/apiman.log` | The log, without secrets, bodies, and URLs |
| `~/.cache/tui-apiman/tmp` | Large responses. The workspace deletes them at the exit. |

The [user files contract](specs/004-interactive-tui/contracts/user-files.md) gives the paths for macOS and
Windows.

**Clipboard limit**: On X11 and Wayland, the copied text can disappear when the workspace closes. Paste
the text before you quit, or use a clipboard manager.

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
- `--locale <LANGUAGE>` selects the language.

Run `apiman --help` or `apiman run --help` for all options.

The exit codes are:

| Code | Meaning |
|------|---------|
| 0 | All steps passed, or the user closed the workspace. Help and version output also give 0. |
| 1 | A step failed, the run or the workspace could not start, a signal stopped it, or a write failed. |
| 2 | An argument is not valid. |
| 130 | A second interrupt stopped the process at once. |

Each preset is a set of features:

| Preset | Command |
|--------|---------|
| Workspace and HTTP (the default) | `cargo build -p apiman-cli` |
| All features | `cargo build -p apiman-cli --no-default-features --features all` |
| HTTP without the workspace, for a server or a job | `cargo build -p apiman-cli --no-default-features --features http` |
| Workspace without a protocol | `cargo build -p apiman-cli --no-default-features --features tui` |
| No workspace and no protocol | `cargo build -p apiman-cli --no-default-features` |

Without a protocol, each step fails with `error.engine.unregistered_protocol`. Without the workspace,
`apiman` needs a command.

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
cargo clippy -p apiman-cli --all-targets --no-default-features --features tui -- -D warnings
cargo test --workspace
cargo test -p apiman-cli --no-default-features
cargo test -p apiman-cli --no-default-features --features http
```

The tests need the `git` program on the `PATH`. The Git tests create their own repositories and do not
read your Git configuration. The tests with a pseudo-terminal run on Unix only.

To examine the oldest supported compiler, run this command:

```bash
cargo +1.88 test --workspace --locked
```

To examine the time limits, run this command on a quiet computer:

```bash
cargo test --release --workspace -- --ignored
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

The [interactive workspace feature directory](specs/004-interactive-tui/) contains the specification for
the workspace. To validate that feature, obey its
[quickstart guide](specs/004-interactive-tui/quickstart.md).
