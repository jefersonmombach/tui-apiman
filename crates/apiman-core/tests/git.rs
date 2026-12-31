//! Tests of the Git wrapper with real repositories and local bare remotes (SC-005, SC-016).
//! Each test runs in a child process with its own Git configuration (R15).

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use apiman_core::error::CoreError;
use apiman_core::git::{ChangeKind, GitClient, GitError};
use support::{commit, git, isolated, isolated_with, repo, write};

/// The Git error of a failed call. Any other error fails the test.
fn git_error(result: Result<impl std::fmt::Debug, CoreError>) -> GitError {
    match result {
        Err(CoreError::Git(error)) => error,
        other => panic!("expected a Git error, got {other:?}"),
    }
}

fn paths(list: &[PathBuf]) -> Vec<String> {
    list.iter().map(|path| path.display().to_string()).collect()
}

/// A repository with one commit, and a bare remote that has the same commit.
fn with_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare"]);
    let local = repo();
    commit(local.path(), "a.yml", "one\n", "first");
    git(
        local.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    git(local.path(), &["push", "-q", "-u", "origin", "main"]);
    (local, remote)
}

#[test]
fn status_lists_each_kind_of_change() {
    isolated("status_lists_each_kind_of_change", || {
        let dir = repo();
        let root = dir.path();
        commit(root, "tracked.yml", "one\n", "first");
        commit(root, "moved.yml", "two\n", "second");
        commit(root, "gone.yml", "three\n", "third");
        commit(root, "clash.yml", "base\n", "fourth");
        // The merge comes first, while the tree is clean.
        git(root, &["checkout", "-q", "-b", "other"]);
        commit(root, "clash.yml", "other side\n", "other");
        git(root, &["checkout", "-q", "main"]);
        commit(root, "clash.yml", "main side\n", "main");
        let _ = std::process::Command::new("git")
            .args(["merge", "-q", "other"])
            .current_dir(root)
            .output();
        write(root, "tracked.yml", "changed\n");
        git(root, &["add", "tracked.yml"]);
        write(root, "tracked.yml", "changed again\n");
        git(root, &["mv", "moved.yml", "renamed.yml"]);
        git(root, &["rm", "-q", "--cached", "gone.yml"]);
        write(root, "new.yml", "fresh\n");

        let status = GitClient::new(root).status().unwrap();
        assert_eq!(status.branch.as_deref(), Some("main"));
        let renamed = status
            .staged
            .iter()
            .find(|change| change.kind == ChangeKind::Renamed)
            .expect("staged rename");
        assert_eq!(renamed.path, PathBuf::from("renamed.yml"));
        assert_eq!(renamed.original_path, Some(PathBuf::from("moved.yml")));
        assert!(
            status
                .unstaged
                .iter()
                .any(|c| c.path == Path::new("tracked.yml") && c.kind == ChangeKind::Modified)
        );
        assert!(status.untracked.contains(&PathBuf::from("new.yml")));
        assert_eq!(paths(&status.conflicted), vec!["clash.yml"]);
    });
}

#[test]
fn a_detached_head_has_no_branch() {
    isolated("a_detached_head_has_no_branch", || {
        let dir = repo();
        commit(dir.path(), "a.yml", "one\n", "first");
        git(dir.path(), &["checkout", "-q", "--detach"]);
        assert_eq!(GitClient::new(dir.path()).status().unwrap().branch, None);
    });
}

#[test]
fn a_repository_without_a_commit_has_its_branch_and_no_changes() {
    isolated(
        "a_repository_without_a_commit_has_its_branch_and_no_changes",
        || {
            let dir = repo();
            let status = GitClient::new(dir.path()).status().unwrap();
            assert_eq!(status.branch.as_deref(), Some("main"));
            assert!(
                status.staged.is_empty()
                    && status.unstaged.is_empty()
                    && status.untracked.is_empty()
            );
        },
    );
}

