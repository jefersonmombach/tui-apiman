//! The Git panel with real repositories (US5, FR-035 to FR-041, FR-085, FR-086). The effects run
//! on the test thread through `tasks::git::run`, so the tests read the state after each action.

mod support;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_tui::app::{
    Action, AppState, Effect, Focus, TaskEvent, TaskKind, TextEdit, Workspace, update,
};
use apiman_tui::preferences::Preferences;
use apiman_tui::render;
use apiman_tui::tasks::git::run;
use support::Screen;
use support::fake;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A collection in a repository with one commit that has a request file.
fn repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Git\n",
    )
    .unwrap();
    fs::write(dir.path().join("fake.yml"), fake::request_text("echo")).unwrap();
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "first"]);
    dir
}

fn state_for(dir: &Path) -> AppState {
    let collection = Collection::scan(dir, &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    state
}

/// Applies an action, then runs every Git effect it started and applies the answers, as the loop
/// does.
fn act(state: &mut AppState, action: Action) {
    let mut pending = vec![action];
    while let Some(action) = pending.pop() {
        let result = update(state, action);
        for effect in result.effects {
            if let Effect::Git(slot) = effect {
                let job = slot.take().expect("the job is taken once");
                let generation = job.generation;
                let outcome = run(job);
                pending.push(Action::Task {
                    kind: TaskKind::Git,
                    generation,
                    event: TaskEvent::GitFinished(Box::new(outcome)),
                });
            }
        }
    }
}

fn select_named(state: &mut AppState, name: &str) {
    let index = state
        .git
        .as_ref()
        .unwrap()
        .entries()
        .iter()
        .position(|entry| entry.path.to_str() == Some(name))
        .expect("the file is listed");
    act(state, Action::GitSelect(index));
}

fn screen_text(state: AppState) -> String {
    let mut screen = Screen::new(100, 30, state);
    screen
        .terminal
        .draw(|frame| {
            render::draw(
                frame,
                &screen.state,
                &screen.catalog,
                &screen.theme,
                &mut screen.cache,
            )
        })
        .unwrap();
    screen.text()
}

#[test]
fn opening_the_panel_lists_the_groups() {
    let dir = repository();
    fs::write(dir.path().join("fake.yml"), "changed\n").unwrap();
    fs::write(dir.path().join("new.yml"), "new\n").unwrap();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    assert_eq!(state.focus, Focus::Git);
    let panel = state.git.as_ref().unwrap();
    let paths: Vec<String> = panel
        .entries()
        .iter()
        .map(|entry| entry.path.display().to_string())
        .collect();
    assert!(paths.contains(&"fake.yml".to_owned()), "{paths:?}");
    assert!(paths.contains(&"new.yml".to_owned()), "{paths:?}");
}

#[test]
fn selecting_a_modified_file_shows_its_diff() {
    let dir = repository();
    fs::write(dir.path().join("fake.yml"), "changed\n").unwrap();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    select_named(&mut state, "fake.yml");
    let diff = state.git.as_ref().unwrap().diff.clone().unwrap();
    assert!(diff.contains("+changed"), "{diff}");
}

#[test]
fn staging_and_unstaging_a_file_changes_the_index() {
    let dir = repository();
    fs::write(dir.path().join("fake.yml"), "changed\n").unwrap();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    select_named(&mut state, "fake.yml");
    act(&mut state, Action::GitStage);
    let staged = git(dir.path(), &["diff", "--cached", "--name-only"]);
    assert_eq!(staged.trim(), "fake.yml");
    select_named(&mut state, "fake.yml");
    act(&mut state, Action::GitStage);
    assert!(
        git(dir.path(), &["diff", "--cached", "--name-only"])
            .trim()
            .is_empty()
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("fake.yml")).unwrap(),
        "changed\n"
    );
}

#[test]
fn a_commit_uses_the_message_that_was_typed() {
    let dir = repository();
    fs::write(dir.path().join("fake.yml"), "changed\n").unwrap();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    select_named(&mut state, "fake.yml");
    act(&mut state, Action::GitStage);
    act(&mut state, Action::GitEdit);
    for character in "Update the request".chars() {
        act(&mut state, Action::Text(TextEdit::Insert(character)));
    }
    act(&mut state, Action::GitCommit);
    assert_eq!(
        git(dir.path(), &["log", "-1", "--format=%s"]).trim(),
        "Update the request"
    );
    assert_eq!(
        git(dir.path(), &["rev-list", "--count", "HEAD"]).trim(),
        "2"
    );
    assert!(state.git.as_ref().unwrap().message.text().is_empty());
}

