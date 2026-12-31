# Contract: Workflows

**Feature**: [spec.md](../spec.md) | **Plan**: [plan.md](../plan.md)

## `ci.yml`

**Starts**: each pull request, each push to `main`, a manual start, and a call from `release.yml`

**Permission**: `contents: read`

**Input**: `all_platforms`. It is true for a release and for a pull request with the label `all-platforms`. For other
pull requests, it is false.

| Job | Content |
|-----|---------|
| `format` | `cargo fmt --all --check` |
| `lint` | `cargo clippy --workspace --all-targets -- -D warnings`, and the same check for each isolated feature set |
| `test` | `cargo test --workspace --locked`, and the tests of the builds without features and with `http` |
| `features` | Builds of `apiman-cli` without features, with `http`, with `tui`, and with `tui,http` |
| `msrv` | `cargo +1.88 test --workspace --locked` |
| `scripts` | `shellcheck` for all shell scripts, `PSScriptAnalyzer` for the PowerShell scripts, and the self-test of the package checks |
| `license` | The MIT text in `LICENSE`, the `MIT` license of all workspace crates, and `cargo-about` |
| `required` | It passes only if all other jobs passed. The branch rule of `main` names this job. |

`lint`, `test`, and `features` also run on macOS and Windows when `all_platforms` is true. The other jobs give the same
result on each operating system (FR-060).

## `release.yml`

**Starts**: a tag `v*.*.*`, or a manual start with these inputs:

| Input | Default | Function |
|-------|---------|----------|
| `dry_run` | `true` | Does all steps except the publication |
| `planned_defect` | `none` | Puts a defect into the candidate: `package` or `installer`. It always makes a dry run. |

**Permission**: `contents: read`. Only `publish` has `contents: write`.

```text
version -> quality (ci.yml) -----------------------------------------+
        -> build (4 targets) -> package -> verify-package (all OS) --+-> preview -> publish -> verify-public
                                        -> test-installers (all OS) -+
```

| Job | Content |
|-----|---------|
| `version` | Reads the Cargo version. For a tag, the tag is equal to this version, and no public release has it. |
| `quality` | `ci.yml` with `all_platforms: true` |
| `build` | Two executables for each target, the crate check, and the link check |
| `package` | Notices, eight packages, `SHA256SUMS`, and `scripts/check-packages.sh` |
| `verify-package` | The checks on each operating system, and on four Linux distributions |
| `test-installers` | All installer tests on Linux, macOS, and Windows, with the files of `package` |
| `preview` | Prints the names and the checksums of the 11 release files. It has no write permission. |
| `publish` | Draft, upload, comparison of the checksums, and publication. It first deletes a draft that a failed run left. |
| `verify-public` | The documented commands against the public address of the current repository |

## Rules

- `publish` needs a success of all jobs before it. A failed, canceled, or skipped job prevents the publication.
- `publish` uploads the files that `package` created. No job builds or packs them again (FR-057).
- `publish` and `verify-public` run only for a tag and without `dry_run`. A dry run ends after `preview`, and it needs
  no tag.
- A version with a test part becomes a pre-release.
- No workflow uses `pull_request_target` (FR-070).
- Each action has a full commit hash. Each tool that a workflow installs has a fixed version.
- `scripts/targets.txt` contains the target, the runner, and the package format of each platform. The build matrix and
  the package scripts read this file.

## Installer tests

| Test | Linux | macOS | Windows |
|------|-------|-------|---------|
| Base address with `http` outside loopback | Yes | Yes | Yes |
| Permissions of a new install directory | Yes | Yes | Yes |
| Full disk, with a copy step that fails | Yes | Yes | - |
| No mark of a downloaded file on the executable | - | Yes | Yes |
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
| `wget` that cannot verify certificates | Yes | - | - |
| Executable in use | - | - | Yes |
| `-AddToPath` two times gives one entry | - | - | Yes |

Each test compares the output with the [message table](./installers.md#messages).