#[test]
fn diff_shows_staged_and_unstaged_changes_for_selected_paths() {
    isolated(
        "diff_shows_staged_and_unstaged_changes_for_selected_paths",
        || {
            let dir = repo();
            let root = dir.path();
            commit(root, "a.yml", "one\n", "first");
            commit(root, "b.yml", "two\n", "second");
            write(root, "a.yml", "one changed\n");
            git(root, &["add", "a.yml"]);
            write(root, "b.yml", "two changed\n");
            let client = GitClient::new(root);
            let all = client.diff(&[]).unwrap();
            assert!(
                all.contains("+one changed") && all.contains("+two changed"),
                "{all}"
            );
            let only_a = client.diff(&[PathBuf::from("a.yml")]).unwrap();
            assert!(
                only_a.contains("a.yml") && !only_a.contains("b.yml"),
                "{only_a}"
            );
        },
    );
}

#[test]
fn diff_without_a_commit_compares_with_the_empty_tree() {
    isolated("diff_without_a_commit_compares_with_the_empty_tree", || {
        let dir = repo();
        write(dir.path(), "new.yml", "fresh\n");
        git(dir.path(), &["add", "new.yml"]);
        let diff = GitClient::new(dir.path()).diff(&[]).unwrap();
        assert!(diff.contains("+fresh"), "{diff}");
    });
}

#[test]
fn diff_has_no_colors_or_external_tool_output() {
    isolated("diff_has_no_colors_or_external_tool_output", || {
        let dir = repo();
        let root = dir.path();
        commit(root, "a.yml", "one\n", "first");
        git(root, &["config", "color.ui", "always"]);
        git(root, &["config", "diff.external", "echo EXTERNAL"]);
        write(root, "a.yml", "two\n");
        let diff = GitClient::new(root).diff(&[]).unwrap();
        assert!(!diff.contains('\u{1b}'), "no colors");
        assert!(!diff.contains("EXTERNAL"), "no external tool");
        assert!(diff.contains("+two"));
    });
}

#[test]
fn add_and_commit_store_the_change() {
    isolated("add_and_commit_store_the_change", || {
        let dir = repo();
        let root = dir.path();
        write(root, "a.yml", "one\n");
        let client = GitClient::new(root);
        client.add(&[]).unwrap();
        client.add(&[PathBuf::from("a.yml")]).unwrap();
        client.commit("first change").unwrap();
        assert_eq!(
            git(root, &["log", "-1", "--format=%s"]).trim(),
            "first change"
        );
    });
}

#[test]
fn commit_checks_run_in_order() {
    isolated("commit_checks_run_in_order", || {
        let dir = repo();
        let root = dir.path();
        let client = GitClient::new(root);
        assert!(matches!(
            git_error(client.commit("  ")),
            GitError::EmptyMessage
        ));
        assert!(matches!(
            git_error(client.commit("x")),
            GitError::NothingStaged
        ));
    });
}

#[test]
fn a_staged_deletion_in_the_path_list_is_skipped() {
    isolated("a_staged_deletion_in_the_path_list_is_skipped", || {
        let dir = repo();
        let root = dir.path();
        commit(root, "a.yml", "one\n", "first");
        git(root, &["rm", "-q", "a.yml"]);
        GitClient::new(root).add(&[PathBuf::from("a.yml")]).unwrap();
        let status = GitClient::new(root).status().unwrap();
        assert!(status.staged.iter().any(|c| c.kind == ChangeKind::Deleted));
    });
}

#[test]
fn add_stages_both_paths_of_a_rename() {
    isolated("add_stages_both_paths_of_a_rename", || {
        let dir = repo();
        let root = dir.path();
        commit(root, "old.yml", "one\n", "first");
        fs::rename(root.join("old.yml"), root.join("new.yml")).unwrap();
        GitClient::new(root)
            .add(&[PathBuf::from("old.yml"), PathBuf::from("new.yml")])
            .unwrap();
        let status = GitClient::new(root).status().unwrap();
        assert!(
            status
                .staged
                .iter()
                .any(|c| c.kind == ChangeKind::Renamed && c.path == Path::new("new.yml"))
        );
    });
}

