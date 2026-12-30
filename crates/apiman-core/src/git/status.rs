//! The status of a repository, parsed from `git status --porcelain=v1 -z`.

use std::path::PathBuf;

/// The state of a repository. All paths start at the repository root (FR-100).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitStatus {
    /// The branch name. `None` for a detached `HEAD`. Before the first commit, it has a name.
    pub branch: Option<String>,
    /// The changes of the index.
    pub staged: Vec<GitChange>,
    /// The changes of the working tree.
    pub unstaged: Vec<GitChange>,
    /// The files that Git does not track.
    pub untracked: Vec<PathBuf>,
    /// The files with a merge conflict.
    pub conflicted: Vec<PathBuf>,
}

/// One change of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitChange {
    /// The new path. For a renamed file, this is the path after the rename.
    pub path: PathBuf,
    pub kind: ChangeKind,
    /// The old path. Only a renamed or copied file has one.
    pub original_path: Option<PathBuf>,
}

/// The kind of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
}

/// Parses the output of `git status --porcelain=v1 -z --branch`. The output has no known form
/// when it is damaged, and then the result is `None`.
pub(super) fn parse(bytes: &[u8]) -> Option<GitStatus> {
    let mut records = bytes
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty());
    let header = records.next()?.strip_prefix(b"## ")?;
    let mut status = GitStatus {
        branch: branch_of(header),
        ..GitStatus::default()
    };
    while let Some(record) = records.next() {
        if record.len() < 4 || record[2] != b' ' {
            return None;
        }
        let (index, worktree) = (record[0], record[1]);
        let path = path_from_bytes(&record[3..]);
        if (index, worktree) == (b'?', b'?') {
            status.untracked.push(path);
        } else if is_conflict(index, worktree) {
            status.conflicted.push(path);
        } else {
            // A rename or a copy has the new path first and the old path in the next record.
            let original_path = if matches!(index, b'R' | b'C') {
                Some(path_from_bytes(records.next()?))
            } else {
                None
            };
            if index != b' ' {
                status.staged.push(GitChange {
                    path: path.clone(),
                    kind: kind_of(index)?,
                    original_path: original_path.clone(),
                });
            }
            if worktree != b' ' {
                status.unstaged.push(GitChange {
                    path,
                    kind: kind_of(worktree)?,
                    original_path: None,
                });
            }
        }
    }
    Some(status)
}

/// The branch name in the header. `None` means a detached `HEAD`.
fn branch_of(header: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(header);
    if text.starts_with("HEAD (no branch)") {
        return None;
    }
    let name = match text.strip_prefix("No commits yet on ") {
        Some(name) => name,
        None => {
            let end = text
                .find("...")
                .or_else(|| text.find(' '))
                .unwrap_or(text.len());
            &text[..end]
        }
    };
    Some(name.to_owned())
}

/// The status codes of a merge conflict: `DD`, `AU`, `UD`, `UA`, `DU`, `AA`, and `UU`.
fn is_conflict(index: u8, worktree: u8) -> bool {
    matches!(
        (index, worktree),
        (b'D', b'D') | (b'A', b'A') | (b'U', _) | (_, b'U')
    )
}

/// The kind of a status letter.
fn kind_of(letter: u8) -> Option<ChangeKind> {
    match letter {
        b'A' => Some(ChangeKind::Added),
        b'M' => Some(ChangeKind::Modified),
        b'D' => Some(ChangeKind::Deleted),
        b'R' => Some(ChangeKind::Renamed),
        b'C' => Some(ChangeKind::Copied),
        b'T' => Some(ChangeKind::TypeChanged),
        _ => None,
    }
}

/// A path from Git output. On Unix, the bytes are kept exactly.
pub(super) fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> GitStatus {
        parse(text.as_bytes()).expect("valid status")
    }

    #[test]
    fn reads_the_branch_and_each_kind_of_change() {
        let status = parsed(
            "## main...origin/main [ahead 1]\0M  staged.yml\0 M dirty.yml\0?? new.yml\0A  added.yml\0 D gone.yml\0",
        );
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.staged[0].kind, ChangeKind::Modified);
        assert_eq!(status.staged[1].path, PathBuf::from("added.yml"));
        assert_eq!(status.staged[1].kind, ChangeKind::Added);
        assert_eq!(status.unstaged[0].kind, ChangeKind::Modified);
        assert_eq!(status.unstaged[1].kind, ChangeKind::Deleted);
        assert_eq!(status.untracked, vec![PathBuf::from("new.yml")]);
    }

    #[test]
    fn the_new_path_of_a_rename_comes_before_the_old_path() {
        let status = parsed("## main\0R  new name.yml\0old name.yml\0");
        let change = &status.staged[0];
        assert_eq!(change.kind, ChangeKind::Renamed);
        assert_eq!(change.path, PathBuf::from("new name.yml"));
        assert_eq!(change.original_path, Some(PathBuf::from("old name.yml")));
    }

    #[test]
    fn a_file_with_a_staged_and_an_unstaged_change_is_in_both_lists() {
        let status = parsed("## main\0MM both.yml\0");
        assert_eq!(status.staged.len(), 1);
        assert_eq!(status.unstaged.len(), 1);
    }

    #[test]
    fn conflict_codes_are_only_conflicts() {
        let status = parsed(
            "## main\0UU a.yml\0AA b.yml\0DD c.yml\0AU d.yml\0UD e.yml\0UA f.yml\0DU g.yml\0",
        );
        assert_eq!(status.conflicted.len(), 7);
        assert!(status.staged.is_empty());
        assert!(status.unstaged.is_empty());
    }

    #[test]
    fn a_detached_head_and_an_empty_repository_have_their_branch() {
        assert_eq!(parsed("## HEAD (no branch)\0").branch, None);
        assert_eq!(
            parsed("## No commits yet on main\0").branch.as_deref(),
            Some("main")
        );
    }

    #[test]
    fn damaged_output_is_not_parsed() {
        assert!(parse(b"M  a.yml\0").is_none(), "no header");
        assert!(
            parse(b"## main\0M a.yml\0").is_none(),
            "no separator after the code"
        );
        assert!(
            parse(b"## main\0R  new.yml\0").is_none(),
            "a rename without its old path"
        );
        assert!(
            parse(b"## main\0!  ignored.yml\0").is_none(),
            "unknown letter"
        );
    }

    #[test]
    fn a_path_with_spaces_and_quotes_is_kept_as_is() {
        let status = parsed("## main\0?? a \"b\" [c].yml\0");
        assert_eq!(status.untracked, vec![PathBuf::from("a \"b\" [c].yml")]);
    }
}
