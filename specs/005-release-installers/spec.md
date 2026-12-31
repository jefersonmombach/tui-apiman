# Feature Specification: MIT License, Release Packages, and Installers

**Feature Branch**: `005-release-installers`

**Created**: 2026-12-31

**Status**: Draft

**Input**: User description: "Specify the fifth feature for tui-apiman: MIT licensing, release packaging, distribution
presets, and single-line user installers. This feature defines the MIT license across the project and publishes prebuilt
release packages."

## Overview

This feature lets users install the `apiman` program with one terminal command. It puts the project under the MIT
license. It also publishes prebuilt release packages for Linux, macOS, and Windows.

Users select one of two presets. Each installer verifies the package before it puts a file into the install directory.
Automated checks examine each release before it becomes public.

These terms have one meaning in this document:

- **Package**: One compressed file that contains the executable of one preset for one platform.
- **Preset**: A standard set of functions in one package. The presets are the interactive preset and the headless
  preset. Users select them with the names `tui` and `headless`.
- **Platform**: One operating system together with one processor architecture.
- **Initial platforms**: The platforms of the initial release. They are Linux on 64-bit x86, macOS on ARM64, macOS on
  64-bit x86, and Windows on 64-bit x86.
- **Checksum manifest**: The file that lists the cryptographic checksum of each package in one release.
- **Installer**: The script that downloads, verifies, and installs one package.
- **Install directory**: The directory that receives the executable.
- **Search path**: The list of directories in which the terminal looks for a command.
- **Release candidate**: The packages, the checksum manifest, and the installers of a release that is not public yet.
- **Release verification**: The automated checks of one release candidate.
- **Withdrawn release**: A public release that a maintainer marked as broken. It is not the latest release.

"Feature 003" is the specification in `specs/003-git-cli-runner`. "Feature 004" is the specification in
`specs/004-interactive-tui`.

### In Scope

- The MIT license in the repository, in the project metadata, and in each package
- Packages of both presets for the four initial platforms
- A package layout that accepts more processor architectures in later releases
- The interactive preset and the headless preset
- One executable name for both presets
- One checksum manifest for each release
- One installer for Linux and macOS, and one installer for Windows
- Automatic detection of the operating system and the processor architecture
- Selection of the preset, the version, and the install directory
- Mandatory verification before the extraction of a package
- Installation in standard user directories without administrator rights
- Instructions for a search path that does not contain the install directory
- An optional update of the search path on Windows, only at the request of the user
- Release verification of the packages and the installers
- Automated quality checks on each pull request
- English text in all installer output

### Out of Scope

- Packages for Linux on ARM64 or for Windows on ARM64 in the initial release
- A package for each possible combination of functions
- GraphQL, gRPC, and WebSocket protocol support
- Publication in package managers or in system app stores
- Administrator rights or writes to system directories in a default installation
- Automatic changes to shell startup files on Linux or macOS
- Installation analytics and telemetry
- Translations of the installer output
- An uninstall command and automatic updates of an installed program
- Cryptographic signatures of the packages or the checksum manifest

## Clarifications

### Session 2026-12-31

- Q: Where are the public download files and the source code when the first release becomes public? → A: In this
  repository. A maintainer makes it public before the first release.
- Q: Must the Linux install command also work on minimal systems that have no Bash and possibly no `curl`? → A: Yes. The
  installer needs only the basic system shell and one of `curl` or `wget`. The tests include a minimal distribution.
- Q: What can the maintainer do about a public release that is broken? → A: The maintainer withdraws it. The default
  installation then uses the previous good release. Public files never change, and the correction is a new version.
- Q: When do the automated checks run? → A: The quality checks run on each pull request and on each release candidate.
  The package checks and the installer tests run only on release candidates.
- Q: The constitution requires packages for Linux, macOS, and Windows. How does this feature obey that rule? → A: The
  first release contains packages for all three operating systems.
- Q: The plan input named only Linux packages. Which platforms does the first release contain? → A: The platforms of
  this specification: Linux, macOS, and Windows.
- Q: From which address do users get the installers? → A: From the files of the latest release. The installers there
  passed release verification.
