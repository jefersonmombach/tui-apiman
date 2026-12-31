# Contract: Installers

**Feature**: [spec.md](../spec.md) | **Plan**: [plan.md](../plan.md)

[data-model.md](../data-model.md#installer-selection) gives the options, the environment settings, and the defaults.
[release-artifacts.md](./release-artifacts.md) gives the file names and the addresses.

## User commands

`<url>` is `https://github.com/jefersonmombach/tui-apiman/releases/latest/download`.

Linux and macOS:

```bash
curl -fsSL <url>/install.sh | sh
curl -fsSL <url>/install.sh | sh -s -- --preset headless
curl -fsSL <url>/install.sh | APIMAN_PRESET=headless sh
wget -qO- <url>/install.sh | sh
```

The environment setting must be before `sh`, not before `curl`.

A pipe hides a failed download: `sh` then receives an empty script and returns 0. An automation job must use two steps:

```bash
curl -fsSLo install.sh <url>/install.sh && sh install.sh --preset headless
```

Windows:

```powershell
irm <url>/install.ps1 | iex
$env:APIMAN_PRESET = "headless"; irm <url>/install.ps1 | iex
& ([scriptblock]::Create((irm <url>/install.ps1))) -Preset headless -AddToPath
```

`$env:APIMAN_PRESET` keeps its value until the end of the PowerShell session.

## Common behavior

1. Validate all options. An error lists the valid values or shows an example.
2. Detect the platform, and look for the necessary tools.
3. Download `SHA256SUMS`, and validate each line.
4. Find the entry for the preset, the version, and the target.
5. Download the package, and compare its checksum.
6. Extract only the executable into the temporary directory.
7. Copy it into the install directory under a temporary name, and start it with `--version`.
8. Replace the target in one step.
9. Print the version, the preset, and the full path.
10. Examine the search path.

These rules apply to both installers:

- The output is only in English. Status lines go to stdout. Errors and warnings go to stderr.
- The installer asks no question and sends no telemetry.
- The temporary files do not exist after the end, also after an interruption.
- An unknown option is an error.
- The base address must use `https`. `http` is valid only for the exact hosts `127.0.0.1`, `localhost`, and `[::1]`.

## Exit status

| Result | `install.sh` | `install.ps1` |
|--------|--------------|---------------|
| Success | 0 | 0 |
| Each failure | 1 | `throw`, which gives 1 from `powershell -c` and `-File` |
| Interruption | 129, 130, or 143 | The value of PowerShell |

`install.ps1` never uses `exit`, because this command closes the terminal of the user.

## Messages

Each error starts with `error: `. The text between angle brackets changes.

| Condition | The message must contain |
|-----------|--------------------------|
| Unknown preset | The value, `tui`, and `headless` |
| Invalid version | The value, and the example `0.1.0` |
| Version does not exist | The requested version, and the example `0.1.0` |
| No good release | That no release is available |
| No package for the platform | `<target>`, that no package is published yet, and the source-build address |
| Manifest without the entry | The package name |
| Malformed manifest | `SHA256SUMS` |
| Different checksum | The package name, the expected checksum, and the actual checksum |
| Missing tool | The tool name. For the download tool: `curl` and `wget`. |
| `wget` without certificate checks | That `wget` cannot verify the server, and `curl` as the solution |
| No write permission | The directory, and `--install-dir` or `-InstallDir` as the solution |
| Executable in use | The path, and the instruction to close the program |
| Unix shell on Windows | The PowerShell command |

The platform message applies when the manifest has no entry for the target in both presets. The source-build address is
`https://github.com/jefersonmombach/tui-apiman#build-from-source`.

After a success, these messages can also appear:

| Condition | Message |
|-----------|---------|
| The search path does not contain the directory | Commands that the user can copy |
| A different `apiman` comes first | A warning with its path |

## `install.sh`

- POSIX shell syntax, without Bash extensions. The last line is `{ main "$@"; }`.
- The options accept `--name value` and `--name=value`. `--help` prints the options.
- The necessary tools are `uname`, `mktemp`, `tar`, `gzip`, `chmod`, `cp`, `mv`, `mkdir`, and `rm`. It also needs `curl`
  or `wget`, and `sha256sum` or `shasum`.
- `--install-dir` accepts a relative path. It also accepts `~/` at the start, because `sh` does not expand
  `--install-dir=~/bin`.
- It never changes a shell configuration file, and it never calls `sudo`.
- New directories have no write permission for other users.

## `install.ps1`

- Windows PowerShell 5.1 and PowerShell 7 or later. The file has only ASCII characters.
- `param(...)` is at the top, and one `& { ... }` block contains all other code.
- It does not change the settings of the user session.
- The search path of the user changes only with `-AddToPath` or `APIMAN_ADD_TO_PATH=1`. The other entries stay
  identical, and a second request adds nothing.
- New directories give write permission only to the user, the administrators, and the system.
