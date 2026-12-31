# Contract: Release Files

**Feature**: [spec.md](../spec.md) | **Plan**: [plan.md](../plan.md)

The installers, the README, and later releases depend on these names. A change of a name breaks old installers.

## Files of one release

For version `0.1.0`:

```text
apiman-0.1.0-tui-x86_64-unknown-linux-musl.tar.gz
apiman-0.1.0-tui-aarch64-apple-darwin.tar.gz
apiman-0.1.0-tui-x86_64-apple-darwin.tar.gz
apiman-0.1.0-tui-x86_64-pc-windows-msvc.zip
apiman-0.1.0-headless-x86_64-unknown-linux-musl.tar.gz
apiman-0.1.0-headless-aarch64-apple-darwin.tar.gz
apiman-0.1.0-headless-x86_64-apple-darwin.tar.gz
apiman-0.1.0-headless-x86_64-pc-windows-msvc.zip
SHA256SUMS
install.sh
install.ps1
```

`SHA256SUMS` lists only the eight packages.

## Package content

| File | Rule |
|------|------|
| `apiman` or `apiman.exe` | Mode `0755` in `.tar.gz` packages |
| `LICENSE` | Equal to the file in the repository root |
| `README.md` | Equal to the file in the repository root |
| `THIRD-PARTY-LICENSES` | The texts and copyright notices for this preset |

The files are at the root of the package. No other file is present.

## Addresses

`<base>` is `https://github.com/jefersonmombach/tui-apiman/releases`.

| Address | Content |
|---------|---------|
| `<base>/latest/download/<file>` | A file of the latest release |
| `<base>/download/v<version>/<file>` | A file of one version |

A test server for `--base-url` must supply the same two paths.

## Package checks

`scripts/check-packages.sh <directory> <version>` returns exit code 0 only if all of these statements are true:

1. The directory contains exactly the expected packages.
2. `SHA256SUMS` has the correct format, the correct entry count, and correct checksums.
3. Each package contains exactly the four files, with the correct license text and file mode.
4. The Linux executables are static.

A check on the operating system of each package confirms these statements:

1. The checksum of the package is equal to its entry in `SHA256SUMS`. This check comes before the extraction.
2. `apiman --version` prints `apiman <version>`.
3. `apiman run` completes a sample collection against a local server with exit code 0.
4. The headless executable shows the help when it starts without a command.

The `build` job examines the libraries and the macOS signature with `scripts/check-binary.sh`.
