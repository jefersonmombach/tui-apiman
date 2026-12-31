//! The Git panel with real repositories (US5, FR-035 to FR-041, FR-085, FR-086). The effects run
//! on the test thread through `tasks::git::run`, so the tests read the state after each action.

mod support;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
#[cfg(unix)]
use std::time::{Duration, Instant};

use apiman_core::collection::{Collection, PathAccess};
use apiman_tui::app::{
    Action, AppState, Effect, Focus, TaskEvent, TaskKind, TextEdit, Workspace, update,
};
use apiman_tui::preferences::Preferences;
use apiman_tui::render;
use apiman_tui::tasks::git::run;
use crossterm::event::KeyCode;
use support::{Screen, User, fake};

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
    // The panel starts Git without these variables, and a computer can have no identity.
    if matches!(args.first(), Some(&"init" | &"clone")) {
        for (name, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgSign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(dir, &["config", name, value]);
        }
    }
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
    state.git_action = Some(apiman_tui::app::git::ActiveAction {
        name: "pull",
        cancel: apiman_core::git::GitCancel::default(),
        read_only: false,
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
    assert!(state.git_action.is_none(), "the pull is finished");
}

// The tests below use the real event loop and its background tasks, with keys only (SC-002).

/// A state whose requests have the built-in kind, because a save writes only those.
fn saving_state(dir: &Path) -> AppState {
    let kind = apiman_core::protocol::ProtocolKind::HTTP;
    let mut state = state_for(dir);
    state.registry = Arc::new(fake::registry_for(kind));
    state
}

fn request(mode: &str) -> String {
    fake::request_text_as("http", mode)
}

/// A repository with a remote and a request that a save can write.
fn shared() -> (tempfile::TempDir, tempfile::TempDir) {
    let (local, remote) = with_remote();
    fs::write(local.path().join("fake.yml"), request("json")).unwrap();
    git(local.path(), &["commit", "-q", "-am", "second"]);
    git(local.path(), &["push", "-q"]);
    (local, remote)
}

/// Commits a new text of `fake.yml` on the remote, as another user does.
fn remote_change(remote: &Path, text: &str) {
    let other = tempfile::tempdir().unwrap();
    let dir = other.path();
    git(dir, &["clone", "-q", remote.to_str().unwrap(), "."]);
    fs::write(dir.join("fake.yml"), text).unwrap();
    git(dir, &["commit", "-q", "-am", "remote change"]);
    git(dir, &["push", "-q", "origin", "main"]);
}

/// Makes each push wait, until the test ends it. The hook writes a file when it starts.
#[cfg(unix)]
fn slow_push(local: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let hook = local.join(".git/hooks/pre-push");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\ntouch .git/push-started\nexec sleep 60\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Starts a push with the keys, and waits until its hook runs.
#[cfg(unix)]
async fn start_slow_push(user: &User, local: &Path) {
    user.ctrl('g');
    user.sees("No changes.").await;
    user.typed("P");
    let started = local.join(".git/push-started");
    user.until("the start of the push", |_| started.exists())
        .await;
    user.sees("Running push...").await;
}

#[test]
fn the_keys_do_each_git_task() {
    let (local, remote) = shared();
    let dir = local.path();
    fs::write(dir.join("fake.yml"), request("text")).unwrap();
    let staged = || git(dir, &["diff", "--cached", "--name-only"]);
    let count = |dir: &Path| git(dir, &["rev-list", "--count", "main"]).trim().to_owned();
    let mut screen = Screen::new(120, 30, saving_state(dir));
    screen.live(async |user| {
        user.ctrl('g');
        user.sees("Branch: main").await;
        // The first file is selected, so its diff comes without another key.
        user.sees("+  mode: text").await;
        user.key(KeyCode::Char(' '));
        user.sees("Staged").await;
        assert_eq!(staged().trim(), "fake.yml");
        user.key(KeyCode::Char(' '));
        user.sees("Not staged").await;
        assert_eq!(staged(), "");
        user.key(KeyCode::Char(' '));
        user.loses("Not staged").await;

        user.typed("c");
        user.typed("Change The mode");
        user.key(KeyCode::Enter);
        user.typed("More text");
        user.sees("More text").await;
        user.key(KeyCode::F(10));
        user.sees("The Git command commit finished.").await;
        user.sees("No changes.").await;
        user.typed("P");
        user.sees("The Git command push finished.").await;
        assert_eq!(count(remote.path()), "3");

        remote_change(remote.path(), &request("none"));
        user.typed("p");
        user.sees("The Git command pull finished.").await;
        assert_eq!(count(dir), "4");
    });
    assert_eq!(
        git(dir, &["log", "-1", "--skip=1", "--format=%B"]).trim(),
        "Change The mode\nMore text"
    );
}

#[cfg(unix)]
#[test]
fn a_slow_push_leaves_the_screen_usable_and_a_cancel_stops_it() {
    let (local, _remote) = shared();
    slow_push(local.path());
    let mut screen = Screen::new(120, 30, saving_state(local.path()));
    let started = Instant::now();
    screen.live(async |user| {
        start_slow_push(&user, local.path()).await;
        // A different key still works during the push.
        user.key(KeyCode::F(1));
        user.sees("Help").await;
        user.key(KeyCode::Esc);
        user.loses("General").await;
        // A reload and another folder wait for the end of the action (FR-101).
        for key in ['r', 'o'] {
            user.ctrl(key);
            user.sees("Wait for the Git action to finish").await;
            user.key(KeyCode::Tab);
        }
        user.typed("P");
        user.ctrl('c');
        user.loses("Running push...").await;
        user.sees("cancel").await;
    });
    assert!(started.elapsed() < Duration::from_secs(15));
    assert!(screen.state.git_action.is_none());
    assert!(screen.state.overlay.is_none(), "no prompt opened");
}

#[test]
fn a_pull_shows_the_new_content_and_keeps_the_selection() {
    let (local, remote) = shared();
    let dir = local.path();
    fs::write(dir.join("other.yml"), request("json")).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "other"]);
    git(dir, &["push", "-q"]);
    let changed = request("json").replace("https://fake.test", "https://pulled.test");
    remote_change(remote.path(), &changed);
    let mut screen = Screen::new(120, 30, saving_state(dir));
    screen.live(async |user| {
        user.key(KeyCode::Enter);
        user.sees("https://fake.test").await;
        user.ctrl('g');
        user.sees("No changes.").await;
        user.typed("p");
        user.sees("The Git command pull finished.").await;
        user.ctrl('g');
        user.sees("https://pulled.test").await;
    });
    let tree = &screen.state.workspace.as_ref().unwrap().tree;
    assert_eq!(tree.selected.as_deref(), Some(Path::new("fake.yml")));
}

