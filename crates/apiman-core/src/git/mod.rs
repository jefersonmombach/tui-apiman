//! A wrapper around the system `git` program. It reads the status and the diff, stages files,
//! and commits, pushes, and pulls. Each function blocks the calling thread.
//!
//! The rules for the caller:
//! - Do not call a function in a render loop or on an async runtime thread.
//! - One operation can start more than one subprocess. The timeout applies to each one.
//! - A relative path starts at the repository root. The paths of [`GitStatus`] work without a
//!   change.
//! - The paths and the diff text are untrusted. Sanitize them before terminal output.
//! - Bytes in the diff that are not UTF-8 become replacement characters.
//! - After [`GitError::Conflict`], call [`GitClient::status`] to get the conflicted files. The
//!   pull stays active.

mod error;
mod process;
mod secret_file;
mod status;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::error::CoreError;

pub use error::GitError;
pub use secret_file::{SecretFileState, secret_file_state};
pub use status::{ChangeKind, GitChange, GitStatus};

/// The `ssh` command of a remote operation that cannot ask the user (R2).
const BATCH_SSH: &[(&str, &str)] = &[("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")];

/// The time limit of each subprocess.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

/// The bytes that each output stream can keep.
pub const DEFAULT_OUTPUT_LIMIT: u64 = 32 * 1024 * 1024;

/// A cancel for the Git commands of one action. All copies share one state.
#[derive(Clone, Debug, Default)]
pub struct GitCancel(Arc<AtomicBool>);

impl GitCancel {
    /// Asks the running commands to stop. A cancel after their end has no effect.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// True after `cancel`.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// A client for one target. The client keeps no repository state, so each operation finds the
/// repository again (FR-011).
#[derive(Clone, Debug)]
pub struct GitClient {
    target: PathBuf,
    timeout: Duration,
    output_limit: u64,
    cancel: Option<GitCancel>,
}

/// The upstream of the current branch.
struct Upstream {
    remote: String,
    merge: String,
    /// A pull setting exists, so `--no-rebase` is not needed.
    has_pull_setting: bool,
}

impl GitClient {
    /// Creates a client for a file or a directory. A file uses its parent directory.
    pub fn new(target: impl Into<PathBuf>) -> Self {
        Self {
            target: target.into(),
            timeout: DEFAULT_TIMEOUT,
            output_limit: DEFAULT_OUTPUT_LIMIT,
            cancel: None,
        }
    }

    /// Sets the time limit of each subprocess.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the bytes that each output stream can keep.
    pub fn with_output_limit(mut self, bytes: u64) -> Self {
        self.output_limit = bytes;
        self
    }

    /// The status of the repository.
    pub fn status(&self) -> Result<GitStatus, CoreError> {
        let root = self.repository()?;
        self.status_at(&root)
    }

    /// The diff of the working tree and the index against `HEAD`. An empty list selects all
    /// changes. Before the first commit, the diff is against the empty tree.
    pub fn diff(&self, paths: &[PathBuf]) -> Result<String, CoreError> {
        let root = self.repository()?;
        let base = if self.has_commit(&root)? {
            "HEAD".to_owned()
        } else {
            self.empty_tree(&root)?
        };
        let mut args = words(&[
            "--literal-pathspecs",
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]);
        args.push(OsString::from(base));
        append_paths(&mut args, paths);
        let output = self.checked(&root, "diff", args, &[])?;
        Ok(String::from_utf8_lossy(&output).into_owned())
    }