#[test]
fn add_of_a_missing_path_is_an_error() {
    isolated("add_of_a_missing_path_is_an_error", || {
        let dir = repo();
        let error = git_error(GitClient::new(dir.path()).add(&[PathBuf::from("none.yml")]));
        assert!(
            matches!(error, GitError::CommandFailed { command: "add", .. }),
            "{error:?}"
        );
    });
}

#[test]
fn add_after_rm_cached_stages_the_file_again() {
    isolated("add_after_rm_cached_stages_the_file_again", || {
        let dir = repo();
        let root = dir.path();
        commit(root, "a.yml", "one\n", "first");
        git(root, &["rm", "-q", "--cached", "a.yml"]);
        GitClient::new(root).add(&[PathBuf::from("a.yml")]).unwrap();
        let status = GitClient::new(root).status().unwrap();
        assert!(
            !status.staged.iter().any(|c| c.kind == ChangeKind::Deleted),
            "{status:?}"
        );
    });
}

#[test]
fn an_ignored_file_adds_without_a_change() {
    isolated("an_ignored_file_adds_without_a_change", || {
        let dir = repo();
        let root = dir.path();
        write(root, ".gitignore", "ignored.yml\n");
        write(root, "ignored.yml", "secret\n");
        GitClient::new(root)
            .add(&[PathBuf::from("ignored.yml")])
            .unwrap();
        assert!(GitClient::new(root).status().unwrap().staged.is_empty());
    });
}

#[test]
fn an_empty_stage_and_a_conflict_block_the_commit() {
    isolated("an_empty_stage_and_a_conflict_block_the_commit", || {
        let dir = repo();
        let root = dir.path();
        commit(root, "a.yml", "base\n", "first");
        git(root, &["checkout", "-q", "-b", "side"]);
        commit(root, "a.yml", "side\n", "side");
        git(root, &["checkout", "-q", "main"]);
        commit(root, "a.yml", "main\n", "main");
        let _ = std::process::Command::new("git")
            .args(["merge", "-q", "side"])
            .current_dir(root)
            .output();
        let error = git_error(GitClient::new(root).commit("merge"));
        assert!(
            matches!(error, GitError::Conflict { count: 1 }),
            "{error:?}"
        );
    });
}

#[test]
fn an_active_merge_commits_with_an_empty_stage() {
    isolated("an_active_merge_commits_with_an_empty_stage", || {
        let dir = repo();
        let root = dir.path();
        commit(root, "a.yml", "base\n", "first");
        git(root, &["checkout", "-q", "-b", "side"]);
        commit(root, "a.yml", "same\n", "side");
        git(root, &["checkout", "-q", "main"]);
        commit(root, "a.yml", "same\n", "main");
        // Both sides made the same change, so the merge stays with an empty stage.
        git(root, &["merge", "-q", "--no-commit", "--no-ff", "side"]);
        let client = GitClient::new(root);
        let status = client.status().unwrap();
        assert!(
            status.staged.is_empty() && status.conflicted.is_empty(),
            "{status:?}"
        );
        client.commit("merge side").unwrap();
        assert_eq!(
            git(root, &["log", "-1", "--format=%s"]).trim(),
            "merge side"
        );
    });
}

#[test]
fn push_and_pull_use_the_upstream() {
    isolated("push_and_pull_use_the_upstream", || {
        let (local, remote) = with_remote();
        commit(local.path(), "a.yml", "two\n", "second");
        GitClient::new(local.path()).push().unwrap();
        assert_eq!(
            git(remote.path(), &["log", "-1", "--format=%s", "main"]).trim(),
            "second"
        );

        let other = tempfile::tempdir().unwrap();
        git(
            other.path(),
            &["clone", "-q", remote.path().to_str().unwrap(), "."],
        );
        commit(other.path(), "b.yml", "remote\n", "remote change");
        git(other.path(), &["push", "-q"]);
        GitClient::new(local.path()).pull().unwrap();
        assert!(local.path().join("b.yml").exists());
    });
}

#[test]
fn a_branch_without_an_upstream_is_refused() {
    isolated("a_branch_without_an_upstream_is_refused", || {
        let (local, _remote) = with_remote();
        git(local.path(), &["checkout", "-q", "-b", "topic"]);
        let error = git_error(GitClient::new(local.path()).push());
        assert!(
            matches!(error, GitError::NoUpstream { ref branch } if branch == "topic"),
            "{error:?}"
        );
    });
}