- Q: Which shell do the scripts and the documented commands use? → A: Only the POSIX shell, which is the basic system
  shell. The documented commands for Linux and macOS use `sh`, and Bash is not necessary.

## User Scenarios & Testing *(mandatory)*

The story numbers follow the user description. The priority shows the importance of each story.

### User Story 1 - Install the Default Interactive Preset With One Command (Priority: P1)

As a Linux developer, I want a single-line terminal command so that I can install the interactive workspace quickly.

**Why this priority**: Users cannot use the program easily without this function. All other stories extend it.

**Independent Test**: Use a clean Linux 64-bit x86 computer and a standard user account. Run the documented command, and
then start the program.

**Acceptance Scenarios**:

1. **Given** a Linux 64-bit x86 machine, **When** the user runs the installer with default options, **Then** it installs
   the interactive preset of the latest release.
2. **Given** a standard user account without administrator rights, **When** the installation finishes, **Then** the
   executable runs from the install directory.
3. **Given** a platform without a package, **When** the user runs the installer, **Then** it stops. A clear English
   message tells the user that the platform is not published yet.

---

### User Story 2 - Install the Headless Preset for Automation (Priority: P2)

As a test engineer, I want a headless preset option so that automation pipelines install only the runner.

**Why this priority**: The interactive preset also contains the runner. Pipelines can thus use it until this story is
complete.

**Independent Test**: Install the headless preset in a job without a terminal. Run a collection against a local mock
server.

**Acceptance Scenarios**:

1. **Given** a Linux 64-bit x86 machine, **When** the user runs the installer with the headless preset option, **Then**
   it installs the headless package.
2. **Given** an installed headless preset, **When** a pipeline runs a collection, **Then** the run works without the
   interactive components.
3. **Given** an unknown preset name, **When** the user runs the installer, **Then** it stops with a clear English error.
   The error lists the valid preset names.
4. **Given** a job without an interactive terminal, **When** the job runs the installer, **Then** the installer finishes
   without a question. Its exit status shows the result.

---

### User Story 3 - Install on macOS and Windows (Priority: P2)

As a macOS or Windows user, I want consistent single-line installers so that I can install the program with the same
pattern on each computer.

**Why this priority**: Linux users can install the program without this story. But the constitution requires packages
for all three operating systems. This story must thus be complete before the first public release.

**Independent Test**: Run each installer on a clean macOS computer and on a clean Windows computer. Then start both
presets.

**Acceptance Scenarios**:

1. **Given** a macOS or Windows machine, **When** the user runs the matching installer, **Then** it detects the correct
   operating system and processor architecture.
2. **Given** a macOS or Windows machine with an initial platform, **When** the user runs the installer, **Then** it
   verifies the package and installs the executable.
3. **Given** a Windows computer with an ARM64 processor, **When** the user runs the installer, **Then** it tells the
   user that no package is available yet. It also shows the address of the source-build instructions.
4. **Given** an installed preset on macOS or Windows, **When** the user starts the program, **Then** the operating
   system does not block it.

---

### User Story 4 - Verify Package Integrity Before Installation (Priority: P1)

As a security-conscious user, I want mandatory checksum verification so that corrupted or changed downloads never
install.

**Why this priority**: The installer puts a program on the computer of the user. An installation without verification is
not safe.

**Independent Test**: Run the installer against test releases with a valid package, a damaged package, and a damaged
checksum manifest.

**Acceptance Scenarios**:

1. **Given** a valid package and a matching checksum manifest, **When** the installer runs, **Then** the verification
   passes. The extraction starts only after that.
2. **Given** a corrupted package or a different checksum, **When** the installer runs, **Then** it stops before it
   extracts a file.
3. **Given** a checksum failure, **When** the installer stops, **Then** no partial file remains in the install
   directory. A clear English error appears.
4. **Given** a checksum manifest without an entry for the package, **When** the installer runs, **Then** it stops before
   it extracts a file.

---

### User Story 5 - Install Without Administrator Rights Under a Clear License (Priority: P2)

As a user on a managed workstation, I want user-level installation and clear MIT licensing so that I can adopt the tool
safely.