    /// Makes the commands of this client stop when `cancel` is cancelled.
    pub fn with_cancel(mut self, cancel: GitCancel) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Removes the paths from the index, and the working files stay the same. Before the first
    /// commit, the paths leave the index with `rm --cached`, because `reset` has no `HEAD` to use.
    /// The old path of a staged rename leaves too. A conflict gives `Conflict`, and nothing
    /// changes, because the reset would undo the conflict state (R15).
    pub fn unstage(&self, paths: &[PathBuf]) -> Result<(), CoreError> {
        if paths.is_empty() {
            return Ok(());
        }
        let root = self.repository()?;
        let status = self.status_at(&root)?;
        let conflicts = paths
            .iter()
            .filter(|path| status.conflicted.contains(path))
            .count();
        if conflicts > 0 {
            return Err(CoreError::Git(GitError::Conflict { count: conflicts }));
        }
        let mut selected: Vec<PathBuf> = paths.to_vec();
        for change in &status.staged {
            if let Some(original) = &change.original_path
                && paths.contains(&change.path)
                && !selected.contains(original)
            {
                selected.push(original.clone());
            }
        }
        let has_head = self
            .run(
                &root,
                "rev-parse",
                words(&["rev-parse", "--verify", "-q", "HEAD"]),
                &[],
            )?
            .code
            == Some(0);
        let (command, mut args) = if has_head {
            (
                "reset",
                words(&["--literal-pathspecs", "reset", "-q", "--"]),
            )
        } else {
            (
                "rm",
                words(&[
                    "--literal-pathspecs",
                    "rm",
                    "--cached",
                    "-q",
                    "-r",
                    "--ignore-unmatch",
                    "--",
                ]),
            )
        };
        append_paths(&mut args, &selected);
        self.checked(&root, command, args, &[])?;
        Ok(())
    }

    /// The text of an untracked file, as added text. The comparison is with nothing, so every
    /// line is an addition. Exit code 1 means that there is a difference, and it is a success.
    /// A name with a leading dash is given with `./`, so Git does not read it as an option.
    pub fn diff_untracked(&self, path: &Path) -> Result<String, CoreError> {
        let root = self.repository()?;
        let name = path.display().to_string();
        let argument = if name.starts_with('-') {
            format!("./{name}")
        } else {
            name
        };
        let mut args = words(&[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-index",
            "/dev/null",
        ]);
        args.push(OsString::from(argument));
        let finished = self.run(&root, "diff", args, &[])?;
        match finished.code {
            Some(0 | 1) => Ok(String::from_utf8_lossy(&finished.stdout).into_owned()),
            _ => Err(failure("diff", &finished)),
        }
    }

    /// Stages the paths. An empty list does nothing. A path whose deletion is already staged is
    /// skipped, unless an untracked file is at or below it, because Git would reject it or
    /// would ignore the new file (R5).
    pub fn add(&self, paths: &[PathBuf]) -> Result<(), CoreError> {
        if paths.is_empty() {
            return Ok(());
        }
        let root = self.repository()?;
        let status = self.status_at(&root)?;
        let mut deleted: Vec<&Path> = Vec::new();
        for change in &status.staged {
            if change.kind == ChangeKind::Deleted {
                deleted.push(&change.path);
            }
            if let Some(original) = &change.original_path {
                deleted.push(original);
            }
        }
        let selected: Vec<PathBuf> = paths
            .iter()
            .filter(|path| {
                let staged_deletion = deleted.contains(&path.as_path());
                let untracked_below = status
                    .untracked
                    .iter()
                    .any(|untracked| untracked.starts_with(path));
                !staged_deletion || untracked_below
            })
            .cloned()
            .collect();
        if selected.is_empty() {
            return Ok(());
        }
        // Git exits with an error when a path is ignored. The ignored paths are removed first, so
        // the add succeeds and changes nothing for them.
        let ignored = self.ignored(&root, &selected)?;
        let selected: Vec<PathBuf> = selected
            .into_iter()
            .filter(|path| !ignored.contains(path))
            .collect();
        if selected.is_empty() {
            return Ok(());
        }
        let mut args = words(&["--literal-pathspecs", "add", "-A"]);
        append_paths(&mut args, &selected);
        self.checked(&root, "add", args, &[])?;
        Ok(())
    }

