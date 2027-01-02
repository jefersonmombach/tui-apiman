//! The state of a file that can contain secrets (feature 007, R5).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use super::{GitClient, GitError, words};
use crate::error::CoreError;

/// What Git does with a file that contains secrets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretFileState {
    /// The file is not in a repository.
    NoRepository,
    /// Git ignores the file, and the file is not in the index.
    Ignored,
    /// The file is in the index, so each change of it is visible to Git.
    Tracked,
    /// The next `git add` can add the file.
    NotIgnored,
    /// Git is not available, or it gave an error. The file can be tracked.
    Unknown,
}

/// The state of one file that can contain secrets. It resolves links first, because Git does not
/// accept a path behind a link. The file can be missing. It does not change the repository.
pub fn secret_file_state(path: &Path) -> SecretFileState {
    state(path).unwrap_or(SecretFileState::Unknown)
}

fn state(path: &Path) -> Result<SecretFileState, CoreError> {
    let (directory, name) = real_file(path)?;
    let client = GitClient::new(&directory);
    match client.repository() {
        Ok(_) => {}
        // Git also gives this error for a damaged repository.
        Err(CoreError::Git(GitError::NotARepository { .. } | GitError::ProgramNotFound))
            if !in_repository(&directory) =>
        {
            return Ok(SecretFileState::NoRepository);
        }
        Err(error) => return Err(error),
    }
    // `check-ignore` reports a tracked file as ignored if a pattern matches it, so the index
    // comes first.
    let mut args = words(&["--literal-pathspecs", "ls-files", "-z", "--"]);
    args.push(name.clone());
    if !client
        .checked(&directory, "ls-files", args, &[])?
        .is_empty()
    {
        return Ok(SecretFileState::Tracked);
    }
    // This command does not accept literal pathspecs, and `./` hides the magic of a name.
    let mut args = words(&["check-ignore", "--quiet", "--"]);
    let mut literal = OsString::from("./");
    literal.push(name);
    args.push(literal);
    let finished = client.run(&directory, "check-ignore", args, &[])?;
    Ok(match finished.code {
        Some(0) => SecretFileState::Ignored,
        Some(1) => SecretFileState::NotIgnored,
        _ => SecretFileState::Unknown,
    })
}

/// The directory and the name of the real file. A missing file uses its parent directory.
fn real_file(path: &Path) -> Result<(PathBuf, OsString), CoreError> {
    let io_error = |error| CoreError::io(path, &error);
    let missing = || CoreError::NotFound {
        path: path.to_path_buf(),
    };
    let real = if fs::symlink_metadata(path).is_ok() {
        fs::canonicalize(path).map_err(io_error)?
    } else {
        let parent = path.parent().ok_or_else(missing)?;
        let name = path.file_name().ok_or_else(missing)?;
        fs::canonicalize(parent).map_err(io_error)?.join(name)
    };
    let name = real.file_name().ok_or_else(missing)?.to_owned();
    let directory = real.parent().ok_or_else(missing)?.to_path_buf();
    Ok((directory, name))
}

/// True if a parent directory looks like a repository.
fn in_repository(directory: &Path) -> bool {
    directory
        .ancestors()
        .any(|parent| fs::symlink_metadata(parent.join(".git")).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_uses_its_parent_directory() {
        let directory = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(directory.path()).unwrap();
        let (parent, name) = real_file(&directory.path().join(".env.dev")).unwrap();
        assert_eq!((parent, name), (root, ".env.dev".into()));
        let missing = directory.path().join("none/.env");
        assert_eq!(secret_file_state(&missing), SecretFileState::Unknown);
    }

    #[test]
    fn a_damaged_repository_has_an_unknown_state() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join(".git"), "gitdir: /not/here\n").unwrap();
        let file = directory.path().join(".env");
        assert_eq!(secret_file_state(&file), SecretFileState::Unknown);
    }
}
