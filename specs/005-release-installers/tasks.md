---

description: "Task list for the license, the release packages, and the installers"
---

# Tasks: MIT License, Release Packages, and Installers

**Input**: Design documents from `/specs/005-release-installers/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/](./contracts/)

**Tests**: The specification requires automated tests (FR-037, FR-038, and FR-061). This list contains them.

**Organization**: Each user story has one phase. The P1 stories 1 and 4 come first. Story 6 also has the priority P1,
but it tests both installers. It thus comes after the stories that create them.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: The task can run in parallel with adjacent `[P]` tasks. It changes different files.
- **[Story]**: The user story of the task, for example `[US1]`.
- The text `data-model.md` identifies [data-model.md](./data-model.md). A name such as `Package.Name` gives the section
  and the field in that file. It is the source for field rules.
- The text `R1` to `R17` identifies a decision in [research.md](./research.md).
- The names `installers.md`, `release-artifacts.md`, and `workflows.md` identify files in [contracts/](./contracts/).
- **Maintainer**: A person with administrator access to the repository must do or approve the task.

## Rules for Every Task

- Section XI of the constitution applies to each task. A task that changes Rust code runs the quality commands of the
  README before its end.
- Run `shellcheck` for each changed shell script. Shell scripts use only POSIX syntax (R9).
- Write all code, messages, and comments in English (FR-015, SC-009).
- An integration test task comes after the code that it tests. A commit with failing tests would break section XI.
- Obey the "Design Rules" of the plan. The installers contain no test code.
- Each workflow action has a full commit hash. Each installed tool has a fixed version.
- Do not push, merge, publish, or change repository settings without the approval of the maintainer.
- If a task changes a contract, update the contract in the same commit.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Add the license, the notices, and the shared settings. The behavior of the program does not change.

- [X] T001 In section XII of `.specify/memory/constitution.md`, change "Bash" to "POSIX shell" for `scripts/install.sh` and for the script tests. Set the version `1.0.1` and the amendment date. Do not change a different rule. Commit `4a58c64` contains this change.
- [X] T002 [P] Create `LICENSE` with the standard MIT text and the copyright line of R1 (FR-001, FR-002, SC-001).
- [X] T003 [P] Set `license = "MIT"` in `[workspace.package]` of `Cargo.toml`. Add `license.workspace = true` to `crates/apiman-core/Cargo.toml`, `crates/apiman-engine/Cargo.toml`, `crates/apiman-proto-http/Cargo.toml`, `crates/apiman-tui/Cargo.toml`, and `crates/apiman-cli/Cargo.toml` (FR-001).
- [X] T004 [P] Create `.cargo/config.toml` with `+crt-static` for `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc` (R4, FR-071).
- [X] T005 [P] Create `scripts/targets.txt`. Each line contains the target, the runner, and the package format of one initial platform. Take the values from `Platform.Target` and `Platform.Format` in `data-model.md` and the runners from R3 (FR-003, FR-055).
- [X] T006 Create `about.toml` with the accepted licenses of R2 and the four targets. Create `about.hbs`, which also contains the notices of the Rust standard library and of musl. Generate one file for each preset into `target/`, and compare the crate names with `cargo tree`. If `cargo-about` cannot do this, use the reaction in "Checks during implementation" of `research.md` (FR-041). Depends on T003.

**Checkpoint**: `cargo metadata` shows the MIT license for five crates. Both notice files contain all crates of their
preset.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Add the quality checks, prove the program on three operating systems, and create the packages.

**⚠️ CRITICAL**: All user stories need this phase.

### Quality checks

- [X] T007 Create `.github/workflows/ci.yml` with all jobs of "ci.yml" in `workflows.md` and the input `all_platforms`. Use only the permission `contents: read`. Start the macOS and Windows jobs only for the label `all-platforms` or for the input. The `scripts` job examines only the scripts that exist now (R15, FR-069, FR-070). Depends on T002, T003, and T006.
- [X] T008 [P] Create `crates/apiman-core/tests/git_process_windows.rs` for Windows only. Windows finds only `git.exe`, so the test compiles a small fake program with `rustc`. This program starts a child process and does not end. Confirm that the time limit of `GitClient` stops both processes (FR-072).
- [X] T009 [P] Examine all `#[cfg(unix)]` tests for functions that exist only on Linux. In `crates/apiman-core/tests/git_process.rs`, `alive` reads `/proc`, so it always returns false on macOS. Replace it with a method that works on both systems (FR-060).
- [X] T010 Push T002 to T009 to the pull request of this branch. Correct `.github/workflows/ci.yml` until all jobs pass on Linux. Do not merge the pull request (FR-069). Depends on T007, T008, and T009.
- [X] T011 Add the label `all-platforms` to the pull request to start `.github/workflows/ci.yml` on all systems. Remove the label between the corrections to save runner time. Correct each defect on macOS and Windows in the related crate below `crates/`. Do not skip a test without a comment that gives the reason. Repeat until all jobs pass (FR-060). Depends on T010.

