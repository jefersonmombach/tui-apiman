# Implementation Plan: MIT License, Release Packages, and Installers

**Branch**: `005-release-installers` | **Date**: 2026-12-31 | **Spec**: [spec.md](./spec.md)

## Summary

This feature adds the MIT license, eight release packages, two installers, and two GitHub Actions workflows. The
packages contain the presets `tui` and `headless` for Linux, macOS (two processors), and Windows.

Each platform builds its own executables. One job then creates all packages and `SHA256SUMS`. The same files go through
the package checks, the installer tests, and the publication. Users install from the address of the latest release, so
they always get an installer that passed these checks. [research.md](./research.md) gives the reason for each decision.

## Technical Context

**Language/Version**: Rust, edition 2024, `rust-version = "1.88"`. POSIX shell for the Unix installer and the tools.
PowerShell 5.1 and 7 for the Windows installer. GitHub Actions YAML.

**Primary Dependencies**: No new crate. The workflows use `musl-tools`, `cargo-about`, `shellcheck`, and
`PSScriptAnalyzer`.

**Storage**: Release files on GitHub, and one executable in the install directory

**Testing**: `cargo test`, script tests with a local `python3 -m http.server`, and containers of four Linux
distributions

**Target Platform**: Linux on 64-bit x86, macOS on ARM64 and 64-bit x86, and Windows on 64-bit x86

**Project Type**: Packaging, scripts, and workflows for the existing Cargo workspace

**Performance Goals**: SC-010 (a default installation in less than 60 s with 10 Mbit/s). The larger executable has
5.9 MB, so the download needs about 5 s.

**Constraints**:

- No file changes before the checksum verification passes.
- The installers need no administrator rights, no Bash, and no `jq`.
- Only one job can write to the repository.

**Scale/Scope**: 72 functional requirements, 6 user stories, 14 success criteria, 4 platforms, and 2 presets

No item needs clarification. The maintainer made these decisions on 2026-12-31:

- The first release has the platforms of the specification, not only Linux.
- All shell scripts and all documented commands for Linux and macOS use the POSIX shell.
- The install address is `releases/latest/download`.

## Constitution Check

*GATE: This check passed before Phase 0 and after Phase 1. It uses version 1.0.1 of the constitution.*

| Principle | Result | Evidence |
|-----------|--------|----------|
| I. Scope and roadmap | Pass | The features and the protocols do not change. |
| II. English and ASD-STE100 | Pass | All scripts, messages, and documents are in English. |
| III. i18n design | Pass | Section XII requires installer text only in English. The program text does not change. |
| IV. Modular workspace | Pass | No crate dependency changes. The release checks the headless tree for each target. |
| V. Low RAM use | Pass | The release profile does not change. |
| VI. Terminal and logs | Not applicable | No terminal code changes. |
| VII. OpenCollection and Git | Pass | The check rejects `libgit2-sys`. |
| VIII. Security and privacy | Pass | No telemetry and no account. A maintainer examines the Git history before publication. |
| IX. Network and TLS | Pass | R10. Downloads verify the server. |
| X. Headless engine and CLI | Pass | Each package runs a collection before the publication. |
| XI. Quality checks | Pass | `ci.yml` runs all checks. This feature closes item D3 of features 001 to 004. |
| XII. Releases | Pass | All three operating systems, both presets, and tests of both installers. |

## Project Structure

### Documentation (this feature)

```text
specs/005-release-installers/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── installers.md            # Commands, options, messages, and exit status
│   ├── release-artifacts.md     # File names, package content, and addresses
│   └── workflows.md             # Jobs, permissions, and installer tests
├── checklists/requirements.md
└── tasks.md                     # /speckit-tasks creates this file
```

### Source Code (repository root)