#[test]
fn a_push_to_an_upstream_with_another_name_uses_that_name() {
    isolated(
        "a_push_to_an_upstream_with_another_name_uses_that_name",
        || {
            let (local, remote) = with_remote();
            git(
                local.path(),
                &["config", "branch.main.merge", "refs/heads/other"],
            );
            commit(local.path(), "a.yml", "two\n", "second");
            GitClient::new(local.path()).push().unwrap();
            assert_eq!(
                git(remote.path(), &["log", "-1", "--format=%s", "other"]).trim(),
                "second"
            );
        },
    );
}

#[test]
fn a_detached_head_cannot_push_or_pull() {
    isolated("a_detached_head_cannot_push_or_pull", || {
        let (local, _remote) = with_remote();
        git(local.path(), &["checkout", "-q", "--detach"]);
        let client = GitClient::new(local.path());
        assert!(matches!(git_error(client.push()), GitError::DetachedHead));
        assert!(matches!(git_error(client.pull()), GitError::DetachedHead));
    });
}

#[test]
fn a_pull_over_local_changes_fails_without_a_conflict() {
    isolated("a_pull_over_local_changes_fails_without_a_conflict", || {
        let (local, remote) = with_remote();
        let other = tempfile::tempdir().unwrap();
        git(
            other.path(),
            &["clone", "-q", remote.path().to_str().unwrap(), "."],
        );
        commit(other.path(), "a.yml", "remote\n", "remote");
        git(other.path(), &["push", "-q"]);
        write(local.path(), "a.yml", "local edit\n");
        let error = git_error(GitClient::new(local.path()).pull());
        assert!(
            matches!(
                error,
                GitError::CommandFailed {
                    command: "pull",
                    ..
                }
            ),
            "{error:?}"
        );
    });
}

#[test]
fn a_pull_conflict_keeps_the_merge_until_the_user_resolves_it() {
    isolated(
        "a_pull_conflict_keeps_the_merge_until_the_user_resolves_it",
        || {
            let (local, remote) = with_remote();
            let other = tempfile::tempdir().unwrap();
            git(
                other.path(),
                &["clone", "-q", remote.path().to_str().unwrap(), "."],
            );
            commit(other.path(), "a.yml", "remote\n", "remote");
            git(other.path(), &["push", "-q"]);
            commit(local.path(), "a.yml", "local\n", "local");
            let client = GitClient::new(local.path());
            let error = git_error(client.pull());
            assert!(
                matches!(error, GitError::Conflict { count: 1 }),
                "{error:?}"
            );
            let status = client.status().unwrap();
            assert_eq!(paths(&status.conflicted), vec!["a.yml"]);
            write(local.path(), "a.yml", "resolved\n");
            client.add(&[PathBuf::from("a.yml")]).unwrap();
            client.commit("merge").unwrap();
            assert!(client.status().unwrap().conflicted.is_empty());
        },
    );
}

#[test]
fn names_with_special_characters_are_literal() {
    isolated("names_with_special_characters_are_literal", || {
        let dir = repo();
        let root = dir.path();
        for name in [
            "with space.yml",
            "ünïcode.yml",
            "-leading.yml",
            "[a].yml",
            "b.yml",
        ] {
            write(root, name, "x\n");
        }
        // Windows does not permit this name.
        if cfg!(unix) {
            write(root, "*.yml", "x\n");
        }
        let client = GitClient::new(root);
        client.add(&[PathBuf::from("-leading.yml")]).unwrap();
        client
            .add(&[
                PathBuf::from("with space.yml"),
                PathBuf::from("ünïcode.yml"),
            ])
            .unwrap();
        client.add(&[PathBuf::from("[a].yml")]).unwrap();
        if cfg!(unix) {
            client.add(&[PathBuf::from("*.yml")]).unwrap();
        }
        let staged = paths(
            &client
                .status()
                .unwrap()
                .staged
                .iter()
                .map(|c| c.path.clone())
                .collect::<Vec<_>>(),
        );
        assert_eq!(staged.contains(&"*.yml".to_owned()), cfg!(unix));
        assert!(
            !staged.contains(&"b.yml".to_owned()),
            "the pattern is literal: {staged:?}"
        );
        assert!(staged.contains(&"-leading.yml".to_owned()));
        assert!(staged.contains(&"ünïcode.yml".to_owned()));
    });
}