### Packages

- [X] T012 [P] Create `scripts/tests/smoke/` with a small OpenCollection collection and the answer file of the local server. The collection sends one request to a loopback address from a variable, and it checks the status and the body (FR-043).
- [X] T013 Create `scripts/check-binary.sh` for the arguments target, preset, and file. Apply the link rules of R4 for Linux, macOS, and Windows, and `codesign --verify` on macOS. Use the tools of R4. Compare the exact names in `Preset.Crates that must not be present` of `data-model.md` with `cargo tree` for the target (FR-004, FR-008, FR-071, SC-003). Depends on T005.
- [X] T014 Build both presets for `x86_64-unknown-linux-musl` with the options in `Preset.Cargo features` of `data-model.md`, and run `scripts/check-binary.sh`. If a crate needs a system library, use the reaction in "Checks during implementation" of `research.md` (FR-004, FR-007). Depends on T013.
- [X] T015 Create `scripts/package.sh` for a directory of executables, a version, and an output directory. Read the platforms from `scripts/targets.txt`. Obey `Version.Package name`, `Package.Name`, `Package.Content`, `Checksum manifest.Name`, and `Checksum manifest.Line` in `data-model.md`. Restore the file mode, and make reproducible packages (R6, FR-005, FR-006, FR-010, FR-011, FR-012). Depends on T005 and T006.
- [X] T016 Create `scripts/check-packages.sh` with the first list of "Package checks" in `release-artifacts.md`. Obey `Checksum manifest.Validation` and `Checksum manifest.Entry count` in `data-model.md` (FR-043, SC-014). Depends on T015.
- [X] T017 Create `scripts/tests/check_packages_test.sh`. It creates packages from a small static C program that prints `apiman <version>`. It then makes one defect for each check: a missing package, an extra file, a missing license, a wrong checksum, a malformed manifest, a wrong mode, and a dynamic executable. `scripts/check-packages.sh` must reject each one. Add the test to the `scripts` job in `.github/workflows/ci.yml` (SC-012). Depends on T016.
- [X] T018 Create `scripts/tests/make-release-tree.sh`. It creates the two paths of "Addresses" in `release-artifacts.md` from a package directory and the two installers. It can also add an earlier version (R17). Depends on T015.

**Checkpoint**: All quality checks pass on three operating systems. A local command creates correct Linux packages.

---

## Phase 3: User Story 1 - Install the Default Interactive Preset With One Command (Priority: P1) 🎯 MVP

**Goal**: One command installs the interactive preset on Linux with a standard user account.

**Independent Test**: Start a local server with a release tree. Run the documented pipe command, and then start the
program.

- [X] T019 [US1] Create `scripts/install.sh` with the structure of R9, `--help`, and the options of `installers.md`. Obey `Preset.Value`, `Installer selection.Preset`, `Installer selection.Version`, `Installer selection.Install directory`, and `Installer selection.Base address` in `data-model.md`. Validate all options before a download, and apply the priority of the options (FR-013, FR-018, FR-019, FR-021, FR-044, FR-045, FR-046, FR-047, FR-050, FR-065).
- [X] T020 [US1] Add the detection to `scripts/install.sh`. Convert the names in `Platform.Processor names` of `data-model.md` for Linux. Look for all tools of `installers.md` before the first download, and name each missing tool (R11, FR-016, FR-052). Depends on T019.
- [X] T021 [US1] Add the downloads to `scripts/install.sh` with `curl` and `wget`. Select the version as R8 describes, and obey `Version.Installer input` in `data-model.md`. Add the messages for an unknown version, for no good release, and for a platform without a package (R10, FR-014, FR-017, FR-020, FR-022, FR-050, FR-055, FR-056). Depends on T020.
- [X] T022 [US1] Add the installation to `scripts/install.sh` in the sequence of "Installation states" in `data-model.md`. Compare the checksum before the extraction. Start the staged file with `--version`, replace the target with one `mv`, and print the result (R12, FR-023, FR-026, FR-027, FR-028, FR-029, FR-048, FR-049, FR-054). Depends on T021.
- [X] T023 [US1] Create `scripts/tests/install_test.sh`. It starts the local server and uses a separate home directory for each test. It uses real packages from `APIMAN_TEST_PACKAGES`, or packages with small shell scripts. `APIMAN_TEST_URL` and `APIMAN_TEST_TREE` select an external server (R17). Test the default installation with `curl` and with `wget` through `| sh`. Run it with `dash`, with the system `sh`, and one time with `bash` (R9). Always compare the output with `installers.md` (FR-037, FR-038, SC-002). Depends on T017, T018, and T022.
- [X] T024 [US1] Extend `scripts/tests/install_test.sh` with these cases: a directory with spaces, no write permission, a missing tool, an unknown version, an empty server, and a platform without a package. Refuse `http://example.com`, `http://localhost.example.com`, and `http://127.0.0.1@example.com` as the base address. Confirm that a new directory gives no write permission to other users. A fake `uname` simulates the platform (R17, FR-050, FR-054, SC-004). Depends on T023.
- [X] T025 [US1] Add `shellcheck -s sh` for `scripts/install.sh` to the `scripts` job in `.github/workflows/ci.yml` (R15). Depends on T022.