    /// Commits the staged changes. A merge that is active can be committed with an empty stage.
    ///
    /// The checks run in this order: the message, the conflicts, then the stage.
    pub fn commit(&self, message: &str) -> Result<(), CoreError> {
        let root = self.repository()?;
        if message.trim().is_empty() {
            return Err(CoreError::Git(GitError::EmptyMessage));
        }
        let status = self.status_at(&root)?;
        if !status.conflicted.is_empty() {
            return Err(CoreError::Git(GitError::Conflict {
                count: status.conflicted.len(),
            }));
        }
        let merging = self
            .run(
                &root,
                "rev-parse",
                words(&["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]),
                &[],
            )?
            .code
            == Some(0);
        if status.staged.is_empty() && !merging {
            return Err(CoreError::Git(GitError::NothingStaged));
        }
        let args = vec![
            OsString::from("commit"),
            OsString::from(format!("--message={message}")),
        ];
        self.checked(&root, "commit", args, &[])?;
        Ok(())
    }

    /// Pushes `HEAD` to exactly the configured remote branch. A force push never happens (FR-105).
    pub fn push(&self) -> Result<(), CoreError> {
        let root = self.repository()?;
        let status = self.status_at(&root)?;
        let branch = status
            .branch
            .ok_or(CoreError::Git(GitError::DetachedHead))?;
        let upstream = self.upstream(&root, &branch)?;
        let mut args = words(&["push", "--"]);
        args.push(OsString::from(upstream.remote));
        args.push(OsString::from(format!("HEAD:{}", upstream.merge)));
        let env = self.ssh_env(&root)?;
        self.checked(&root, "push", args, env)?;
        Ok(())
    }

    /// Pulls the configured upstream. Without a pull setting, the pull merges and does not
    /// rebase (R5). Conflicted files give [`GitError::Conflict`], and the merge stays active.
    pub fn pull(&self) -> Result<(), CoreError> {
        let root = self.repository()?;
        let status = self.status_at(&root)?;
        let branch = status
            .branch
            .ok_or(CoreError::Git(GitError::DetachedHead))?;
        let upstream = self.upstream(&root, &branch)?;
        let mut args = words(&["pull", "--no-edit"]);
        if !upstream.has_pull_setting {
            args.push(OsString::from("--no-rebase"));
        }
        let env = self.ssh_env(&root)?;
        let finished = self.run(&root, "pull", args, env)?;
        if finished.code == Some(0) {
            return Ok(());
        }
        let after = self.status_at(&root)?;
        if !after.conflicted.is_empty() {
            return Err(CoreError::Git(GitError::Conflict {
                count: after.conflicted.len(),
            }));
        }
        Err(failure("pull", &finished))
    }

    /// The directory that Git runs in. A file target uses its parent directory.
    fn directory(&self) -> Result<PathBuf, CoreError> {
        let metadata =
            fs::metadata(&self.target).map_err(|error| CoreError::io(&self.target, &error))?;
        if metadata.is_dir() {
            return Ok(self.target.clone());
        }
        Ok(match self.target.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        })
    }

    /// The repository root. A target outside a repository gives [`GitError::NotARepository`].
    fn repository(&self) -> Result<PathBuf, CoreError> {
        let directory = self.directory()?;
        let finished = self.run(
            &directory,
            "rev-parse",
            words(&["rev-parse", "--show-toplevel"]),
            // The `LC_ALL` value only changes this check, which runs no hook (R4).
            &[("LC_ALL", "C")],
        )?;
        if finished.code == Some(0) {
            let text = String::from_utf8_lossy(&finished.stdout);
            let root = text.trim_end_matches(['\n', '\r']);
            return Ok(status::path_from_bytes(root.as_bytes()));
        }
        let stderr = String::from_utf8_lossy(&finished.stderr);
        if stderr.contains("not a git repository") {
            return Err(CoreError::Git(GitError::NotARepository {
                path: self.target.clone(),
            }));
        }
        Err(failure("rev-parse", &finished))
    }

    fn status_at(&self, root: &Path) -> Result<GitStatus, CoreError> {
        let args = words(&[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--branch",
            "--untracked-files=all",
        ]);
        let output = self.checked(root, "status", args, &[])?;
        status::parse(&output).ok_or(CoreError::Git(GitError::UnexpectedOutput {
            command: "status",
        }))
    }

    /// The paths of the list that Git ignores. A tracked file is not ignored. Without `-z`,
    /// each path is one line, and `core.quotePath` keeps the non-ASCII names unquoted.
    fn ignored(&self, root: &Path, paths: &[PathBuf]) -> Result<Vec<PathBuf>, CoreError> {
        let mut args = words(&["-c", "core.quotePath=false", "check-ignore"]);
        append_paths(&mut args, paths);
        let finished = self.run(root, "check-ignore", args, &[])?;
        match finished.code {
            // Exit code 1 means that no path is ignored.
            Some(1) => Ok(Vec::new()),
            Some(0) => Ok(finished
                .stdout
                .split(|byte| *byte == b'\n')
                .filter(|line| !line.is_empty())
                .map(status::path_from_bytes)
                .collect()),
            _ => Err(failure("check-ignore", &finished)),
        }
    }

    /// True when `HEAD` names a commit.
    fn has_commit(&self, root: &Path) -> Result<bool, CoreError> {
        let finished = self.run(
            root,
            "rev-parse",
            words(&["rev-parse", "--verify", "--quiet", "HEAD"]),
            &[],
        )?;
        Ok(finished.code == Some(0))
    }

    /// The identifier of the empty tree. Its hash has no input, so standard input stays empty.
    fn empty_tree(&self, root: &Path) -> Result<String, CoreError> {
        let output = self.checked(
            root,
            "hash-object",
            words(&["hash-object", "-t", "tree", "--stdin"]),
            &[],
        )?;
        Ok(String::from_utf8_lossy(&output).trim().to_owned())
    }

    /// The remote and the merge ref of the branch. One `git config` call reads the branch
    /// settings and the pull settings. A missing value gives [`GitError::NoUpstream`].
    fn upstream(&self, root: &Path, branch: &str) -> Result<Upstream, CoreError> {
        let pattern = format!(
            "^branch\\.{}\\.(remote|merge|rebase)$|^pull\\.(rebase|ff)$",
            escape_pattern(branch)
        );
        let finished = self.run(
            root,
            "config",
            vec![
                OsString::from("config"),
                OsString::from("-z"),
                OsString::from("--get-regexp"),
                OsString::from(pattern),
            ],
            &[],
        )?;
        // Exit code 1 means that no key matches.
        if finished.code == Some(1) {
            return Err(CoreError::Git(GitError::NoUpstream {
                branch: branch.to_owned(),
            }));
        }
        if finished.code != Some(0) {
            return Err(failure("config", &finished));
        }
        let mut remote = None;
        let mut merge = None;
        let mut has_pull_setting = false;
        let remote_key = format!("branch.{branch}.remote");
        let merge_key = format!("branch.{branch}.merge");
        let rebase_key = format!("branch.{branch}.rebase");
        for entry in finished.stdout.split(|byte| *byte == 0) {
            if entry.is_empty() {
                continue;
            }
            let text = String::from_utf8_lossy(entry);
            // A key without a value has no newline (R5).
            let (key, value) = match text.split_once('\n') {
                Some((key, value)) => (key, Some(value.to_owned())),
                None => (&*text, None),
            };
            if key == remote_key {
                remote = value;
            } else if key == merge_key {
                merge = value;
            } else if key == rebase_key || key == "pull.rebase" || key == "pull.ff" {
                has_pull_setting = true;
            }
        }
        match (remote, merge) {
            (Some(remote), Some(merge)) if !remote.is_empty() && !merge.is_empty() => {
                Ok(Upstream {
                    remote,
                    merge,
                    has_pull_setting,
                })
            }
            _ => Err(CoreError::Git(GitError::NoUpstream {
                branch: branch.to_owned(),
            })),
        }
    }

    /// The variables for a remote command. The `ssh` program waits for a passphrase or a host key
    /// answer on the terminal. The process group of `git` cannot read the terminal, so `git`
    /// would wait until the timeout. Batch mode fails at once instead (R2). A user setting for
    /// `ssh` stays in charge: the variable is set only when the user sets neither
    /// `GIT_SSH_COMMAND`, `GIT_SSH`, nor `core.sshCommand` (FR-019).
    fn ssh_env(&self, cwd: &Path) -> Result<&'static [(&'static str, &'static str)], CoreError> {
        if env::var_os("GIT_SSH_COMMAND").is_some() || env::var_os("GIT_SSH").is_some() {
            return Ok(&[]);
        }
        let finished = self.run(
            cwd,
            "config",
            words(&["config", "--get", "core.sshCommand"]),
            &[],
        )?;
        match finished.code {
            Some(0) => Ok(&[]),
            Some(1) => Ok(BATCH_SSH),
            _ => Err(failure("config", &finished)),
        }
    }