```text
LICENSE                          # MIT text
Cargo.toml                       # license = "MIT"
README.md                        # Installation, options, removal, and source build
about.toml                       # Accepted licenses and the four targets
about.hbs                        # Template of THIRD-PARTY-LICENSES
.cargo/config.toml               # Static C runtime for the MSVC targets
.github/rust-version             # Compiler version of the workflows
.github/workflows/
├── ci.yml                       # Quality checks
└── release.yml                  # Build, checks, and publication
crates/
├── */Cargo.toml                 # license.workspace = true
└── apiman-core/tests/git_process_windows.rs  # Time limit of Git on Windows
scripts/
├── install.sh
├── install.ps1
├── targets.txt                  # Target, runner, and package format of each platform
├── presets.txt                  # Cargo features of each preset
├── check-license.sh             # MIT text and license of each crate
├── notices.sh                   # Creates and checks THIRD-PARTY-LICENSES
├── check-binary.sh              # Link rules and crate check of one executable
├── package.sh                   # Creates the packages and SHA256SUMS
├── check-packages.sh            # Checks one directory of packages
└── tests/
    ├── make-sample-packages.sh  # Small programs in place of the real packages
    ├── make-release-tree.sh     # Creates the two address paths for the local server
    ├── server.py                # Local server for the Unix tests
    ├── install_test.sh
    ├── install_test.ps1
    ├── check_packages_test.sh   # One defect for each check
    ├── verify_package.sh        # Starts one package on its operating system
    └── smoke/                   # Sample collection and the answer of the local server
docs/releasing.md                # Release, withdrawal, and correction steps for maintainers
.specify/memory/constitution.md  # Version 1.0.1, POSIX shell in section XII
```

**Structure Decision**: The scripts contain the logic, and the workflows only call them. A developer can thus run the
package step and the Unix installer tests on a local computer.

## Implementation Order

1. Add the license, the metadata, and the notices (User Story 5).
2. Add `ci.yml` and run it on all three operating systems. Correct the defects that macOS and Windows show. No earlier
   test ran on these systems, so this step has the largest uncertainty.
   The label `all-platforms` on the pull request starts these checks.
3. Add the build, `package.sh`, and `check-packages.sh`. Prove the static Linux build first.
4. Add `install.sh` with its tests on Linux and macOS (User Stories 1, 2, 3, and 4).
5. Add `install.ps1` with its tests (User Stories 3, 4, and 5).
6. Add `release.yml` with the dry run and the planned defects (User Story 6). Temporary branches start the dry runs.
7. Update the README and add `docs/releasing.md`. Run the quickstart guide.
8. A maintainer merges the pull request and does the steps before the first release.

One pull request contains the design documents and the full implementation. The maintainer merges it only after step 7.

## Steps for a Maintainer

These steps need a person, and they block the first public release:

1. Do the manual scenarios of features 003 and 004 on macOS and Windows (FR-072).
2. Examine the full Git history for secrets and private data (FR-064).
3. Make the repository public (FR-063). The install commands cannot work before this step.
4. Turn on immutable releases, the rule for the `main` branch, and a rule that protects the `v*` tags.
5. Rehearse a release and a withdrawal in a temporary public repository.
6. Push the first tag.

The rule for the `main` branch starts with step 4. Before that, the maintainer examines the result of `ci.yml` before
each merge (FR-069).

## Design Rules

- **Verification first**: No code reads the content of a package before the checksum is correct.
- **One replacement**: Only one command changes the installed executable, and it is the last change.
- **No test code in the installers**: The tests change the environment, the server, and the files.
- **One source for each list**: `scripts/targets.txt` lists the platforms, and `scripts/presets.txt` lists the
  presets. The data model lists the options.
- **Same files**: After the `package` job, no job changes a release file. Only a planned defect in a dry run does this.

## Corrections of the Plan Input

| Input | Plan | Reason |
|-------|------|--------|
| Only Linux packages | Four platforms | Decision of the maintainer, and section XII |
| Bash with `pipefail` | POSIX shell | FR-065 and section XII. The documented commands use `\| sh`. |
| `raw.githubusercontent.com/.../main` | `releases/latest/download` | FR-059 |
| `APIMAN_PRESET=headless curl ... \| bash` | `curl ... \| APIMAN_PRESET=headless sh` | The first form sets the variable only for `curl`. |
| `main "$@"` as the last line | `{ main "$@"; }` | An incomplete last line can run `main` without the options. |
| No crate with `openssl` in its name | Exact crate names | `openssl-probe` is a permitted crate. |
| `cargo clippy --all-targets` | Also `--workspace` | Section XI requires all crates. |
| Three files in each package | Also `THIRD-PARTY-LICENSES` | FR-041 |
| `OSArchitecture` | The registry first | It can report the emulated processor. |
| Synthetic Windows package in the tests | The real package | FR-061 |

## Complexity Tracking

No violation is open.

Item D7 is closed. Version 1.0.0 of the constitution named Bash for `scripts/install.sh`, but FR-065 requires the POSIX
shell. The maintainer decided on 2026-12-31 to use the POSIX shell everywhere. Version 1.0.1 contains this correction,
and this plan changes no other rule.