**Checkpoint**: The default installation works on Linux. The MVP needs also Phase 4 before users can use it.

---

## Phase 4: User Story 4 - Verify Package Integrity Before Installation (Priority: P1)

**Goal**: A damaged or changed download never installs, and it leaves no file.

**Independent Test**: Run the installer against trees with a valid package, a damaged package, and a damaged manifest.

- [X] T026 [US4] Complete the manifest check in `scripts/install.sh`. Obey `Checksum manifest.Line` and `Checksum manifest.Validation` in `data-model.md`. Add the messages for a missing entry, a malformed manifest, and a different checksum (FR-024, FR-025). Depends on T022.
- [X] T027 [US4] Add the cleanup to `scripts/install.sh` for the exit and for the signals `INT`, `TERM`, and `HUP`. Delete the temporary directory and the staged file. Stop when `wget` prints that it cannot verify certificates (R9, R10, FR-030, FR-050). Depends on T026.
- [X] T028 [US4] Extend `scripts/tests/install_test.sh` with a changed package, a missing entry, a missing manifest, a malformed manifest, and an incomplete download. Do each case with an empty directory and with an old executable. Also test a fake `cp` that writes one part and then fails, as on a full disk. Test a fake `wget` that prints the certificate text of R10. Replace `tar` with a program that records its start, and confirm that it did not start (FR-029, FR-050, SC-005, SC-006, SC-013). Depends on T027.
- [X] T029 [US4] Extend `scripts/tests/install_test.sh` with an incomplete installer. Cut the file at each byte of the last 200 bytes and at 50 earlier positions. No cut can change a file. Also stop the installer with each signal during a slow download (FR-051, SC-006). Depends on T027.

**Checkpoint**: The Linux installer is safe. Stories 1 and 4 together are the MVP.

---

## Phase 5: User Story 2 - Install the Headless Preset for Automation (Priority: P2)

**Goal**: Automation jobs install only the runner, without a terminal and without a question.

**Independent Test**: Install the headless preset in a job without a terminal. Run the smoke collection.

- [X] T030 [US2] Extend `scripts/tests/install_test.sh` with the headless preset through `sh -s -- --preset headless`, `--preset=headless`, and `APIMAN_PRESET=headless` before `sh`. Confirm that an option has priority over the environment. Correct `scripts/install.sh` if a case fails (FR-018, FR-038, FR-046). Depends on T028.
- [X] T031 [US2] Extend `scripts/tests/install_test.sh` with an unknown preset, an unknown option, and an option without a value. Confirm that the server receives no request. Compare the valid values with `Preset.Value` in `data-model.md` (FR-047). Depends on T030.
- [X] T032 [US2] Extend `scripts/tests/install_test.sh` with a run without a terminal and with a closed standard input. With real packages, run `apiman --help` and the collection in `scripts/tests/smoke/`. Then replace the headless preset with the interactive preset (FR-043, FR-044, SC-003). Depends on T012 and T031.

**Checkpoint**: Both presets install on Linux.

---

## Phase 6: User Story 3 - Install on macOS and Windows (Priority: P2)

**Goal**: Users on macOS and Windows install the program with the same pattern.

**Independent Test**: Run each installer on a clean macOS computer and on a clean Windows computer. Start both presets.

### macOS