#[test]
fn a_pull_and_a_run_never_happen_at_the_same_time() {
    let (local, remote) = with_remote();
    let dir = local.path();
    fs::write(dir.join("fake.yml"), fake::request_text("slow")).unwrap();
    git(dir, &["commit", "-q", "-am", "slow"]);
    git(dir, &["push", "-q"]);
    let before = git(dir, &["rev-parse", "HEAD"]);
    remote_change(remote.path(), &fake::request_text("fast"));
    let mut screen = Screen::new(120, 30, state_for(dir));
    screen.live(async |user| {
        user.key(KeyCode::F(6));
        user.sees("Run: 0 of 1").await;
        user.ctrl('g');
        user.sees("No changes.").await;
        user.typed("p");
        user.sees("Wait for the run to finish before you pull.")
            .await;
        user.ctrl('c');
        user.sees("The run was cancelled").await;
    });
    assert_eq!(git(dir, &["rev-parse", "HEAD"]), before);

    // The other direction: a run during a pull.
    let mut state = state_for(dir);
    act(&mut state, Action::GitToggle);
    let pull = update(&mut state, Action::GitPull);
    assert_eq!(pull.effects.len(), 1);
    for action in [Action::Run, Action::NewRequest, Action::DeleteItem] {
        state.status = None;
        let refused = update(&mut state, action);
        assert!(refused.effects.is_empty());
        assert!(state.overlay.is_none());
        assert_eq!(
            state.status.as_ref().unwrap().message.key,
            "tui.notice.refused_git"
        );
    }
}