**Why this priority**: Story 1 already installs without administrator rights. This story adds the search path functions.
Its license requirements (FR-001, FR-002, and FR-041) must be complete before the first public release.

**Independent Test**: Install with a standard account, with and without the install directory in the search path.
Examine the repository and each package for the license text.

**Acceptance Scenarios**:

1. **Given** a user without administrator rights, **When** the installer runs, **Then** the installation succeeds in the
   standard user directory.
2. **Given** a search path without the install directory, **When** the installation finishes, **Then** the installer
   shows clear instructions to add it.
3. **Given** a Windows user who requests the search path update, **When** the installation finishes, **Then** the
   installer updates only the search path of that user.
4. **Given** a public package or the project repository, **When** a reviewer inspects it, **Then** the MIT license text
   is present.

---

### User Story 6 - Upgrade Cleanly and Block Broken Releases (Priority: P1)

As a maintainer, I want automated release verification so that broken installers or broken packages never reach users.

**Why this priority**: A broken public release affects all new users at the same time. The checks must exist before the
first public release.

**Independent Test**: Start release verification with a correct candidate, and then with candidates that each have one
planned defect.

**Acceptance Scenarios**:

1. **Given** an earlier installed version, **When** the user installs a newer version, **Then** the new executable
   replaces the old one.
2. **Given** a release candidate with a package check that fails, **When** release verification runs, **Then** the
   release does not become public.
3. **Given** a release candidate with an installer test that fails, **When** release verification runs, **Then** the
   release does not become public.
4. **Given** a release candidate that passes all checks, **When** the release becomes public, **Then** it contains the
   same files that the checks examined.
5. **Given** a public release that is broken, **When** a maintainer withdraws it, **Then** a default installation
   installs the previous good release.

---

### Edge Cases

Platform and options:

- **Platform without a package**: The installer stops, for example on Linux or Windows with an ARM64 processor. The
  message gives the detected platform and the address of the source-build instructions.
- **Terminal under processor emulation**: The installer detects the real processor of the computer and not the emulated
  one.
- **Wrong installer for the operating system**: The Linux and macOS installer stops in a Unix shell on Windows. Its
  message shows the command for Windows.
- **Unknown preset or option**: The installer stops before a download. It shows the valid values.
- **Unknown version**: The installer stops and shows the requested version. It also shows an example of a valid version.
- **No interactive terminal**: The installer asks no questions and gives a clear exit status.
- **Withdrawn version**: The installer installs it only when the user selects that version.
- **No good release available**: The installer stops before a download. A clear error tells the user that no release is
  available.

Downloads and verification:

- **Download fails before its end**: The installer shows a clear error and deletes its temporary files.
- **Installer address without an answer**: The shell receives no script and can report a success. The documentation
  gives a command for automation that reports this failure.
- **Checksum manifest missing or malformed**: The installer stops before the extraction and shows a clear error.
- **Package fails the verification**: The installer stops before the extraction. An existing executable does not change.
- **Installer script arrives incompletely**: The incomplete script makes no change on the computer.
- **Necessary system tool missing**: The installer stops before a download and names the missing tool.
- **Minimal Linux system**: The installer works without Bash. It uses `curl` or `wget`, and one of them is sufficient.
  If both are missing, the error names both tools.
- **User interrupts the installer**: The installer deletes its temporary files. An existing executable stays usable.

Install directory:

- **Install directory does not exist**: The installer creates it. Other users of the computer cannot write to it.
- **Path with spaces**: The installer uses the full path correctly.
- **Existing executable**: The installer replaces it and prints the installed version and preset.
- **Different preset already installed**: The installer replaces it, because both presets have the same executable name.
- **No write permission**: The installer stops with a clear permission error. It does not request administrator rights.
- **Executable in use**: The installer replaces it if the operating system permits this. If not, it shows a clear error,
  and the old executable stays usable.
- **Full disk**: The installer stops with a clear error, and an existing executable stays usable.

Search path:

- **Second request for the Windows update**: The search path contains the install directory only one time.
- **Different `apiman` first in the search path**: The installer shows a warning with the path of that executable.

## Requirements *(mandatory)*

### Functional Requirements

FR-001 to FR-040 keep the numbers of the user description. The clarifications changed the content of FR-003 and FR-038.

