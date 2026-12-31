//! Process tests of the Git wrapper on Unix. Scripts with the name `git` simulate hanging,
//! suspended, and noisy commands (SC-015). Each test runs in a child process (R15).

#![cfg(unix)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use apiman_core::error::CoreError;
use apiman_core::git::{GitClient, GitError};
use support::{commit, isolated, isolated_with, repo};

/// The prefix of every fake `git`. The root of the repository is the working directory, and the
/// command `rev-parse --show-toplevel` answers with it.
const PREFIX: &str = "#!/bin/sh\ncase \"$*\" in\n  *--show-toplevel*) pwd -P; exit 0 ;;\nesac\n";

/// Writes a fake `git` with a body, and returns the directory that holds it.
fn fake_git(body: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("git");
    fs::write(&path, format!("{PREFIX}{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// A `PATH` that finds the fake `git` first, and the system tools after it.
fn path_with(fake: &tempfile::TempDir) -> String {
    format!("{}:/usr/bin:/bin", fake.path().display())
}

/// True while a process runs. A zombie has ended. Linux and macOS both have `ps`.
fn alive(pid: u32) -> bool {
    let output = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .expect("the program ps is available");
    let state = String::from_utf8_lossy(&output.stdout);
    let state = state.trim();
    !state.is_empty() && !state.starts_with('Z')
}

#[test]
fn the_process_check_knows_running_and_ended_processes() {
    let mut child = Command::new("sleep").arg("100").spawn().unwrap();
    assert!(alive(child.id()), "the process runs");
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(!alive(child.id()), "the process has ended");
}

/// Waits until a process has ended. It gives up after 5 seconds.
fn wait_for_end(pid: u32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn read_pid(path: &Path) -> u32 {
    fs::read_to_string(path).unwrap().trim().parse().unwrap()
}

fn timeout_of(result: Result<impl std::fmt::Debug, CoreError>) -> bool {
    matches!(result, Err(CoreError::Git(GitError::Timeout { .. })))
}

#[test]
fn a_hanging_command_with_a_child_gives_a_timeout_and_both_end() {
    let fake = fake_git(
        "case \"$*\" in *status*) sleep 100 & echo $! > \"$(pwd -P)/child.pid\"; wait ;; esac",
    );
    isolated_with(
        "a_hanging_command_with_a_child_gives_a_timeout_and_both_end",
        &[("PATH", &path_with(&fake))],
        || {
            let dir = repo();
            let started = Instant::now();
            let result = GitClient::new(dir.path())
                .with_timeout(Duration::from_millis(300))
                .status();
            assert!(timeout_of(result));
            assert!(started.elapsed() < Duration::from_secs(10));
            let child = read_pid(&dir.path().join("child.pid"));
            assert!(wait_for_end(child), "the child process ended");
        },
    );
}

#[test]
fn a_suspended_group_gets_sigterm_before_the_kill() {
    let fake = fake_git(
        "case \"$*\" in *status*) trap 'echo term > \"$(pwd -P)/trapped\"; exit 0' TERM; kill -STOP 0; echo after > \"$(pwd -P)/after\" ;; esac",
    );
    isolated_with(
        "a_suspended_group_gets_sigterm_before_the_kill",
        &[("PATH", &path_with(&fake))],
        || {
            let dir = repo();
            let result = GitClient::new(dir.path())
                .with_timeout(Duration::from_millis(300))
                .status();
            assert!(timeout_of(result));
            assert!(
                dir.path().join("trapped").exists(),
                "the trap ran after SIGCONT"
            );
            assert!(
                !dir.path().join("after").exists(),
                "the command did not go on"
            );
        },
    );
}

#[test]
fn a_command_that_ignores_sigterm_is_killed_after_the_grace_period() {
    let fake = fake_git(
        "case \"$*\" in *status*) trap '' TERM; sleep 100 & echo $! > \"$(pwd -P)/child.pid\"; wait ;; esac",
    );
    isolated_with(
        "a_command_that_ignores_sigterm_is_killed_after_the_grace_period",
        &[("PATH", &path_with(&fake))],
        || {
            let dir = repo();
            let started = Instant::now();
            let result = GitClient::new(dir.path())
                .with_timeout(Duration::from_millis(300))
                .status();
            assert!(timeout_of(result));
            assert!(
                started.elapsed() >= Duration::from_secs(2),
                "the grace period was used"
            );
            let child = read_pid(&dir.path().join("child.pid"));
            assert!(wait_for_end(child), "the ignoring child ended");
        },
    );
}

#[test]
fn a_real_commit_with_a_slow_hook_leaves_no_index_lock() {
    isolated(
        "a_real_commit_with_a_slow_hook_leaves_no_index_lock",
        || {
            let dir = repo();
            commit(dir.path(), "a.yml", "one\n", "first");
            support::write(dir.path(), "a.yml", "two\n");
            support::git(dir.path(), &["add", "a.yml"]);
            let hook = dir.path().join(".git/hooks/pre-commit");
            fs::write(&hook, "#!/bin/sh\nsleep 100\n").unwrap();
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
            let result = GitClient::new(dir.path())
                .with_timeout(Duration::from_millis(500))
                .commit("slow");
            assert!(timeout_of(result));
            assert!(
                !dir.path().join(".git/index.lock").exists(),
                "no lock file is left"
            );
        },
    );
}

#[test]
fn large_output_on_both_streams_is_read_completely() {
    let fake = fake_git(
        "case \"$*\" in *verify*) exit 0 ;; *diff*) head -c 5000000 /dev/zero | tr '\\0' a; head -c 5000000 /dev/zero | tr '\\0' b >&2; exit 0 ;; esac",
    );
    isolated_with(
        "large_output_on_both_streams_is_read_completely",
        &[("PATH", &path_with(&fake))],
        || {
            let dir = repo();
            let diff = GitClient::new(dir.path()).diff(&[]).unwrap();
            assert_eq!(diff.len(), 5_000_000);
        },
    );
}

#[test]
fn output_above_the_limit_is_an_error_after_the_command_ends() {
    let fake = fake_git(
        "case \"$*\" in *verify*) exit 0 ;; *diff*) head -c 5000000 /dev/zero | tr '\\0' a; exit 0 ;; esac",
    );
    isolated_with(
        "output_above_the_limit_is_an_error_after_the_command_ends",
        &[("PATH", &path_with(&fake))],
        || {
            let dir = repo();
            let result = GitClient::new(dir.path()).with_output_limit(1000).diff(&[]);
            assert_eq!(result.unwrap_err().key(), "error.git.output_limit");
        },
    );
}

#[test]
fn the_input_is_empty_and_prompts_are_off() {
    let fake = fake_git(
        "case \"$*\" in *verify*) exit 0 ;; *diff*) printf 'prompt=%s\\n' \"$GIT_TERMINAL_PROMPT\"; read x; printf 'stdin=[%s]\\n' \"$x\"; exit 0 ;; esac",
    );
    isolated_with(
        "the_input_is_empty_and_prompts_are_off",
        &[("PATH", &path_with(&fake))],
        || {
            let dir = repo();
            let diff = GitClient::new(dir.path()).diff(&[]).unwrap();
            assert_eq!(diff, "prompt=0\nstdin=[]\n");
        },
    );
}

#[test]
fn error_text_hides_urls_and_tokens_and_escapes_codes() {
    let fake = fake_git(
        "case \"$*\" in *status*) printf 'fatal: \\033[31mbad\\033[0m https://user:pw@host.test/x?token=abc\\n' >&2; exit 128 ;; esac",
    );
    isolated_with(
        "error_text_hides_urls_and_tokens_and_escapes_codes",
        &[("PATH", &path_with(&fake))],
        || {
            let dir = repo();
            match GitClient::new(dir.path()).status() {
                Err(CoreError::Git(GitError::CommandFailed {
                    command,
                    code,
                    detail,
                })) => {
                    assert_eq!(command, "status");
                    assert_eq!(code, Some(128));
                    assert!(detail.contains("\\u{1b}"), "{detail}");
                    assert!(
                        !detail.contains("pw@") && !detail.contains("user:pw"),
                        "{detail}"
                    );
                    assert!(!detail.contains("abc"), "{detail}");
                }
                other => panic!("expected a failed status, got {other:?}"),
            }
        },
    );
}

#[test]
fn a_cancel_during_a_slow_commit_stops_it_and_leaves_no_index_lock() {
    isolated(
        "a_cancel_during_a_slow_commit_stops_it_and_leaves_no_index_lock",
        || {
            let dir = repo();
            commit(dir.path(), "a.yml", "one\n", "first");
            support::write(dir.path(), "a.yml", "two\n");
            support::git(dir.path(), &["add", "a.yml"]);
            let hook = dir.path().join(".git/hooks/pre-commit");
            fs::write(&hook, "#!/bin/sh\nsleep 100\n").unwrap();
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
            let cancel = apiman_core::git::GitCancel::default();
            let trigger = cancel.clone();
            let stopper = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                trigger.cancel();
            });
            let started = std::time::Instant::now();
            let result = GitClient::new(dir.path())
                .with_cancel(cancel)
                .commit("slow");
            stopper.join().unwrap();
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the cancel is prompt"
            );
            match result {
                Err(CoreError::Git(error)) => {
                    assert_eq!(error.key(), "error.git.cancelled");
                }
                other => panic!("expected a cancel, got {other:?}"),
            }
            assert!(
                !dir.path().join(".git/index.lock").exists(),
                "no lock file is left"
            );
        },
    );
}
