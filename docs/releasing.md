# Release Guide for Maintainers

A tag publishes a release. The workflow [release.yml](../.github/workflows/release.yml) builds the packages, tests
them, and publishes them only if all checks pass. The files of a public release never change.

## Before the first release

Do these steps one time, in this sequence:

1. Examine the full Git history for secrets and private data. Use a scanner, and also read the history:

   ```bash
   gitleaks git .
   git log --all --format='%an <%ae>' | sort -u
   git log --all --stat
   ```

   If the history contains a secret, revoke the secret first. Then remove it from the history, and examine the
   history again. Do not continue before the result is clean.
2. Make the repository public: **Settings > General > Danger Zone > Change visibility**.
3. Apply these settings:

   | Setting | Value |
   |---------|-------|
   | **General > Releases > Enable release immutability** | On |
   | **Rules > Rulesets**, a branch rule for `main` | Require a pull request and the status check `required`. Block force pushes. |
   | **Rules > Rulesets**, a tag rule for `v*` | Restrict updates and deletions |
   | **Actions > General > Workflow permissions** | Read repository contents |
   | **Actions > General > Fork pull request workflows** | Require approval for outside contributors |

4. Do the manual tests of features 003 and 004 on macOS and Windows with the packages of a dry run.

## Make a release

1. Set `version` in `[workspace.package]` of `Cargo.toml`. Run `cargo check`, so that `Cargo.lock` gets the new
   version. Merge the change through a pull request.
2. Make a dry run, and wait for its success. The job `preview` shows the 11 files:

   ```bash
   gh workflow run release.yml --ref main
   gh run watch
   ```

3. Push the tag. The tag must be `v` and the version of `Cargo.toml`:

   ```bash
   git switch main && git pull
   git tag -a v0.1.0 -m "apiman 0.1.0"
   git push origin v0.1.0
   ```

4. Wait for the end of the workflow. The last job, `verify-public`, runs the public installation commands on each
   operating system.

If a job before `publish` fails, no user sees a file. Correct the cause. If the correction changes the code, use a new
version. If the cause was only the runner, start the failed jobs again. The job `publish` deletes the draft of a failed
run first.

## Make a test version

Use a version with a test part, for example `0.2.0-rc.1`. The workflow publishes it as a pre-release. The latest release
stays the same, so only users who select the version get it:

```bash
curl -fsSL https://github.com/jefersonmombach/tui-apiman/releases/download/v0.2.0-rc.1/install.sh |
  sh -s -- --version 0.2.0-rc.1
```

## Withdraw a release

Withdraw a release if it damages data, does not start, or has a security defect. Also withdraw it if the job
`verify-public` fails and the cause is not the network or the runner.

1. Find the newest release that is good and is not a test version. In this example, it is `v0.1.0`, and the bad release
   is `v0.1.1`.
2. Make the good release the latest one, and mark the bad release:

   ```bash
   gh release edit v0.1.0 --latest
   gh release edit v0.1.1 --prerelease --notes "Withdrawn: <reason>. Use 0.1.0 or a newer version."
   ```

3. Confirm the result. The first command must show `v0.1.0`:

   ```bash
   gh release view --json tagName --jq .tagName
   curl -fsSL https://github.com/jefersonmombach/tui-apiman/releases/latest/download/SHA256SUMS
   ```

Do not delete the release or its tag. A user who selects the version still gets the same files.

If the first release is bad, there is no good earlier release. The mark is then sufficient: the installers show that no
release is available.

## Correct a release

The files of a public release cannot change. Correct the code, increase the version, and make a new release. The new
release becomes the latest one.
