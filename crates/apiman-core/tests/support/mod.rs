//! Helpers of the Git tests. Each test runs in a child process with its own Git configuration,
//! so that the user configuration never changes a result (R15).
#![allow(dead_code)]

use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

/// The variable that names the test that the child process runs.
const CHILD: &str = "APIMAN_GIT_TEST_CHILD";

/// The identity and the defaults of the test repositories.
const CONFIG: &str = "[user]\n\tname = Test User\n\temail = test@example.test\n[init]\n\tdefaultBranch = main\n[commit]\n\tgpgsign = false\n";

/// Runs `body` in a child process that has only the test configuration.
pub fn isolated(name: &str, body: fn()) {
    isolated_with(name, &[], body);
}

/// Like [`isolated`], with more variables for the child process.
pub fn isolated_with(name: &str, env: &[(&str, &str)], body: fn()) {
    if std::env::var(CHILD).is_ok_and(|value| value == name) {
        body();
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("gitconfig");
    fs::write(&config, CONFIG).unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", name, "--test-threads=1", "--nocapture"])
        .env(CHILD, name)
        .env("HOME", home.path())
        .env("GIT_CONFIG_GLOBAL", &config)
        .env("GIT_CONFIG_NOSYSTEM", "1");
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "child {name} failed\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Runs `git` in the test repository and returns its standard output.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_ICASE_PATHSPECS")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A new repository with one `main` branch and no commit.
pub fn repo() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    dir
}

/// Writes a file of the test, and creates its folders.
pub fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

/// Writes a file and commits it with a message.
pub fn commit(dir: &Path, name: &str, text: &str, message: &str) {
    write(dir, name, text);
    git(dir, &["add", "--", name]);
    git(dir, &["commit", "-q", "--message", message]);
}