// The file system of macOS refuses a name that is not UTF-8.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn a_name_that_is_not_utf8_is_kept_exactly() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    isolated("a_name_that_is_not_utf8_is_kept_exactly", || {
        let dir = repo();
        let root = dir.path();
        let name = PathBuf::from(OsStr::from_bytes(b"b\xff.yml"));
        fs::write(root.join(&name), "x\n").unwrap();
        let client = GitClient::new(root);
        assert!(client.status().unwrap().untracked.contains(&name));
        client.add(std::slice::from_ref(&name)).unwrap();
        assert!(
            client
                .status()
                .unwrap()
                .staged
                .iter()
                .any(|c| c.path == name)
        );
    });
}

#[test]
fn a_file_target_uses_its_repository() {
    isolated("a_file_target_uses_its_repository", || {
        let dir = repo();
        commit(dir.path(), "a.yml", "one\n", "first");
        assert!(GitClient::new(dir.path().join("a.yml")).status().is_ok());
    });
}

#[test]
fn a_target_outside_a_repository_is_refused() {
    isolated("a_target_outside_a_repository_is_refused", || {
        let dir = tempfile::tempdir().unwrap();
        let error = git_error(GitClient::new(dir.path()).status());
        assert!(
            matches!(error, GitError::NotARepository { .. }),
            "{error:?}"
        );
    });
}

#[test]
fn a_missing_target_is_a_file_error() {
    isolated("a_missing_target_is_a_file_error", || {
        let dir = repo();
        let result = GitClient::new(dir.path().join("none")).status();
        assert_eq!(result.unwrap_err().key(), "error.file.not_found");
    });
}

#[test]
fn a_path_without_git_is_a_program_error() {
    let empty = tempfile::tempdir().unwrap();
    let path = empty.path().display().to_string();
    isolated_with(
        "a_path_without_git_is_a_program_error",
        &[("PATH", &path)],
        || {
            let error = git_error(GitClient::new(std::env::temp_dir()).status());
            assert!(matches!(error, GitError::ProgramNotFound), "{error:?}");
        },
    );
}

#[test]
fn git_dir_and_icase_pathspecs_in_the_environment_have_no_effect() {
    isolated_with(
        "git_dir_and_icase_pathspecs_in_the_environment_have_no_effect",
        &[
            ("GIT_DIR", "/nonexistent/apiman"),
            ("GIT_ICASE_PATHSPECS", "1"),
        ],
        || {
            let dir = repo();
            commit(dir.path(), "A.yml", "one\n", "first");
            let status = GitClient::new(dir.path()).status().unwrap();
            assert_eq!(status.branch.as_deref(), Some("main"));
        },
    );
}

#[test]
fn a_locale_that_is_not_english_gives_the_same_failure() {
    isolated_with(
        "a_locale_that_is_not_english_gives_the_same_failure",
        &[("LANG", "pt_BR.UTF-8"), ("LC_ALL", "pt_BR.UTF-8")],
        || {
            let dir = tempfile::tempdir().unwrap();
            let error = git_error(GitClient::new(dir.path()).status());
            assert!(
                matches!(error, GitError::NotARepository { .. }),
                "{error:?}"
            );
        },
    );
}

#[test]
fn unstage_before_the_first_commit_keeps_the_working_file() {
    isolated(
        "unstage_before_the_first_commit_keeps_the_working_file",
        || {
            let dir = repo();
            write(dir.path(), "new.yml", "one\n");
            git(dir.path(), &["add", "new.yml"]);
            GitClient::new(dir.path())
                .unstage(&[PathBuf::from("new.yml")])
                .unwrap();
            let status = GitClient::new(dir.path()).status().unwrap();
            assert!(status.staged.is_empty(), "{:?}", status.staged);
            assert_eq!(
                fs::read_to_string(dir.path().join("new.yml")).unwrap(),
                "one\n"
            );
        },
    );
}

