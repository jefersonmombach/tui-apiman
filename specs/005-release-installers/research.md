# Research: MIT License, Release Packages, and Installers

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md) | **Date**: 2026-12-31

This document records each technical decision, the reason, and the rejected alternatives. No clarification stays
open. The section [Checks during implementation](#checks-during-implementation) lists the facts that need a real runner.

## Evidence

These checks ran on Linux on 2026-12-31 with Rust 1.101 and Bash 5.3.

| Check | Result |
|-------|--------|
| The headless dependency tree of all platforms contains `ratatui`, `crossterm`, `openssl`, or `libgit2-sys`. | **No** |
| The headless tree contains a crate with `openssl` in its name. | **Yes**: `openssl-probe`. It only finds certificate files. |
| A third-party license forbids distribution in an MIT project. | **No**. All licenses are permissive. |
| `APIMAN_PRESET=headless curl ... \| sh` sets the variable for the script. | **No**. It sets the variable only for `curl`. |
| `curl ... \| APIMAN_PRESET=headless sh` sets the variable for the script. | Yes |
| A script that ends with `main "$@"` is safe at each cut position. | **No**. Two cut positions run `main` without the options. |
| A script that ends with `{ main "$@"; }` is safe at each cut position. | Yes. `main` runs only when the closing brace arrived. |
| The size of the two executables | 4.1 MB and 5.9 MB, before compression |

The GitHub documentation gives these facts:

- [Immutable releases](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)
  lock the files and the tag. The pre-release mark and the "latest" mark stay editable.
- [Hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) exist for macOS on ARM64
  and on 64-bit x86.

Microsoft documents that `OSArchitecture` can report the emulated processor
[before .NET 7](https://learn.microsoft.com/en-us/dotnet/core/compatibility/interop/7.0/osarchitecture-emulation).

## R1. License

- **Decision**: The root `LICENSE` file has the standard MIT text with `Copyright (c) 2026 Jeferson Mombach de Sousa`.
  The workspace sets `license = "MIT"`, and each of the five crates inherits it.
- **Rationale**: One value supplies the metadata of all crates (FR-001, FR-002).
- **Check**: `ci.yml` reads `cargo metadata` and fails if a workspace crate does not have the `MIT` license.

## R2. Third-party notices

- **Decision**: `cargo-about` creates one `THIRD-PARTY-LICENSES` file for each preset. The file covers the four target
  platforms. The template also contains the notices of the Rust standard library and of musl.
- **Rationale**: FR-041 requires the texts in each package. `cargo-about` reads only crates, so it does not see the
  standard library and musl. A list of accepted licenses in `about.toml` also rejects a new incompatible license.
- **General text**: Some packages contain no license text that a tool can read. `cargo-about` then uses a text without a
  copyright holder. The template names the holders of these crates, and `scripts/notices.sh` fails for a missing name.
- **Accepted licenses**: `MIT`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `BSD-3-Clause`, `BSL-1.0`, `ISC`,
  `Unicode-3.0`, and `Zlib`
- **Alternatives considered**: A file that a person writes becomes wrong after each dependency update. A file for each
  platform gives eight variants without a benefit for the user.

## R3. Platforms and runners

- **Decision**: The first release has the four platforms of FR-003. Each platform builds on its own operating system:

| Target | Runner | Link rule |
|--------|--------|-----------|
| `x86_64-unknown-linux-musl` | `ubuntu-24.04` with `musl-tools` | Static |
| `aarch64-apple-darwin` | `macos-26` | Only system libraries |
| `x86_64-apple-darwin` | `macos-26-intel` | Only system libraries |
| `x86_64-pc-windows-msvc` | `windows-2025` | Static C runtime |

- **Rationale**: The plan input named only Linux. The maintainer confirmed on 2026-12-31 that the platforms of the
  specification apply. A native runner can also start the executable that it builds.
- **Extension**: One line in `scripts/targets.txt` adds a platform, for example Linux on ARM64. The installers read
  the available packages from the checksum manifest, so their code and the user commands stay the same (FR-055).
- **Alternatives considered**: Cross-compilation from Linux needs the Apple SDK and cannot start the result.

## R4. Link rules

- **Linux**: The musl target of Rust links statically. `ring` needs a C compiler, so the build uses `musl-gcc`. The
  package check requires an executable without an interpreter and without a `NEEDED` entry.
- **Windows**: `.cargo/config.toml` sets `+crt-static` for the two MSVC targets. The executable then does not need the
  Visual C++ library (FR-071). The workflow does not set `RUSTFLAGS`, because this variable replaces the file setting.
- **macOS**: `MACOSX_DEPLOYMENT_TARGET` is `11.0`. The check permits only libraries in `/usr/lib` and `/System`. It also
  runs `codesign --verify`, because macOS on ARM64 blocks an executable without a valid signature. The linker adds a
  local signature only for ARM64. The build thus signs both macOS executables again with `codesign --sign -`, which
  needs no developer account.
- **Tools**: `readelf` on Linux, `otool -L` on macOS, and `dumpbin /dependents` on Windows. `vswhere` finds `dumpbin`,
  because it is not in the search path of the runner.
- **Marks of downloaded files**: macOS and Windows can block a file that has the mark `com.apple.quarantine` or the
  stream `Zone.Identifier`. Browsers write these marks, but `curl`, `wget`, and `Invoke-WebRequest` do not. The
  installer tests confirm that the installed executable has no mark. The installers thus remove nothing.
- **Rationale**: `.cargo/config.toml` gives the same result for a local build and for a release build.

## R5. Presets and names

- **Decision**: The option values are `tui` and `headless`. `tui` is the name of the interactive preset. A third preset
  does not exist, because it has the same functions as `headless` now.

| Preset | Cargo options |
|--------|---------------|
| `tui` | `--no-default-features --features "tui,http"` |
| `headless` | `--no-default-features --features http` |

- **Tag and version**: The tag is `v0.1.0`, and the package name contains `0.1.0`. The release stops if the tag, the
  Cargo version, and the output of `apiman --version` are different (FR-042).
- **Headless check**: The existing tests in `crates/apiman-cli/tests/boundaries.rs` compare exact crate names. The
  release check does the same for each target. A search for the text `openssl` fails, because `openssl-probe` is
  permitted.

## R6. Assembly of the packages

- **Decision**: Each build job uploads only its two executables. One Linux job then creates the eight packages and
  `SHA256SUMS` with `scripts/package.sh`.
- **Rationale**: One script and one set of tools give the same layout and name pattern on all platforms (FR-005). One
  job can write one complete manifest. The upload loses the executable permission, and the script restores it.
- **Layout**: The files are at the root of the package. The installer then extracts one known file name for each
  version.
- **Reproducible files**: The script sorts the entries, sets the time of the commit, and removes the owner names.
- **Alternatives considered**: A package step in each build job needs separate code for BSD `tar` and PowerShell.

## R7. Install address

- **Decision**: Each release contains `install.sh` and `install.ps1` as files. The documented address is
  `https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.sh`.
- **Rationale**: This address always gives an installer that passed release verification (FR-059). The file on the
  `main` branch can contain a change that no release check examined. A withdrawal also returns to the earlier installer.
- **Custom domain**: A later domain needs only a redirect to this address and a change of the README.
- **Alternatives considered**: The plan input used `raw.githubusercontent.com/.../main`. The maintainer accepted the
  release address on 2026-12-31.

## R8. Selection of the version

- **Decision**: For `latest`, the installer downloads `<base>/latest/download/SHA256SUMS`. It takes the version from the
  package name of its preset and platform. It then downloads the package from `<base>/download/v<version>/`.
- **Rationale**: This method needs no API, no `jq`, and no redirect analysis. BusyBox `wget` cannot print the final
  address of a redirect. The fixed tag prevents a mix of two releases if a new release appears during the download.
- **Test versions**: A tag with a hyphen, for example `v0.2.0-rc.1`, becomes a GitHub pre-release. GitHub never uses a
  pre-release as "latest" (FR-056).
- **Alternatives considered**: The GitHub API limits the number of requests from one address.

## R9. Shell of the Unix installer

- **Decision**: `scripts/install.sh` starts with `#!/bin/sh` and uses only POSIX syntax. `main` starts with `set -eu`.
  The last line is `{ main "$@"; }`.
- **Rationale**: The maintainer selected the POSIX shell on 2026-12-31 for all shell scripts. Alpine has no Bash.
- **User commands**: All documented commands use `| sh`. This command works on each Linux distribution and on macOS. A
  user who writes `| bash` gets the same result, because Bash can run POSIX scripts.
- **Effects**:
  - `pipefail` and `local` do not exist in POSIX. The script checks each command and uses no important pipe.
  - `shellcheck` runs with `-s sh`, and the tests run the script with `dash`, BusyBox, and Bash 3.2 of macOS.
  - The traps for `INT`, `TERM`, and `HUP` call `exit`. The `EXIT` trap then deletes the temporary files. `dash` does
    not run the `EXIT` trap after a signal without this step.
- **Constitution**: Version 1.0.1 names the POSIX shell in section XII. Version 1.0.0 named Bash.

## R10. Downloads and encryption

- **Decision**: `curl` has priority over `wget`. `curl` uses `--proto '=https'`, `--proto-redir '=https'`, and
  `--tlsv1.2`. `--base-url` accepts only `https`, or `http` with `127.0.0.1`, `localhost`, or `[::1]` as the exact host.
- **Rationale**: FR-050 requires encrypted connections. The tests need a local server without a certificate.
- **BusyBox**: Some BusyBox builds do not verify certificates. They print `TLS certificate validation not implemented`.
  The installer stops when `wget` prints this text. Alpine uses a separate TLS program that verifies certificates.
- **PowerShell**: Windows PowerShell 5.1 can follow a redirect to HTTP. The installer thus checks the final address of
  each download.

## R11. Processor detection

- **Unix**: `uname -s` and `uname -m` give the platform. On macOS, `sysctl -n hw.optional.arm64` finds an ARM64
  processor below Rosetta. The names `MINGW*`, `MSYS*`, and `CYGWIN*` stop the script with the command for Windows.
- **Windows**: The installer reads `PROCESSOR_ARCHITECTURE` from the machine environment in the registry. It uses
  `OSArchitecture` only if this value is missing.
- **Rationale**: The specification requires the real processor. `OSArchitecture` can be wrong in Windows PowerShell 5.1,
  and it does not exist in old .NET versions. The plan input used only `OSArchitecture`.

## R12. Replacement of the executable

- **Decision**: The installer copies the new file into the install directory under a temporary name. It starts this
  file with `--version` and compares the output. Then it replaces the target in one step.
- **Unix**: `mv -f` renames the file in the same directory. `umask go-w` applies before `mkdir -p`.
- **Windows**: `[System.IO.File]::Replace` replaces an existing file, and `[System.IO.File]::Move` puts a first file.
  The backup argument is `[NullString]::Value`, because PowerShell changes `$null` to an empty text.
- **Executable in use**: Windows can replace a program that runs, but it then keeps the old file under a different name.
  The installer thus opens the old file with exclusive access first. This step fails for a program that runs. The
  installer shows an error, and the old file stays usable.
- **Rationale**: FR-029 permits only a complete old file or a complete new file. The start test prevents the
  replacement of a working file with a file that cannot start. `Move-Item -Force` deletes the old file first in
  PowerShell 5.1.
- **New directories on Windows**: A directory below `C:\` can inherit write permission for all users. The installer
  thus sets the permissions of each directory that it creates (FR-054). It never changes an existing directory.

## R13. PowerShell structure

- **Decision**: `param(...)` is at the top. The complete program follows in one `& { ... }` block. Strict mode, the
  error preference, and the progress preference are set inside this block. A failure uses `throw`, not `exit`.
- **Rationale**: `exit` in `irm ... | iex` closes the terminal of the user. The inner scope keeps the settings of the
  user session. The last character is the closing brace, so an incomplete script is a syntax error.
- **Exit status**: `powershell -c` and `-File` give the exit code 1 after an uncaught `throw` (FR-048).
- **TLS**: On version 5.1, the installer adds TLS 1.2 and restores the old setting at the end.
- **Encoding**: The file contains only ASCII and has no byte order mark. The mark breaks `iex` in version 5.1.

## R14. Search path on Windows

- **Decision**: The installer reads the user `Path` from the registry without expansion of variables. It compares the
  entries without case, without quotes, and without a final backslash. It writes the value back with the same type.
- **Rationale**: `[Environment]::GetEnvironmentVariable` expands variables such as `%USERPROFILE%`. A write of the
  expanded text changes the other entries, which FR-036 forbids. The installer then informs the open programs of the
  change.

## R15. Continuous integration

- **Decision**: `ci.yml` contains all quality checks. A pull request runs them on Linux. With the label
  `all-platforms`, it also runs them on macOS and Windows. A manual start and `release.yml` do the same (FR-060).
  `release.yml` calls `ci.yml`, so the checks exist one time.
- **Rationale**: A private repository pays for runner time, and macOS time costs more. The clarification puts the
  package checks and the installer tests only in the release.
- **Correction of the input**: `cargo clippy --all-targets` examines only `apiman-cli`, because `default-members`
  contains only this crate. The workflow uses `--workspace`, as section XI requires.
- **Actions**: The workflows use only the `checkout`, `upload-artifact`, and `download-artifact` actions of GitHub. A
  full commit hash selects each version. `rustup` is already on the runners.
- **Compiler**: One value in the workflow fixes the compiler version of the release. One more job uses Rust 1.88.

## R16. Publication and withdrawal

- **Decision**: Only the `publish` job has write permission, and it runs last. It creates a draft, uploads the tested
  files, compares their checksums, and then publishes the draft. The repository uses immutable releases.
- **Rationale**: Users cannot see a draft, so all files become public at the same time (FR-058). Immutable releases
  enforce FR-068.
- **Manual start**: `workflow_dispatch` is a dry run by default. It does all steps before the draft.
- **Dry run before the merge**: This feature has one pull request, and GitHub starts a workflow manually only from
  `main`. A temporary start event thus makes a dry run for a push to `dry-run/none`, `dry-run/package`, or
  `dry-run/installer`. The last part selects the planned defect. The branch removes this event before the merge.
- **Withdrawal**: The maintainer marks the release as a pre-release and marks the previous good release as "latest".
  GitHub permits both changes for an immutable release (FR-067).
- **After publication**: One job runs the documented commands against the public address on each operating system. A
  failure tells the maintainer to withdraw the release.

## R17. Tests of the installers

- **Decision**: A script creates the same directory tree as GitHub: `latest/download/` and `download/v<version>/`.
  `scripts/tests/server.py` supplies this tree. It can also send a package slowly or only in part. The tests use the
  real packages of the release candidate (FR-061). Without them, small shell scripts replace the executables, because
  this works on each system.
- **Defects**: A test copies the tree and changes one item, for example one byte of a package or one manifest line.
- **Missing platform**: A fake `uname` comes first in the search path of the Unix test. The Windows test removes the
  Windows lines of the manifest. The installers thus contain no test code.
- **Server on minimal systems**: Alpine has no Python. The variables `APIMAN_TEST_URL` and `APIMAN_TEST_TREE` then
  select a server and a tree directory outside the container.
- **Upgrade**: The old executable is a small program that prints `apiman 0.0.1`. After the first release, the test also
  installs the previous public release.
- **Linux distributions**: Debian, Ubuntu, Fedora, and Alpine. The package check runs in each unchanged image. Alpine
  also tests the installer with only BusyBox `wget` (SC-011).
- **Windows on ARM64**: One job on the runner `windows-11-arm` confirms the platform message. If this runner is not
  available, the quickstart guide has a manual check.
- **Alternatives considered**: The plan input used a synthetic Windows package. The real package is now available.

## Checks during implementation

These facts need a real runner. Each one has a planned reaction.

| Fact | Reaction if it is false |
|------|-------------------------|
| All tests of features 001 to 004 pass on macOS and Windows. | Correct the defects in this feature, as the specification permits. |
| `ring` and the clipboard code link statically with musl. | Find the crate that needs a system library, and replace the feature that enables it. |
| The signature of a stripped macOS executable is valid. | Sign again with `codesign --sign -` after the build. |
| `cargo-about` accepts the features and the four targets. | Create the notices from `cargo metadata` with a small script. |
| BusyBox prints the certificate text also with the option `-q`. | Call `wget` without `-q` and hide only the normal output. |
| The installed executable has no mark of a downloaded file. | Remove the mark after the checksum verification. |
| The withdrawal steps return "latest" to the previous release. | Mark the previous release first, and correct the guide. |