/// Opens the request and changes its target with the keys.
async fn edit_the_target(user: &User, text: &str) {
    user.key(KeyCode::Enter);
    user.sees("https://fake.test").await;
    user.key(KeyCode::Enter);
    user.key(KeyCode::End);
    user.typed(text);
    user.key(KeyCode::Enter);
    user.sees(text).await;
}

#[test]
fn a_pull_with_unsaved_edits_asks_first() {
    let (local, remote) = shared();
    let dir = local.path();
    remote_change(remote.path(), &request("none"));
    let before = git(dir, &["rev-parse", "HEAD"]);
    let mut screen = Screen::new(120, 30, saving_state(dir));
    screen.live(async |user| {
        edit_the_target(&user, "/edited").await;
        user.ctrl('g');
        user.sees("Branch: main").await;
        user.typed("p");
        user.sees("Unsaved edits").await;
        user.key(KeyCode::Esc);
        user.loses("Unsaved edits").await;
        assert_eq!(git(dir, &["rev-parse", "HEAD"]), before);
        // Discard, then the pull continues.
        user.typed("p");
        user.sees("Unsaved edits").await;
        user.key(KeyCode::Right);
        user.key(KeyCode::Enter);
        user.sees("The Git command pull finished.").await;
        assert_ne!(git(dir, &["rev-parse", "HEAD"]), before);
        assert_eq!(
            fs::read_to_string(dir.join("fake.yml")).unwrap(),
            request("none")
        );
    });
}

#[test]
fn a_pull_with_a_conflict_shows_the_files_in_their_group() {
    let (local, remote) = shared();
    let dir = local.path();
    remote_change(remote.path(), &request("none"));
    fs::write(dir.join("fake.yml"), request("text")).unwrap();
    git(dir, &["commit", "-q", "-am", "local change"]);
    // The merge of the pull needs an author.
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    let mut screen = Screen::new(120, 30, saving_state(dir));
    screen.live(async |user| {
        user.ctrl('g');
        user.sees("No changes.").await;
        user.typed("p");
        user.sees("Conflicts").await;
        user.sees("Resolve this file").await;
        user.key(KeyCode::Char(' '));
        user.sees("resolved with another Git tool").await;
    });
    assert!(git(dir, &["status", "--porcelain"]).starts_with("UU"));
}

#[test]
fn a_staged_file_outside_the_collection_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    let collection = dir.path().join("api");
    fs::create_dir(&collection).unwrap();
    fs::write(collection.join("opencollection.yml"), "info:\n  name: G\n").unwrap();
    fs::write(dir.path().join("notes.txt"), "outside\n").unwrap();
    git(dir.path(), &["add", "notes.txt"]);
    let mut screen = Screen::new(120, 30, state_for(&collection));
    screen.live(async |user| {
        user.ctrl('g');
        user.sees("notes.txt").await;
        user.sees("+outside").await;
    });
}

#[test]
fn a_missing_remote_branch_and_an_unavailable_remote_give_an_error() {
    let dir = repository();
    let mut state = state_for(dir.path());
    act(&mut state, Action::GitToggle);
    act(&mut state, Action::GitPush);
    let error = |state: &AppState| state.git.as_ref().unwrap().notice.clone().unwrap().key;
    assert_eq!(error(&state), "error.git.no_upstream");

    let (local, remote) = with_remote();
    drop(remote);
    let mut state = state_for(local.path());
    act(&mut state, Action::GitToggle);
    act(&mut state, Action::GitPush);
    assert_eq!(error(&state), "error.git.command_failed");
    assert!(state.git_action.is_none());
}

