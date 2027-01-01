# Quickstart: Validate the License, the Packages, and the Installers

**Feature**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

Use this guide after implementation. It proves that the feature works from end to end.

## Prerequisites

- The Rust toolchain of the README, and the target `x86_64-unknown-linux-musl`
- `musl-gcc`, `cargo-about`, `shellcheck`, `python3`, `curl`, `tar`, and `zip`
- Docker or Podman for the Linux distributions
- The `gh` program with access to the repository

## License

```bash
head -n 3 LICENSE
cargo metadata --no-deps --format-version 1 | grep -o '"license":"[^"]*"' | sort | uniq -c
```

**Expected result**: The MIT title and the copyright line appear. The second command prints `"license":"MIT"` five
times (SC-001).

## Local packages

```bash
export CC_x86_64_unknown_linux_musl=musl-gcc
cargo build -p apiman-cli --release --locked --target x86_64-unknown-linux-musl \
  --no-default-features --features http
readelf -l target/x86_64-unknown-linux-musl/release/apiman | grep INTERP
readelf -d target/x86_64-unknown-linux-musl/release/apiman | grep NEEDED
sh scripts/tests/check_packages_test.sh
```

**Expected result**: Both `readelf` checks print nothing. The self-test reports each planned defect as rejected.

## Local installer tests

```bash
shellcheck -s sh scripts/install.sh
sh scripts/tests/install_test.sh
```

On Windows:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/tests/install_test.ps1
pwsh -File scripts/tests/install_test.ps1
```

**Expected result**: All tests in the [test table](./contracts/workflows.md#installer-tests) pass. No temporary file
stays (SC-004 to SC-007, SC-013).

## Quality checks on three operating systems

```bash
gh pr edit --add-label all-platforms
```

**Expected result**: All jobs pass on Linux, macOS, and Windows.

After the merge, use `gh workflow run ci.yml --ref main -f all_platforms=true`. GitHub accepts a manual start only for a
workflow that also exists on the `main` branch.

## Dry run of a release

Before the merge, the temporary start event of R16 makes the dry runs:

```bash
git push origin HEAD:dry-run/none
git push origin HEAD:dry-run/package
git push origin HEAD:dry-run/installer
```

After the merge, use these commands:

```bash
gh workflow run release.yml --ref main
gh workflow run release.yml --ref main -f planned_defect=package
gh workflow run release.yml --ref main -f planned_defect=installer
```

| Run | Expected result |
|-----|-----------------|
| Without a defect | All checks pass. `preview` prints 11 files, and `publish` does not run. |
| With a package defect | `verify-package` fails, and `preview` and `publish` do not run (SC-012). |
| With an installer defect | `test-installers` fails, and `preview` and `publish` do not run (SC-012). |

The run without a defect also proves SC-002, SC-003, SC-011, and SC-014.

## After the first release

Run the documented commands on a clean computer for each operating system:

```bash
curl -fsSL https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.sh | sh
"$HOME/.local/bin/apiman" --version
```

```powershell
irm https://github.com/jefersonmombach/tui-apiman/releases/latest/download/install.ps1 | iex
& "$env:LOCALAPPDATA\Programs\tui-apiman\apiman.exe" --version
```

| Check | Expected result |
|-------|-----------------|
| Time with a 10 Mbit/s connection | Less than 60 seconds (SC-010) |
| First start on macOS and Windows | The operating system does not block the program. |
| Windows on ARM64, if no automated job did this check | The installer stops with the platform message. |
| Withdrawal, in the temporary repository | A default installation gets the previous good release. |

## Recorded results

These results are from 2026-12-31. The first table is from before the merge. The dry runs used the commit `fa90946`.

| Step | Result |
|------|--------|
| License | Passed: the MIT title, the copyright line, and five times `"license":"MIT"` |
| Local packages | Passed: no `INTERP` and no `NEEDED`. The self-test rejected each planned defect. The computer had no `musl-gcc`, so this build used `gcc`. The dry run used `musl-gcc`. |
| Local installer tests | Passed on Linux: 93 tests. The Windows tests ran only in the workflows. |
| Quality checks on three operating systems | Passed on Linux, macOS, and Windows |
| Dry run without a defect | [Passed](https://github.com/jefersonmombach/tui-apiman/actions/runs/53042570947): `preview` printed 11 files, and `publish` did not run. |
| Dry run with a package defect | [Stopped](https://github.com/jefersonmombach/tui-apiman/actions/runs/53044261404): `verify-package` and the installer tests on Linux and Alpine failed. `preview` and `publish` did not run. |
| Dry run with an installer defect | [Stopped](https://github.com/jefersonmombach/tui-apiman/actions/runs/53044265274): `test-installers` failed on Linux, Alpine, macOS, and Windows. `preview` and `publish` did not run. |
| Git history (T060) | `gitleaks` 8.30.1 examined all commits. It reported one value, and this value is sample data of a test. |
| Repository settings (T060) | The repository is public, and the settings of the [release guide](../../docs/releasing.md) are active. |
| Network requests and messages (T057) | The installers only read release files, and they send no data about the user. All messages are in English and agree with the contract. |

### First release

Version 0.1.0 became public on 2026-12-31.

| Step | Result |
|------|--------|
| Release workflow | [Passed](https://github.com/jefersonmombach/tui-apiman/actions/runs/53049567864): all jobs, also `publish` and `verify-public`. The release has 11 files and is immutable. |
| Documented commands | `verify-public` passed on Linux, macOS (ARM64 and x86_64), and Windows (PowerShell 5.1 and 7). The operating systems did not block the program. |
| Time with a 10 Mbit/s connection (SC-010) | 3.4 seconds on Linux, for the default preset. `curl` had a limit of 1250 kB/s. |
| Public files | All checksums are correct, and `scripts/check-packages.sh` accepts the eight packages. |

These steps are not done. The maintainer decided to publish before them:

- The rehearsal of a release and a withdrawal (T061). No withdrawal was done yet.
- The manual scenarios of features 003 and 004 on macOS and Windows (T059)

## References

- [Installers](./contracts/installers.md)
- [Release files](./contracts/release-artifacts.md)
- [Workflows](./contracts/workflows.md)
- [Data model](./data-model.md)
