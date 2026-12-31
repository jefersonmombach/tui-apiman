# Contract: Workflows

**Feature**: [spec.md](../spec.md) | **Plan**: [plan.md](../plan.md)

## `ci.yml`

**Starts**: each pull request, each push to `main`, a manual start, and a call from `release.yml`

**Permission**: `contents: read`

**Input**: `all_platforms`. It is false for a pull request and true for a release.

| Job | Content |
|-----|---------|
| `format` | `cargo fmt --all --check` |
| `lint` | `cargo clippy --workspace --all-targets -- -D warnings`, and the same check for each isolated feature set |
| `test` | `cargo test --workspace --locked`, and the tests of the builds without features and with `http` |
| `features` | Builds of `apiman-cli` without features, with `http`, with `tui`, and with `tui,http` |
| `msrv` | `cargo +1.88 test --workspace --locked` |
| `scripts` | `shellcheck` for all shell scripts, `PSScriptAnalyzer` for `install.ps1`, and the self-test of the package checks |
| `license` | The MIT text in `LICENSE`, the `MIT` license of all workspace crates, and `cargo-about` |
| `required` | It passes only if all other jobs passed. The branch rule of `main` names this job. |

`lint`, `test`, and `features` also run on macOS and Windows when `all_platforms` is true.

## `release.yml`

**Starts**: a tag `v*.*.*`, or a manual start with these inputs:

| Input | Default | Function |
|-------|---------|----------|
| `dry_run` | `true` | Does all steps except the publication |
| `planned_defect` | `none` | Puts a defect into the candidate: `package` or `installer`. It always makes a dry run. |

**Permission**: `contents: read`. Only `publish` has `contents: write`.

```text
version -> quality (ci.yml) -----------------------------------------+
        -> build (4 targets) -> package -> verify-package (all OS) --+-> publish -> verify-public
                                        -> test-installers (all OS) -+
```

| Job | Content |
|-----|---------|
| `version` | The tag is equal to the Cargo version, and no public release has this tag |
| `quality` | `ci.yml` with `all_platforms: true` |
| `build` | Two executables for each target, the crate check, and the link check |
| `package` | Notices, eight packages, `SHA256SUMS`, and `scripts/check-packages.sh` |
| `verify-package` | The checks on each operating system, and on four Linux distributions |
| `test-installers` | All installer tests on Linux, macOS, and Windows, with the files of `package` |
| `publish` | Draft, upload, comparison of the checksums, and publication |
| `verify-public` | The documented commands against the public address |

## Rules

- `publish` needs a success of all jobs before it. A failed, canceled, or skipped job prevents the publication.
- `publish` uploads the files that `package` created. No job builds or packs them again (FR-057).
- `publish` runs only for a tag. With `dry_run`, it prints the file list and the checksums, and it writes nothing.
- A version with a test part becomes a pre-release.
- No workflow uses `pull_request_target` (FR-070).
- Each action has a full commit hash. Each tool that a workflow installs has a fixed version.
- `scripts/targets.txt` contains the target, the runner, and the package format of each platform. The build matrix and
  the package scripts read this file.

## Installer tests

| Test | Linux | macOS | Windows |
|------|-------|-------|---------|
| Default installation through the pipe | Yes | Yes | Yes, with PowerShell 5.1 and 7 |
| Headless installation, with an option and with the environment | Yes | Yes | Yes |
| Option before environment, and invalid values | Yes | Yes | Yes |
| Upgrade, change of the preset, and an earlier version | Yes | Yes | Yes |
| Changed package, missing entry, and malformed manifest | Yes | Yes | Yes |
| Failed upgrade: the old executable still starts | Yes | Yes | Yes |
| Platform without a package | Yes | Yes | Yes |
| Incomplete script and interruption | Yes | Yes | Yes |
| Directory with spaces, and without write permission | Yes | Yes | Yes |
| No temporary file after each test | Yes | Yes | Yes |
| No change of the shell files or of the search path | Yes | Yes | Yes |
| Alpine with BusyBox `wget`, without Bash and `curl` | Yes | - | - |
| Executable in use | - | - | Yes |
| `-AddToPath` two times gives one entry | - | - | Yes |

Each test compares the output with the [message table](./installers.md#messages).