- [X] T033 [US3] Extend the detection in `scripts/install.sh` for macOS, for Rosetta, and for a Unix shell on Windows. Use `shasum -a 256` when `sha256sum` does not exist (R11, FR-013, FR-016). Depends on T027.
- [X] T034 [US3] Make `scripts/tests/install_test.sh` work on macOS with its tools. Add the fake `uname` cases for macOS, for Rosetta with a fake `sysctl`, and for `MINGW64_NT`. Without real packages, small shell scripts replace the executables (R17). Confirm that the installed file has no `com.apple.quarantine` mark (FR-037, FR-061). Depends on T032 and T033.

### Windows

- [X] T035 [P] [US3] Create `scripts/install.ps1` with the structure of R13 and the parameters of `installers.md`. Obey `Preset.Value`, the same fields of `Installer selection` as T019, and `Installer selection.Search path update` in `data-model.md`. Validate all values before a download (FR-013, FR-018, FR-019, FR-021, FR-044, FR-045, FR-046, FR-047, FR-050, FR-051).
- [X] T036 [US3] Add the detection and the downloads to `scripts/install.ps1`. Use the registry value of R11, TLS 1.2 on version 5.1, and the final address check of R10. Add the messages for the platform, the version, and the manifest (FR-016, FR-017, FR-020, FR-022, FR-050, FR-056). Depends on T035.
- [X] T037 [US3] Add the verification and the installation to `scripts/install.ps1`. Compare the checksum before the extraction, and use the .NET classes for both steps. Start the staged file, and replace the target as R12 describes. Set the permissions of new directories, and delete all temporary files in `finally` (FR-023 to FR-030, FR-048, FR-049, FR-054). Depends on T036.
- [X] T038 [US3] Create `scripts/tests/install_test.ps1` for PowerShell 5.1 and 7 with a local server. Without real packages, use a small program from `rustc`. Test both presets through `irm | iex` and through a script block, all error cases of T024, T028, and T031, an incomplete script, and an executable in use. Leave out the fake programs of T028. Confirm the permissions of a new directory, and confirm that the installed file has no `Zone.Identifier` stream (FR-037, FR-038, FR-050, FR-054, FR-061, SC-004, SC-005, SC-006, SC-013). Depends on T018 and T037.
- [X] T039 [US3] In `scripts/tests/install_test.ps1`, confirm that the user session stays open after an error. Confirm that strict mode, the error preference, and the TLS setting do not change. Stop the installer during a slow download, and confirm that no temporary file stays. Confirm the exit codes of `powershell -c` and `-File` (R13, FR-030, FR-048, SC-006). Depends on T038.
- [X] T040 [P] [US3] Add `PSScriptAnalyzer` and a check for ASCII characters without a byte order mark to the `scripts` job in `.github/workflows/ci.yml` (R13, R15). Depends on T037.

**Checkpoint**: Both installers pass their tests on their operating systems with test packages.

---

## Phase 7: User Story 5 - Install Without Administrator Rights Under a Clear License (Priority: P2)

**Goal**: The installers help with the search path and change it only at the request of the user.

**Independent Test**: Install with a standard account, with and without the install directory in the search path.

- [X] T041 [P] [US5] Add the search path check to `scripts/install.sh`. Print commands that the user can copy, and never change a shell file. Show a warning when a different `apiman` comes first (FR-031, FR-032, FR-033, FR-053). Depends on T033.
- [X] T042 [P] [US5] Add the search path check and the optional update to `scripts/install.ps1` as R14 describes. Change only the user value, keep all other entries and the value type, and add no second entry (FR-031, FR-032, FR-034, FR-035, FR-036, FR-053). Depends on T037.
- [X] T043 [P] [US5] Extend `scripts/tests/install_test.sh`. Test a search path with and without the directory, and a different `apiman`. Compare all shell files before and after. Confirm that the script does not call `sudo` (FR-028, SC-007). Depends on T034 and T041.
- [X] T044 [P] [US5] Extend `scripts/tests/install_test.ps1`. Test the default, `-AddToPath` two times, `APIMAN_ADD_TO_PATH=1`, an entry with `%USERPROFILE%`, and an entry with a different case. Restore the old value at the end (FR-034, FR-035, FR-036, SC-007). Depends on T039 and T042.

**Checkpoint**: Both installers obey the full contract in `installers.md`.

---

## Phase 8: User Story 6 - Upgrade Cleanly and Block Broken Releases (Priority: P1)

**Goal**: A broken package or a broken installer never becomes public.

