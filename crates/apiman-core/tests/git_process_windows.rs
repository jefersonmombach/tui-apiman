//! The time limit of the Git wrapper on Windows. A small program with the name `git.exe`
//! simulates a hanging command, because Windows finds no script with the name `git` (FR-072).

#![cfg(windows)]

mod support;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use apiman_core::error::CoreError;
use apiman_core::git::{GitClient, GitError};
use support::{isolated_with, repo};

/// The fake program. `status` starts a child process and waits for it. The child uses the same
/// program, and it sleeps longer than the test.
const FAKE: &str = r#"
use std::process::Command;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|arg| arg == name);
    if has("fake-child") {
        std::thread::sleep(std::time::Duration::from_secs(100));
    } else if has("--show-toplevel") {
        println!("{}", std::env::current_dir().unwrap().display());
    } else if has("status") {
        let program = std::env::current_exe().unwrap();
        let mut child = Command::new(program).arg("fake-child").spawn().unwrap();
        std::fs::write("child.pid", child.id().to_string()).unwrap();
        child.wait().unwrap();
    }
}
"#;

/// Compiles the fake `git.exe`, and returns the directory that holds it.
fn fake_git() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("git.rs");
    fs::write(&source, FAKE).unwrap();
    let status = Command::new("rustc")
        .arg(&source)
        .arg("-o")
        .arg(dir.path().join("git.exe"))
        .status()
        .unwrap();
    assert!(status.success(), "rustc compiles the fake git");
    dir
}

/// A `PATH` that finds the fake `git.exe` first.
fn path_with(fake: &Path) -> String {
    let old = std::env::var("PATH").unwrap_or_default();
    format!("{};{old}", fake.display())
}

/// True while a process runs.
fn alive(pid: u32) -> bool {
    let output = Command::new("tasklist")
        .args(["/NH", "/FO", "CSV", "/FI", &format!("PID eq {pid}")])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
}

#[test]
fn a_timeout_stops_the_command_and_its_child() {
    const NAME: &str = "a_timeout_stops_the_command_and_its_child";
    let fake = fake_git();
    isolated_with(NAME, &[("PATH", &path_with(fake.path()))], || {
        let dir = repo();
        let started = Instant::now();
        let result = GitClient::new(dir.path())
            .with_timeout(Duration::from_secs(3))
            .status();
        assert!(
            matches!(result, Err(CoreError::Git(GitError::Timeout { .. }))),
            "{result:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(20));
        let pid = fs::read_to_string(dir.path().join("child.pid")).unwrap();
        let pid = pid.trim().parse().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while alive(pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!alive(pid), "the child process ended");
    });
}