#[test]
fn a_conflicted_file_has_no_diff_and_cannot_be_staged() {
    let dir = repository();
    let root = dir.path();
    git(root, &["checkout", "-q", "-b", "other"]);
    fs::write(root.join("fake.yml"), "other side\n").unwrap();
    git(root, &["commit", "-q", "-am", "other"]);
    git(root, &["checkout", "-q", "main"]);
    fs::write(root.join("fake.yml"), "main side\n").unwrap();
    git(root, &["commit", "-q", "-am", "main"]);
    let _ = Command::new("git")
        .args(["merge", "-q", "other"])
        .current_dir(root)
        .output();
    let mut state = state_for(root);
    act(&mut state, Action::GitToggle);
    select_named(&mut state, "fake.yml");
    let panel = state.git.as_ref().unwrap();
    assert!(panel.diff.is_none());
    act(&mut state, Action::GitStage);
    assert!(state.git.as_ref().unwrap().entries().iter().any(|entry| {
        entry.path.to_str() == Some("fake.yml")
            && entry.group == apiman_tui::app::git::Group::Conflicted
    }));
}

#[test]
fn a_folder_outside_a_repository_says_so() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Plain\n",
    )
    .unwrap();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    let availability = state.git.as_ref().unwrap().availability;
    assert_eq!(
        availability,
        apiman_tui::app::git::Availability::NoRepository,
        "outside a repository the panel says so"
    );
    let text = screen_text(state);
    assert!(text.contains("not inside a Git repository"), "{text}");
}

#[test]
fn the_panel_replaces_the_request_and_response_panels() {
    let dir = repository();
    fs::write(dir.path().join("fake.yml"), "changed\n").unwrap();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    let text = screen_text(state);
    assert!(
        text.contains("Staged") || text.contains("Not staged"),
        "{text}"
    );
    assert!(text.contains("Commit message"), "{text}");
    assert!(!text.contains("Response"), "{text}");
}

#[test]
fn ctrl_c_stops_nothing_when_no_git_action_runs() {
    let dir = repository();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    let result = update(&mut state, Action::CancelRun);
    assert!(result.effects.is_empty());
    assert!(state.git.is_some());
}

#[test]
fn quitting_during_a_git_action_asks_first_and_waits_for_the_answer() {
    let dir = repository();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    // A running action is set without its job, as the start of an action does.
    state.git.as_mut().unwrap().action = Some(apiman_tui::app::git::ActiveAction {
        name: "pull",
        cancel: apiman_core::git::GitCancel::default(),
    });
    let result = update(&mut state, Action::Quit);
    assert!(result.effects.is_empty(), "the exit waits for the choice");
    assert_eq!(state.overlay, Some(apiman_tui::app::Overlay::Confirmation));
    update(&mut state, Action::DialogChoose(0));
    assert!(
        state.quit_after_git,
        "Wait keeps the action and quits after it"
    );
    let generation = state.begin_task(TaskKind::Git);
    let answer = update(
        &mut state,
        Action::Task {
            kind: TaskKind::Git,
            generation,
            event: TaskEvent::GitFinished(Box::new(apiman_tui::tasks::git::GitOutcome {
                op: apiman_tui::tasks::git::GitOp::Push,
                status: Err(apiman_engine::report::Message::new(
                    "error.git.timeout",
                    Vec::new(),
                )),
                diff: None,
                error: None,
                duration_ms: 0,
            })),
        },
    );
    assert!(answer.effects.contains(&Effect::Quit));
}

/// A repository with an upstream: a bare remote that has the first commit.
fn with_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let local = repository();
    git(
        local.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    git(local.path(), &["push", "-q", "-u", "origin", "main"]);
    (local, remote)
}

#[test]
fn push_sends_the_commit_to_the_remote() {
    let (local, remote) = with_remote();
    fs::write(local.path().join("fake.yml"), "pushed\n").unwrap();
    git(local.path(), &["commit", "-q", "-am", "local change"]);
    let mut state = state_for(local.path());
    act(&mut state, Action::GitToggle);
    act(&mut state, Action::GitPush);
    let count = git(remote.path(), &["rev-list", "--count", "main"]);
    assert_eq!(count.trim(), "2", "the commit reached the remote");
    let notice = state.git.as_ref().unwrap().notice.clone().unwrap();
    assert_eq!(notice.key, "tui.notice.git_done");
}

#[test]
fn pull_brings_a_remote_change_into_the_working_files() {
    let (local, remote) = with_remote();
    let other = tempfile::tempdir().unwrap();
    git(
        other.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    fs::write(other.path().join("fake.yml"), "from the remote\n").unwrap();
    git(other.path(), &["commit", "-q", "-am", "remote change"]);
    git(other.path(), &["push", "-q", "origin", "main"]);
    let mut state = state_for(local.path());
    act(&mut state, Action::GitToggle);
    act(&mut state, Action::GitPull);
    assert_eq!(
        fs::read_to_string(local.path().join("fake.yml")).unwrap(),
        "from the remote\n"
    );
    // The reload after the pull is a file job, which this test does not run, so only the panel is checked.
    assert!(
        state.git.as_ref().unwrap().action.is_none(),
        "the pull is finished"
    );
}