**Independent Test**: Start release verification with a correct candidate, and then with planned defects.

- [X] T045 [P] [US6] Add the upgrade tests to `scripts/tests/install_test.sh`: an old program that prints `apiman 0.0.1`, an earlier selected version, a new program that does not start, and a test version. When a public release exists, also upgrade from it (FR-020, FR-029, FR-038, FR-056, SC-013). Depends on T043.
- [X] T046 [P] [US6] Add the same upgrade tests and the change of the preset to `scripts/tests/install_test.ps1` (FR-029, FR-038, SC-013). Depends on T044.
- [X] T047 [US6] Create `.github/workflows/release.yml` with its start events, inputs, and the jobs `version`, `quality`, and `build` of `workflows.md`. Compare `Version.Source`, `Version.Format`, and `Version.Tag` in `data-model.md`. Compare the tag only for a start from a tag. Create the matrix from `scripts/targets.txt`, and run `scripts/check-binary.sh` for each executable. Set the macOS version of R4 (FR-003, FR-042, FR-060, FR-070). Depends on T011 and T013.
- [X] T048 [US6] Add the job `package` to `.github/workflows/release.yml`. It creates the notices, the packages of `Checksum manifest.Entry count` in `data-model.md`, and the manifest, and it runs `scripts/check-packages.sh`. It uploads the files in `Release.Files` of `data-model.md` as one artifact (FR-006, FR-012, FR-041, SC-014). Depends on T016 and T047.
- [X] T049 [US6] Create `scripts/tests/verify_package.sh` with the second list of "Package checks" in `release-artifacts.md`. Add the job `verify-package` to `.github/workflows/release.yml` for each operating system. The checksum check comes first. On Linux, run it in unchanged images of Debian, Ubuntu, Fedora, and Alpine (FR-004, FR-042, FR-043, FR-071, SC-011). Depends on T012 and T048.
- [X] T050 [US6] Add the job `test-installers` to `.github/workflows/release.yml` with the real packages. The server for Alpine runs outside the container. Run `scripts/tests/install_test.sh` on Ubuntu, both macOS runners, and Alpine without Bash and `curl`. Run `scripts/tests/install_test.ps1` with PowerShell 5.1 and 7. On the runner `windows-11-arm`, confirm only the platform message (R17) (FR-037, FR-038, FR-061, FR-065, SC-011). Depends on T045, T046, and T048.
- [X] T051 [US6] Add the jobs `preview` and `publish` to `.github/workflows/release.yml`. `preview` needs all earlier jobs. `publish` runs only for a tag without `dry_run`, and it is the only job with `contents: write`. It deletes an old draft of the same tag, creates the draft, uploads the files, compares the checksums, and publishes. It marks a test version as a pre-release. Obey `Release.Tag` in `data-model.md` (R16, FR-039, FR-057, FR-058, FR-059, FR-068, SC-008). Depends on T049 and T050.
- [X] T052 [US6] Add the job `verify-public` to `.github/workflows/release.yml`. It runs the documented commands on each operating system against the public address of the current repository. In a rehearsal repository, it also sets `APIMAN_BASE_URL`. For a test version, it selects the version (R16). Depends on T051.
- [X] T053 [US6] Add the input `planned_defect` to `.github/workflows/release.yml`. `package` changes one byte of a package after the `package` job. `installer` removes the checksum comparison from the installer copy. Each value makes a dry run. Add the temporary start event for the branches `dry-run/*` of R16 (FR-039, SC-012). Depends on T051.
- [X] T054 [US6] With the approval of the **maintainer**, push the three `dry-run/*` branches. Compare the results with "Dry run of a release" in `specs/005-release-installers/quickstart.md`, and correct each defect in `.github/workflows/release.yml` or in `scripts/`. Then remove the temporary start event and delete the three branches (FR-039, FR-040, SC-008, SC-012). Depends on T052 and T053.

**Checkpoint**: The dry run passes. Both planned defects prevent the publication.

---

## Phase 9: Polish & Cross-Cutting Concerns

**Purpose**: Complete the documents, and prepare the first public release.

