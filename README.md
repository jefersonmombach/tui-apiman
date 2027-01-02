# tui-apiman

tui-apiman is an API client for the terminal. It uses OpenCollection YAML files, so you can keep your
requests in Git. It also runs collections as automated tests.

This project is for you if you are a little tired of the high memory use of the standard API platforms. It gives you
a simpler tool that needs less memory. The status bar of the workspace shows how much memory it uses.

The project has one program, `apiman`. Without a command, it opens the interactive workspace. With the
`run` command, it runs collections, folders, and request files in a script or in a continuous integration
job.

## Install

There are two presets. Each one is a complete program with the name `apiman`:

| Preset | Content |
|--------|---------|
| `tui` (the default) | The interactive workspace, the `run` command, and HTTP |
| `headless` | Only the `run` command and HTTP, for a server or an automation job |

The installers need no administrator rights and no account. They compare the checksum of the package before they
open it.

### Linux and macOS

The packages are for Linux on x86_64, macOS on ARM64, and macOS on x86_64. The Linux program works on each
distribution, because it needs no system library. Use `curl` or `wget`:

```bash
curl -fsSL https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.sh | sh
wget -qO- https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.sh | sh
```

To install the headless preset, use an option or an environment setting:

```bash
curl -fsSL https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.sh | sh -s -- --preset headless
curl -fsSL https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.sh | APIMAN_PRESET=headless sh
```

A pipe hides a failed download. An automation job must thus use two steps:

```bash
curl -fsSLo install.sh https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.sh &&
  sh install.sh --preset headless
```

### Windows

The package is for Windows on x86_64. Run this command in PowerShell:

```powershell
irm https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.ps1 | iex
```

To install the headless preset, or to add the directory to your search path:

```powershell
$env:APIMAN_PRESET = "headless"; irm https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.ps1 | iex
& ([scriptblock]::Create((irm https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.ps1))) -AddToPath
```

`$env:APIMAN_PRESET` keeps its value until you close the terminal.

### Options

| Linux and macOS | Windows | Environment | Default |
|-----------------|---------|-------------|---------|
| `--preset <tui\|headless>` | `-Preset` | `APIMAN_PRESET` | `tui` |
| `--version <version>` | `-Version` | `APIMAN_VERSION` | `latest` |
| `--install-dir <path>` | `-InstallDir` | `APIMAN_INSTALL_DIR` | `~/.local/bin`, or `%LOCALAPPDATA%\Programs\tui-apiman` |
| `--base-url <url>` | `-BaseUrl` | `APIMAN_BASE_URL` | The releases of this repository |
| - | `-AddToPath` | `APIMAN_ADD_TO_PATH=1` | The search path does not change |

An option has priority over the environment. Run the installer again to upgrade, or to change the preset.

### Remove the program

On Linux and macOS, delete the program:

```bash
rm ~/.local/bin/apiman
```

On Windows, delete the directory. If you used `-AddToPath`, also remove the directory from the `Path` variable of
your user in the Windows settings.

```powershell
Remove-Item -Recurse "$env:LOCALAPPDATA\Programs\tui-apiman"
```

The workspace can also have preferences, logs, and temporary files. The section
[Interactive workspace](#interactive-workspace) gives their paths.

## Build from source

Build the program for a different platform or with a different set of features. You need the tools of the section
[Requirements](#requirements).

```bash
cargo install --git https://github.com/jefersonmombach/tui-apiman apiman-cli --locked
cargo install --git https://github.com/jefersonmombach/tui-apiman apiman-cli --locked --no-default-features --features http
```

The first command builds the preset `tui`, and the second command builds the preset `headless`. The section
[Command line program](#command-line-program) lists the other feature sets.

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

The window needs at least 60 columns and 16 rows. A smaller window shows a message, the memory use, and `F1`,
which opens the help. The row above the status bar shows the most important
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
request and `A` creates a folder. They go to the selected folder. The first row is the collection itself. All tasks
also work with the mouse.

The right end of the status bar shows the memory that the program uses. The value changes each 2 seconds.

### OAuth 2.0

The authorization tab of a request supports three grant types of OAuth 2.0: Client Credentials, Authorization Code
with PKCE, and Password Credentials. Requests can use the authorization of their folder or of the collection. In the
tree, `e` opens the settings of the selected folder, and `E` opens the settings of the collection.

Use variables for the client secret and the password. The workspace does not save a new literal secret. On the
authorization tab, use these keys:

| Key | Action |
|-----|--------|
| `t` | Get a token |
| `r` | Refresh the token |
| `x` | Clear the token |
| `F7`, `y` | Show the token, or copy it |

A send and a run also get or refresh a token when it is necessary. The tokens stay only in memory. The workspace
deletes them when you select a different environment, open a different collection, or quit.

For Authorization Code, the workspace opens your browser and waits for the callback. The default callback address is
`http://127.0.0.1:8765/callback`. Register this address at your identity provider, or write a different one in the
field for the callback address. Over SSH, no browser opens. Press `F3` to copy the sign-in address, and open it on
your computer. After the sign-in, copy the address of the browser page, and paste it into the dialog.

The `run` command gets tokens for Client Credentials and Password Credentials without a question. It cannot sign in a
user, so a request with Authorization Code fails immediately with exit code 1.

**Token prefix**: The token has the prefix `Bearer`. The file format has no field for a different prefix, so the
workspace keeps it in `opencollection.yml` with the path of the item. A rename in the workspace keeps the prefix. After
a rename with a different tool, set the prefix again.

### Languages and files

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

You can build these sets of features. The first one is the release preset `tui`, and the set with only HTTP is the
release preset `headless`.

| Features | Command |
|----------|---------|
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

The [release feature directory](specs/005-release-installers/) contains the specification for the packages and the
installers. To validate that feature, obey its [quickstart guide](specs/005-release-installers/quickstart.md). The
[release guide](docs/releasing.md) gives the steps for a maintainer.

The [OAuth 2.0 feature directory](specs/006-oauth2-memory-indicator/) contains the specification for OAuth 2.0 and the
memory indicator. To validate that feature, obey its
[quickstart guide](specs/006-oauth2-memory-indicator/quickstart.md).

## License

This project has the [MIT license](LICENSE). Each package also contains the licenses of the other software in the
program, in the file `THIRD-PARTY-LICENSES`.
