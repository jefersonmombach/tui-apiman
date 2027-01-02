//! The places of the workspace: each panel, dialog, overlay, and text field with its own keys.

use std::fs;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_engine::report::Message;
use apiman_tui::app::sign_in::{Listening, SignInAttempt, SignInEvent};
use apiman_tui::app::{
    Action, AppState, Dialog, DialogKind, Effect, Focus, Overlay, Slot, TaskEvent, TaskKind,
    Workspace, update,
};
use apiman_tui::input::keys::Command;
use apiman_tui::preferences::Preferences;
use apiman_tui::tasks::files::execute_open;

use super::fake;

/// A collection with these requests of the fake protocol: the file name and the mode.
pub fn requests(files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Live\n",
    )
    .unwrap();
    for (name, mode) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, fake::request_text(mode)).unwrap();
    }
    let state = scanned(dir.path());
    (dir, state)
}

/// The state of a workspace that has read the collection in the directory.
pub fn scanned(dir: &std::path::Path) -> AppState {
    let collection = Collection::scan(dir, &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    state
}

/// A collection with one request and one folder.
pub fn state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Look\n",
    )
    .unwrap();
    fs::write(dir.path().join("fake.yml"), fake::request_text("fast")).unwrap();
    fs::create_dir(dir.path().join("users")).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    (dir, state)
}

pub fn open(state: &mut AppState) {
    let effects = update(state, Action::OpenRequest("fake.yml".into())).effects;
    let Some(Effect::Open(job)) = effects.into_iter().next() else {
        panic!("not an open job");
    };
    let generation = job.generation;
    let event = execute_open(&job);
    let kind = TaskKind::Open;
    update(
        state,
        Action::Task {
            kind,
            generation,
            event,
        },
    );
    state.focus = Focus::Editor;
}

/// A click on the row of a field.
pub fn click_field(field: usize) -> Action {
    Action::EditorClick {
        field,
        entry: None,
        part: apiman_tui::app::EntryPart::Value,
    }
}

/// The states of the workspace that have their own hints.
pub fn places() -> Vec<(&'static str, tempfile::TempDir, AppState)> {
    let mut places = Vec::new();
    let mut add = |name, change: &dyn Fn(&mut AppState)| {
        let (dir, mut state) = state();
        change(&mut state);
        places.push((name, dir, state));
    };
    add("tree", &|_| {});
    add("no collection", &|state| state.workspace = None);
    add("editor", &open);
    add("editor without a request", &|state| {
        state.focus = Focus::Editor;
    });
    add("edit", &|state| {
        open(state);
        update(state, click_field(1));
        assert!(
            state
                .workspace
                .as_ref()
                .unwrap()
                .open
                .as_ref()
                .unwrap()
                .input
                .is_some()
        );
    });
    add("choices", &|state| {
        open(state);
        update(state, Action::TabMove(1));
        update(state, Action::EditorActivate);
        assert_eq!(state.overlay, Some(Overlay::ChoiceList));
    });
    add("find", &|state| {
        update(state, Command::TreeFind.action());
    });
    add("git", &|state| {
        update(state, Action::GitToggle);
    });
    add("commit message", &|state| {
        update(state, Action::GitToggle);
        update(state, Action::GitEdit);
    });
    add("dialog", &|state| {
        state.dialog = Some(Dialog::new(DialogKind::UnsavedEdits));
        state.overlay = Some(Overlay::Confirmation);
    });
    add("name", &|state| {
        update(state, Action::NewRequest);
        assert_eq!(state.overlay, Some(Overlay::NameInput));
    });
    add("folder without a collection file", &|state| {
        let root = state
            .workspace
            .as_ref()
            .unwrap()
            .collection
            .root()
            .to_path_buf();
        fs::remove_file(root.join("opencollection.yml")).unwrap();
        *state = scanned(&root);
    });
    add("new collection", &|state| {
        update(state, Action::NewCollection);
        assert_eq!(state.overlay, Some(Overlay::NameInput));
    });
    add("help", &|state| state.overlay = Some(Overlay::Help));
    add("log", &|state| state.overlay = Some(Overlay::LogViewer));
    add("preferences", &|state| {
        update(state, Command::OpenPreferences.action());
        assert_eq!(state.overlay, Some(Overlay::Preferences));
    });
    add("preference choices", &|state| {
        update(state, Command::OpenPreferences.action());
        update(state, Command::FormChange.action());
        assert_eq!(state.overlay, Some(Overlay::ChoiceList));
    });
    places.extend(authorization_places());
    places
}

/// The places of the authorization: the tab of each grant type, the settings of a folder and of the
/// collection, the token, and the sign-in dialog (feature 006).
fn authorization_places() -> Vec<(&'static str, tempfile::TempDir, AppState)> {
    use super::identity::{self, collection, request, section};
    let client = "client_credentials";
    let settings = |name| {
        let section = section(2, client, &[]);
        format!("info:\n  name: {name}\n\nrequest:\n{section}")
    };
    let place = |name, flow, action, token| {
        let dir = collection(&[
            ("opencollection.yml", &settings("Sample")),
            ("users/folder.yml", &settings("Users")),
            ("a.yml", &request("a", &section(2, flow, &[]))),
        ]);
        let (mut state, _) = identity::state(dir.path());
        identity::open(&mut state, action, token);
        (name, dir, state)
    };
    let a = || Action::OpenRequest("a.yml".into());
    let settings = |path: &str| Action::OpenSettings(path.into());
    let code = "authorization_code";
    let mut places = vec![
        place("client credentials", client, a(), false),
        place("authorization code", code, a(), false),
        place(
            "password credentials",
            "resource_owner_password_credentials",
            a(),
            false,
        ),
        {
            let (name, dir, mut state) = place("token", client, a(), true);
            update(&mut state, Action::EditorMove(isize::MAX));
            (name, dir, state)
        },
        place("folder settings", client, settings("users"), false),
        place("collection settings", client, settings(""), false),
    ];
    for listening in [
        Listening::Waiting,
        Listening::External,
        Listening::PortInUse,
    ] {
        let (_, dir, mut state) = place("", code, a(), false);
        show_sign_in(&mut state, listening);
        places.push(("sign-in", dir, state));
    }
    places
}

/// Opens the sign-in dialog with an address of three rows and an error.
pub fn show_sign_in(state: &mut AppState, listening: Listening) {
    let address = format!("https://id.test/authorize?scope={}", "a".repeat(190));
    let (answers, _) = tokio::sync::mpsc::unbounded_channel();
    let attempt = SignInAttempt::new(
        address.clone(),
        address,
        "http://127.0.0.1:8765/callback".to_owned(),
        listening,
        answers,
    );
    let generation = state.begin_task(TaskKind::Token);
    let error = Message::new("error.oauth2.state_mismatch", Vec::new());
    for event in [
        SignInEvent::Started(Slot::new(attempt)),
        SignInEvent::Rejected(error),
    ] {
        let event = TaskEvent::SignIn(event);
        let kind = TaskKind::Token;
        update(
            state,
            Action::Task {
                kind,
                generation,
                event,
            },
        );
    }
    assert_eq!(state.overlay, Some(Overlay::SignIn));
}