- [X] T055 [P] Add the installation to `README.md`: the commands of `installers.md` for `curl`, `wget`, and PowerShell, the two-step command for automation, the options, the removal steps, and the license. Add the section "Build from source" with `cargo install --git` and the feature sets. Correct the statement about the preset names (FR-009, FR-014, FR-062, FR-066). Depends on T044.
- [X] T056 [P] Create `docs/releasing.md` with the steps for a release, a test version, a withdrawal, and a correction. Include the repository settings of the plan and the reaction to a failed `verify-public` job (R16, FR-063, FR-064, FR-067, FR-068). Depends on T052.
- [X] T057 Search `scripts/` and `.github/workflows/` for each network request. Confirm that none sends data about the user (FR-040). Compare all messages with `installers.md`, and confirm that each message is in English (FR-015, SC-009). Depends on T054.
- [X] T058 Do all steps in `specs/005-release-installers/quickstart.md` that need no public release. Add a "Recorded results" section with each result and each step that you cannot do. Then the **maintainer** merges the pull request. Depends on T055, T056, and T057.
- [ ] T059 **Maintainer**: Do the manual scenarios of `specs/003-git-cli-runner/quickstart.md` and `specs/004-interactive-tui/quickstart.md` on macOS and Windows with the packages of the dry run. Record the results there (FR-072). Depends on T054.
- [ ] T060 **Maintainer**: Examine the full Git history for secrets and private data, with a scanner and with a manual review. Then make the repository public, and apply the settings in `docs/releasing.md` (FR-063, FR-064, FR-069). Depends on T056, T058, and T059.
- [ ] T061 **Maintainer**: Rehearse a release and a withdrawal in a temporary public repository. Correct `docs/releasing.md` if "latest" does not return to the previous release (FR-067). Depends on T056.
- [ ] T062 **Maintainer**: Push the first tag. Then do "After the first release" in `specs/005-release-installers/quickstart.md`, and record the time of the installation (FR-058, SC-002, SC-010). Depends on T060 and T061.

---

## Dependencies & Execution Order

### Phase Dependencies

```text
Phase 1 --> Phase 2 --> Phase 3 US1 --> Phase 4 US4 --> Phase 5 US2 --> Phase 6 US3 --+
                                                                                      |
        +-----------------------------------------------------------------------------+
        |
        +--> Phase 7 US5 --> Phase 8 US6 --> Phase 9
```

### User Story Dependencies

- **US1 (P1)**: It needs the packages and the release tree of Phase 2.
- **US4 (P1)**: It completes the installer of US1. Users must not get the installer before this story is complete.
- **US2 (P2)**: It needs US1 and US4. It adds mostly tests, because the installer handles both presets from the start.
- **US3 (P2)**: The macOS tasks need US4 and US2. The Windows tasks T035 to T037 need only Phase 2.
- **US5 (P2)**: It needs both installers. Phase 1 already contains its license tasks, because each package needs them.
- **US6 (P1)**: It needs all other stories, because it tests both installers with real packages.

### Parallel Opportunities

- Phase 1: T002, T003, T004, and T005
- Phase 2: T008 and T009. T012 to T018 can start before T010 is complete.
- US3: T035 to T037 can run in parallel with Phases 3, 4, and 5.
- US5: T041 and T042. Then T043 and T044.
- US6: T045 and T046. T047 can start after T011 and T013.
- Phase 9: T055 and T056
- US1, US4, and US2 have no parallel tasks, because they change the same two files.

---

## Parallel Examples

```bash
# Phase 1
Task: "T002 Create LICENSE"
Task: "T003 Set the license in Cargo.toml and in five crates"
Task: "T004 Create .cargo/config.toml"
Task: "T005 Create scripts/targets.txt"

# User Story 3, with a second developer during Phases 3 to 5
Task: "T019 to T032 Unix installer in scripts/install.sh"
Task: "T035 to T037 Windows installer in scripts/install.ps1"

# User Story 5
Task: "T041 Search path check in scripts/install.sh"
Task: "T042 Search path check and update in scripts/install.ps1"

# User Story 6
Task: "T045 Upgrade tests in scripts/tests/install_test.sh"
Task: "T046 Upgrade tests in scripts/tests/install_test.ps1"
```

---

## Implementation Strategy

### MVP First

1. Complete Phases 1 and 2. The quality checks then run on three operating systems.
2. Complete Phases 3 and 4. The Linux installer is then complete and safe (US1 and US4).
3. Stop, and run the independent test of both stories with a local server.

The MVP is not a public release. FR-003 and FR-039 require all platforms and release verification first.

### Incremental Delivery

1. Push each group of tasks to the one pull request of this branch. Do not merge it before T058.
2. Add US2, US3, and US5. Each story adds tests to the same two test scripts.
3. Add US6, and do the dry runs with the temporary branches.
4. Complete T055 to T058, and merge the pull request. A merge publishes nothing.
5. The maintainer does T059 to T062 and publishes the first release.