/// The program `git` is found with `PATH`, so this test starts itself again with an empty one.
#[test]
fn without_the_git_program_the_panel_says_so() {
    if std::env::var_os("APIMAN_NO_GIT").is_none() {
        let empty = tempfile::tempdir().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "without_the_git_program_the_panel_says_so"])
            .env("APIMAN_NO_GIT", "1")
            .env("PATH", empty.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("opencollection.yml"), "info:\n  name: N\n").unwrap();
    let mut screen = Screen::new(120, 30, state_for(dir.path()));
    screen.live(async |user| {
        user.ctrl('g');
        user.sees("The git program was not found.").await;
    });
}

#[cfg(unix)]
#[test]
fn each_choice_of_a_quit_during_a_push_does_what_it_says() {
    use apiman_tui::runtime::Exit;
    // Cancel keeps the workspace and the push. Stop ends both.
    let (local, _remote) = shared();
    slow_push(local.path());
    let mut screen = Screen::new(120, 30, saving_state(local.path()));
    let started = Instant::now();
    let summary = screen.live(async |user| {
        start_slow_push(&user, local.path()).await;
        user.ctrl('q');
        user.sees("Git action running").await;
        user.key(KeyCode::Esc);
        user.loses("Git action running").await;
        user.sees("Running push...").await;
        user.ctrl('q');
        user.sees("Git action running").await;
        user.key(KeyCode::Right);
        user.key(KeyCode::Enter);
        user.settle().await;
        // The answer Stop ends the loop, so this text is never read.
        user.typed("x");
    });
    assert_eq!(summary.exit, Exit::Quit);
    assert!(started.elapsed() < Duration::from_secs(15));

    // Wait lets the push end, and then the workspace closes.
    let (local, remote) = shared();
    fs::write(local.path().join("fake.yml"), request("text")).unwrap();
    git(local.path(), &["commit", "-q", "-am", "third"]);
    slow_push(local.path());
    let hook = local.path().join(".git/hooks/pre-push");
    fs::write(&hook, "#!/bin/sh\ntouch .git/push-started\nexec sleep 1\n").unwrap();
    let mut screen = Screen::new(120, 30, saving_state(local.path()));
    let summary = screen.live(async |user| {
        start_slow_push(&user, local.path()).await;
        user.ctrl('q');
        user.sees("Git action running").await;
        user.key(KeyCode::Enter);
        tokio::time::sleep(Duration::from_secs(3)).await;
    });
    assert_eq!(summary.exit, Exit::Quit);
    let count = git(remote.path(), &["rev-list", "--count", "main"]);
    assert_eq!(count.trim(), "3", "the push ended before the exit");
}

/// Right and left move a wide diff. The sign stays, and a secret stays masked at each position.
#[test]
fn a_wide_diff_moves_to_the_side_and_keeps_its_signs_and_masks() {
    let dir = repository();
    let wide = format!(
        "token: abcdefgh-secret\nbegin{} abcdefgh-secret end\n",
        " .".repeat(60)
    );
    fs::write(dir.path().join("wide.txt"), wide).unwrap();
    let mut state = state_for(dir.path());
    state.focus = Focus::Tree;
    let mut screen = Screen::new(100, 30, state);
    screen.live(async |user| {
        user.ctrl('g');
        user.sees("wide.txt").await;
        while !user.text().contains("> wide.txt") {
            user.key(KeyCode::Down);
            user.settle().await;
        }
        user.sees("+begin").await;
        for _ in 0..8 {
            user.key(KeyCode::Right);
            user.settle().await;
            assert!(!user.text().contains("secret"), "{}", user.text());
        }
        user.sees("[REDACTED]").await;
        let text = user.text();
        assert!(text.contains(" end"), "{text}");
        let row = text.lines().find(|row| row.contains(" end")).unwrap();
        assert!(row.contains("+") && row.contains("[REDACTED] end"), "{row}");
        for _ in 0..8 {
            user.typed("h");
        }
        user.sees("+begin").await;
        // Another file starts at its first column.
        user.key(KeyCode::Right);
        user.loses("+begin").await;
        user.key(KeyCode::Up);
        user.key(KeyCode::Down);
        user.sees("+begin").await;
    });
}