#### Licensing and Release Packages

- **FR-001**: The full project MUST have the MIT license. The metadata of each project component MUST name this license.
- **FR-002**: The repository root and each package MUST contain the MIT license file.
- **FR-003**: The initial release MUST contain packages of both presets for these platforms:
  - Linux on 64-bit x86
  - macOS on ARM64
  - macOS on 64-bit x86
  - Windows on 64-bit x86
- **FR-004**: The Linux executable MUST start on common distributions without the installation of more system libraries.
- **FR-005**: Each package name MUST identify the version, the preset, the operating system, and the processor
  architecture. The same name pattern and package layout MUST apply to all platforms.
- **FR-006**: Each release MUST contain only the standard presets. It MUST NOT contain a package for each combination of
  functions.
- **FR-007**: The interactive preset MUST contain the interactive workspace, the collection runner, and all stable
  protocols.
- **FR-008**: The headless preset MUST contain the collection runner and all stable protocols. It MUST NOT contain
  components of the interactive workspace.
- **FR-009**: The documentation MUST tell users how to build from source for other platforms and for other combinations
  of functions.
- **FR-010**: The executable MUST have the name `apiman` in both presets. On Windows, the file name is `apiman.exe`.
- **FR-011**: Each package MUST be one compressed file in the usual format of its operating system.
- **FR-012**: Each release MUST contain one checksum manifest with an entry for each package.

#### Installers and Detection

- **FR-013**: The project MUST supply one official installer for Linux and macOS. It MUST supply one official installer
  for Windows.
- **FR-014**: Users MUST be able to run each installer with one terminal command. Users MUST NOT need a copy of the
  repository or a manual download.
- **FR-015**: All installer output MUST be in English. This rule includes instructions, status lines, and error
  messages.
- **FR-016**: Each installer MUST detect the operating system and the processor architecture automatically.
- **FR-017**: If the release has no package for the platform, the installer MUST stop with a clear English message. The
  message MUST show the detected platform and the address of the source-build instructions.
- **FR-018**: Users MUST be able to select the preset with a command option or an environment setting.
- **FR-019**: If the user does not select a preset, the installer MUST select the interactive preset.
- **FR-020**: The installer MUST install the latest release by default. Users MUST be able to select a different
  version.
- **FR-021**: Users MUST be able to select a different install directory.

#### Integrity Verification and Safe Installation

- **FR-022**: The installer MUST download the package and the checksum manifest of the same release into a temporary
  directory.
- **FR-023**: The installer MUST compare the checksum of the package with the checksum manifest before it extracts a
  file.
- **FR-024**: The installer MUST stop immediately in each of these conditions:
  - The checksum is different.
  - The checksum manifest has no entry for the package.
  - The checksum manifest is missing or malformed.
- **FR-025**: If the verification fails, the installer MUST show a clear English error with the package name.
- **FR-026**: The installer MUST extract the package only after the verification passes.
- **FR-027**: The installer MUST put the executable into the standard user directory for programs of the operating
  system.
- **FR-028**: A default installation MUST finish without administrator rights.
- **FR-029**: The installer MUST replace an existing executable in one safe step. A failure at any time MUST leave the
  complete old executable or the complete new executable.
- **FR-030**: The installer MUST delete its temporary directories and downloaded files after each success and each
  failure.

#### Search Path

- **FR-031**: The installer MUST examine whether the search path contains the install directory.
- **FR-032**: If the search path does not contain the install directory, the installer MUST show clear instructions to
  add it.
- **FR-033**: The installer MUST NOT change shell configuration files on Linux or macOS.
- **FR-034**: The Windows installer MUST NOT change the search path by default.
- **FR-035**: The Windows installer MUST update the search path only when the user selects that option. It MUST update
  only the search path of the current user.
- **FR-036**: The Windows installer MUST NOT add a directory that the search path already contains. All other entries
  MUST stay the same.

#### Release Verification

- **FR-037**: Release verification MUST test both installers before a release becomes public.
- **FR-038**: The automated tests MUST include these cases:
  - The default installation of the interactive preset
  - The installation of the headless preset
  - An upgrade from an earlier version
  - The rejection of a package with a different checksum
  - An installation on a minimal Linux distribution without Bash and without `curl`