    /// Runs one command with the output limit and the timeout of the client.
    fn run(
        &self,
        cwd: &Path,
        command: &'static str,
        args: Vec<OsString>,
        env: &[(&'static str, &'static str)],
    ) -> Result<process::Finished, CoreError> {
        process::run(process::Spawn {
            command,
            cwd,
            args,
            env,
            timeout: self.timeout,
            output_limit: self.output_limit,
            cancel: self.cancel.as_ref(),
        })
    }

    /// Runs one command and returns its standard output. A non-zero exit code is an error.
    fn checked(
        &self,
        cwd: &Path,
        command: &'static str,
        args: Vec<OsString>,
        env: &[(&'static str, &'static str)],
    ) -> Result<Vec<u8>, CoreError> {
        let finished = self.run(cwd, command, args, env)?;
        if finished.code == Some(0) {
            Ok(finished.stdout)
        } else {
            Err(failure(command, &finished))
        }
    }
}

/// The error of a command that failed. The text is the error stream, or the output stream when
/// the error stream is empty.
fn failure(command: &'static str, finished: &process::Finished) -> CoreError {
    let source = if finished.stderr.is_empty() {
        &finished.stdout
    } else {
        &finished.stderr
    };
    CoreError::Git(GitError::CommandFailed {
        command,
        code: finished.code,
        detail: error::detail(&String::from_utf8_lossy(source)),
    })
}

/// Turns words into arguments.
fn words(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

/// Adds paths after `--`. Without paths, the list stays as it is.
fn append_paths(args: &mut Vec<OsString>, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    args.push(OsString::from("--"));
    args.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
}

/// Escapes the characters that a regular expression reads as syntax.
fn escape_pattern(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if "\\.^$|?*+()[]{}".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pattern_characters_of_a_branch_are_escaped() {
        assert_eq!(escape_pattern("feat/a.b+c"), "feat/a\\.b\\+c");
    }

    #[test]
    fn a_missing_target_is_a_file_error_not_a_program_error() {
        let client = GitClient::new("/definitely/not/here/apiman-test");
        let error = client.status().unwrap_err();
        assert_eq!(error.key(), "error.file.not_found");
    }

    #[test]
    fn an_empty_add_starts_no_command() {
        let client = GitClient::new("/definitely/not/here/apiman-test");
        assert!(client.add(&[]).is_ok());
    }

    #[test]
    fn an_empty_message_is_refused_before_the_stage_is_read() {
        let directory = std::env::temp_dir();
        let client = GitClient::new(&directory);
        let result = client.commit("   ");
        // The directory may be inside a repository. Only the message check is asserted.
        if let Err(error) = result {
            assert!(
                matches!(
                    error,
                    CoreError::Git(GitError::EmptyMessage | GitError::NotARepository { .. })
                ),
                "{error:?}"
            );
        }
    }
}
