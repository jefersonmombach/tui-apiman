# Data Model: MIT License, Release Packages, and Installers

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

This feature stores no application data. The entities are files, names, and installer choices.

## Version

| Item | Rule |
|------|------|
| Source | `version` in `[workspace.package]` of `Cargo.toml` |
| Format | `MAJOR.MINOR.PATCH`, with an optional test part such as `-rc.1`. Build data with `+` is not valid. |
| Tag | `v` and the version, for example `v0.1.0` |
| Package name | The version without `v` |
| Installer input | `latest`, `0.1.0`, or `v0.1.0` |

## Preset

| Value | Spec name | Cargo features | Crates that must not be present |
|-------|-----------|----------------|---------------------------------|
| `tui` | Interactive preset | `tui,http` | `openssl`, `openssl-sys`, `native-tls`, `git2`, `libgit2-sys` |
| `headless` | Headless preset | `http` | The crates above, `apiman-tui`, `crossterm`, `arboard`, and all `ratatui` crates |

`tui` is the default value.

## Platform

| System | Processor names | Target | Format | Initial release |
|--------|-----------------|--------|--------|-----------------|
| Linux | `x86_64`, `amd64` | `x86_64-unknown-linux-musl` | `.tar.gz` | Yes |
| Linux | `aarch64`, `arm64` | `aarch64-unknown-linux-musl` | `.tar.gz` | No |
| macOS | `arm64`, `aarch64` | `aarch64-apple-darwin` | `.tar.gz` | Yes |
| macOS | `x86_64` | `x86_64-apple-darwin` | `.tar.gz` | Yes |
| Windows | `AMD64` | `x86_64-pc-windows-msvc` | `.zip` | Yes |
| Windows | `ARM64` | `aarch64-pc-windows-msvc` | `.zip` | No |

The installers know all six targets. The checksum manifest decides which packages are available.

## Package

- **Name**: `apiman-<version>-<preset>-<target>.<format>`
- **Content**: `apiman` or `apiman.exe`, `LICENSE`, `README.md`, and `THIRD-PARTY-LICENSES`, at the root of the package
- **Relationships**: One package has one preset, one platform, and one manifest entry.

## Checksum manifest

- **Name**: `SHA256SUMS`
- **Line**: 64 lowercase hexadecimal digits, two spaces, and one package name
- **Validation**:
  - Each line has the correct format, and no name appears two times.
  - An empty file or one malformed line makes the full manifest invalid.
- **Entry count**: The number of lines is equal to the number of packages. The initial release has eight. Only release
  verification examines this rule, because a later release can have more platforms (FR-055).

## Release

| Field | Content |
|-------|---------|
| Tag | One tag, which never moves |
| Files | Eight packages, `SHA256SUMS`, `install.sh`, and `install.ps1` |

```text
candidate --all checks pass--> draft --publish--> latest --newer release--> earlier
candidate --a check fails----> rejected          latest or earlier --maintainer--> withdrawn
candidate with a test version --publish--> test version
```

- Users see only the states latest, earlier, test version, and withdrawn.
- GitHub stores a test version and a withdrawn release as a pre-release. The release notes give the reason.
- The files do not change in any public state (FR-068).

## Installer selection

| Field | Option (Unix) | Parameter (Windows) | Environment | Default |
|-------|---------------|---------------------|-------------|---------|
| Preset | `--preset` | `-Preset` | `APIMAN_PRESET` | `tui` |
| Version | `--version` | `-Version` | `APIMAN_VERSION` | `latest` |
| Install directory | `--install-dir` | `-InstallDir` | `APIMAN_INSTALL_DIR` | See below |
| Base address | `--base-url` | `-BaseUrl` | `APIMAN_BASE_URL` | The releases address of the repository |
| Search path update | Not available | `-AddToPath` | `APIMAN_ADD_TO_PATH=1` | No |

- The default directory is `$HOME/.local/bin` on Unix and `%LOCALAPPDATA%\Programs\tui-apiman` on Windows.
- The priority is: option, then environment, then default (FR-046). An empty environment value is the same as no value.
- The installer validates all fields before the first download (FR-047).

## Installation states

```text
validate -> detect -> manifest -> package -> verify -> extract -> stage -> start test -> replace -> report
```

- Each state can fail. A failure before `replace` changes no existing executable.
- `verify` always comes before `extract`.
- Each end deletes the temporary directory and the staged file.