- **FR-039**: The release MUST NOT become public if a package build, an integrity check, or an installer test fails.
- **FR-040**: Installers and release checks MUST NOT send telemetry. Installers MUST NOT need a user account.

#### Added Requirements

These requirements are not in the user description. They make its rules complete and testable.

Packages:

- **FR-041**: Each package MUST contain the license texts and the copyright notices of the third-party components in its
  executable.
- **FR-042**: The version output of the executable MUST be the same as the version in the package name.
- **FR-043**: Release verification MUST examine each package for these items:
  - The expected files, which include the license files
  - A correct entry in the checksum manifest
  - An executable that starts and runs a collection
  - No interactive components in the headless preset

Installer behavior:

- **FR-044**: The installer MUST NOT ask questions. Command options and environment settings MUST supply all choices.
- **FR-045**: Environment settings MUST exist for the preset, the version, and the install directory. The Windows
  installer MUST also have one for the search path update.
- **FR-046**: If a command option and an environment setting have different values, the command option MUST have
  priority.
- **FR-047**: The installer MUST examine all options before it starts a download. An error about an option MUST show the
  valid values or an example.
- **FR-048**: The installer MUST give a zero exit status after a success. It MUST give a non-zero exit status after each
  failure.
- **FR-049**: After a success, the installer MUST print the version, the preset, and the full path of the executable.
- **FR-050**: The installer MUST download only through encrypted connections that verify the identity of the server.
- **FR-051**: An installer script that arrives incompletely MUST NOT change the computer of the user.
- **FR-052**: If a necessary system tool is missing, the installer MUST stop before a download. The error MUST name the
  tool.
- **FR-053**: If a different `apiman` executable comes first in the search path, the installer MUST show a warning with
  its path.
- **FR-054**: An installer that creates the install directory MUST NOT give write permission to other users.
- **FR-055**: Installers MUST accept packages for more platforms in later releases without a change to the user command.
- **FR-056**: The latest release MUST NOT be a test version. Users MUST be able to install a test version only when they
  select it.

Publication:

- **FR-057**: The public release MUST contain the same package files that release verification examined.
- **FR-058**: All packages and the checksum manifest of a release MUST become public at the same time.
- **FR-059**: The public installer MUST be a version that passed release verification.
- **FR-060**: Release verification MUST also run all quality checks of the project. The lint check, all tests, and the
  isolated feature builds MUST run on Linux, macOS, and Windows. A check that gives the same result on each operating
  system runs on only one.
- **FR-061**: Installer tests MUST run on Linux, macOS, and Windows. They MUST use the packages of the release
  candidate.
- **FR-062**: The documentation MUST show the installation command for each operating system. It MUST also show the
  installer options and the steps to remove the program.
- **FR-063**: The project repository MUST be public before the first release becomes public. The same repository MUST
  supply the source code, the installers, and the packages.
- **FR-064**: Before the repository becomes public, a maintainer MUST examine its full Git history for secrets and
  private data. The repository MUST NOT become public while the history contains such data.
- **FR-065**: The Linux and macOS installer MUST work with only the POSIX shell of the system. It MUST NOT need Bash.
  It MUST accept `curl` or `wget` as the download tool.
- **FR-066**: The documentation MUST show one installation command for `curl` and one for `wget`.
- **FR-067**: A maintainer MUST be able to withdraw a public release. The latest release MUST then be the newest release
  that is not withdrawn and is not a test version.
- **FR-068**: The files of a public release MUST NOT change. The correction of a broken release MUST have a new version.
- **FR-069**: The quality checks of the project MUST run automatically on each pull request. These checks are the format
  check, the lint check, all tests, and the isolated feature builds. A pull request MUST pass them before its merge.
- **FR-070**: The checks of a pull request MUST NOT have permission to publish a release.
- **FR-071**: The macOS and Windows executables MUST start on a standard installation of the operating system. Users
  MUST NOT need to install more system libraries.
- **FR-072**: The manual macOS and Windows tests of features 003 and 004 MUST pass before the first public release.
  These tests include the Git timeout on Windows and the manual scenarios of the interactive workspace.