#[test]
fn unstage_after_a_commit_keeps_the_new_text_in_the_working_file() {
    isolated(
        "unstage_after_a_commit_keeps_the_new_text_in_the_working_file",
        || {
            let dir = repo();
            commit(dir.path(), "a.yml", "one\n", "first");
            write(dir.path(), "a.yml", "two\n");
            git(dir.path(), &["add", "a.yml"]);
            GitClient::new(dir.path())
                .unstage(&[PathBuf::from("a.yml")])
                .unwrap();
            let status = GitClient::new(dir.path()).status().unwrap();
            assert!(status.staged.is_empty());
            assert_eq!(status.unstaged.len(), 1);
            assert_eq!(
                fs::read_to_string(dir.path().join("a.yml")).unwrap(),
                "two\n"
            );
        },
    );
}

#[test]
fn unstage_of_a_conflicted_file_gives_a_conflict_and_changes_nothing() {
    isolated(
        "unstage_of_a_conflicted_file_gives_a_conflict_and_changes_nothing",
        || {
            let dir = repo();
            let root = dir.path();
            commit(root, "clash.yml", "base\n", "first");
            git(root, &["checkout", "-q", "-b", "other"]);
            commit(root, "clash.yml", "other side\n", "other");
            git(root, &["checkout", "-q", "main"]);
            commit(root, "clash.yml", "main side\n", "main");
            let _ = std::process::Command::new("git")
                .args(["merge", "-q", "other"])
                .current_dir(root)
                .output();
            let before = GitClient::new(root).status().unwrap();
            assert_eq!(before.conflicted.len(), 1);
            let error = git_error(GitClient::new(root).unstage(&[PathBuf::from("clash.yml")]));
            assert_eq!(error.key(), "error.git.conflict");
            let after = GitClient::new(root).status().unwrap();
            assert_eq!(after.conflicted, before.conflicted);
        },
    );
}

#[test]
fn an_untracked_text_file_gives_its_lines_as_additions() {
    isolated(
        "an_untracked_text_file_gives_its_lines_as_additions",
        || {
            let dir = repo();
            commit(dir.path(), "a.yml", "one\n", "first");
            write(dir.path(), "new.yml", "alpha\nbeta\n");
            let text = GitClient::new(dir.path())
                .diff_untracked(Path::new("new.yml"))
                .unwrap();
            assert!(text.contains("+alpha"), "{text}");
            assert!(text.contains("+beta"), "{text}");
        },
    );
}

#[test]
fn an_empty_untracked_file_gives_an_empty_diff_and_a_binary_one_says_so() {
    isolated(
        "an_empty_untracked_file_gives_an_empty_diff_and_a_binary_one_says_so",
        || {
            let dir = repo();
            commit(dir.path(), "a.yml", "one\n", "first");
            write(dir.path(), "empty.yml", "");
            fs::write(dir.path().join("blob.bin"), [0_u8, 1, 2, 255]).unwrap();
            let client = GitClient::new(dir.path());
            // Git shows the new file, but it has no added line for the empty content.
            let empty = client.diff_untracked(Path::new("empty.yml")).unwrap();
            assert!(empty.contains("new file mode"), "{empty}");
            assert!(!empty.lines().any(|line| line.starts_with('+')), "{empty}");
            let binary = client.diff_untracked(Path::new("blob.bin")).unwrap();
            assert!(binary.contains("Binary files"), "{binary}");
        },
    );
}

#[test]
fn an_untracked_name_with_a_leading_dash_is_read_as_a_file() {
    isolated(
        "an_untracked_name_with_a_leading_dash_is_read_as_a_file",
        || {
            let dir = repo();
            commit(dir.path(), "a.yml", "one\n", "first");
            write(dir.path(), "-dash.yml", "dashed\n");
            let text = GitClient::new(dir.path())
                .diff_untracked(Path::new("-dash.yml"))
                .unwrap();
            assert!(text.contains("+dashed"), "{text}");
        },
    );
}