### Key Entities

- **Release**: One public version of the project. It has a version, packages, and one checksum manifest.
  Its state is latest, earlier, test version, or withdrawn.
- **Package**: One compressed file. It has a preset, a platform, an executable, and the license files.
- **Preset**: A name and a fixed set of functions. The two presets have the same executable name.
- **Checksum manifest**: A list with one package name and one checksum in each entry.
- **Installer selection**: The preset, the version, the install directory, and the search path choice of one
  installation.
- **Installed program**: The executable in the install directory. Each install directory has only one.
- **Release candidate**: The files that release verification examines. It becomes a release only after all checks pass.

## Success Criteria *(mandatory)*

### Measurable Outcomes

SC-001 to SC-009 keep the numbers of the user description.

- **SC-001**: The repository and 100 percent of the public packages contain the MIT license.
- **SC-002**: Users on each initial platform can install the interactive preset with one terminal command. They do not
  need administrator rights.
- **SC-003**: Users on each initial platform can install the headless preset. The installed program contains zero
  interactive components.
- **SC-004**: On 100 percent of the tested platforms without a package, the installer stops with a clear English
  message. It changes no file in the install directory.
- **SC-005**: Automated tests show that the installer rejects 100 percent of the corrupted or different packages before
  the extraction.
- **SC-006**: Zero temporary files remain after each successful and each failed installation in the tests.
- **SC-007**: Default installations make zero changes to the search path settings and to the shell configuration files.
- **SC-008**: 100 percent of the public releases passed the build, integrity, and installer checks before publication.
- **SC-009**: 100 percent of the installer output lines are in English.
- **SC-010**: A default installation finishes in less than 60 seconds with a 10 Mbit/s connection.
- **SC-011**: Both Linux packages start and run a collection on at least four common distributions. The tests install no
  more system libraries. At least one of these distributions is a minimal distribution without Bash and without `curl`.
- **SC-012**: Release verification blocks 100 percent of the test candidates that have a planned defect.
- **SC-013**: In 100 percent of the failed upgrade tests, the earlier version continues to start.
- **SC-014**: The initial release contains eight packages, one for each preset on each initial platform.

## Assumptions

License:

- The copyright holder is the author of the project, as the Git history names this person. The copyright year is 2026.
- The licenses of all third-party components permit distribution in an MIT project. The plan must verify this.

Publication:

- The repository is private at this time. A maintainer makes it public before the first release (FR-063). The
  single-line command cannot work for users before that step.
- A maintainer starts each release with an explicit action. After that, the checks and the publication are automatic.
- The project has no automated remote checks at this time. This feature adds them for pull requests and for releases.
- The project keeps the installers and the packages on its present code hosting service.

Security:

- The checksum manifest comes from the same source as the package. It finds damaged files and changed files. It does not
  protect users if an attacker controls that source.
- The packages have no signature of a registered publisher. macOS and Windows can block a package that a user downloads
  with a browser. The plan must verify that the installers do not cause such a block.

Installation:

- Users have an internet connection. The installers use the proxy settings that the system tools support.
- The installer puts only the executable into the install directory. The license files stay in the package.
- One install directory has one preset at a time. A second installation replaces the first one.
- Users can also install an earlier version. The installer replaces a newer executable in that case.
- The constitution defines the standard install directories, the package formats, and the manifest name.
- Git functions still need the `git` program on the computer of the user. The installer does not install it.

Scope:

- HTTP is the only stable protocol at this time. Both presets thus contain only the HTTP protocol.
- The optional third preset of the constitution has the same functions as the headless preset now. The release omits it.
- Section XII of the constitution requires packages for Linux, macOS, and Windows. It does not name the processor
  architectures. This feature selects the four initial platforms.
- Section XII names the POSIX shell as the language of `scripts/install.sh` since version 1.0.1 of the constitution.

Dependencies on the existing features:

- Feature 003 supplies the headless build, and feature 004 supplies the interactive build. This feature does not change
  their behavior. It can correct defects that the macOS and Windows tests find.
- No earlier test ran the program on macOS or Windows. The corrections for these systems can increase the work of this
  feature.
