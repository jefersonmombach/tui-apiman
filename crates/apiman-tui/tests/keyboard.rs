//! Each task with the keyboard only (SC-002, FR-026 to FR-028, FR-031, FR-078). The live tests use
//! the real event loop and its background tasks.

mod support;

use std::fs;
use std::sync::Arc;

use apiman_core::protocol::ProtocolKind;
use apiman_tui::app::{Action, AppState, Focus, Overlay};
use apiman_tui::clipboard::{Environment, Method, Wrap};
use apiman_tui::input::keys::{BINDINGS, Context};
use apiman_tui::preferences::ClipboardMode;
use crossterm::event::{KeyCode, KeyModifiers};
use support::places::{requests, scanned};
use support::{Screen, User, fake};

/// True for an action that a user does with a key. The match has no default, so a new action
/// needs a decision here.
fn needs_a_key(action: &Action) -> bool {
    match action {
        Action::Quit
        | Action::NextPanel
        | Action::PreviousPanel
        | Action::CloseOverlay
        | Action::OpenOverlay(_)
        | Action::DialogMove(_)
        | Action::DialogConfirm
        | Action::FormMove(_)
        | Action::FormChange
        | Action::FormSave
        | Action::TreeMove(_)
        | Action::TreePage(_)
        | Action::TreeHome
        | Action::TreeEnd
        | Action::TreeActivate
        | Action::TreeSetOpen(_)
        | Action::TreeResize(_)
        | Action::ToggleTree
        | Action::FindOpen
        | Action::Text(_)
        | Action::TextConfirm
        | Action::TabMove(_)
        | Action::EditorMove(_)
        | Action::EditorPage(_)
        | Action::EditorPart(_)
        | Action::EditorActivate
        | Action::EditorChange
        | Action::EditorAdd
        | Action::EditorRemove
        | Action::EditorClear
        | Action::EditorDiscard
        | Action::Save
        | Action::Reload
        | Action::OpenCollection
        | Action::NewCollection
        | Action::NewRequest
        | Action::NewFolder
        | Action::RenameItem
        | Action::DeleteItem
        | Action::FolderSettings
        | Action::CollectionSettings
        | Action::Token(_)
        | Action::SignInCopy
        | Action::SignInConfirm
        | Action::SignInCancel
        | Action::SignInScroll(_)
        | Action::OpenEnvironment
        | Action::Reveal
        | Action::Send
        | Action::Run
        | Action::CancelRun
        | Action::ResponseTab(_)
        | Action::ResponseSide(_)
        | Action::ResponseMove(_)
        | Action::ResponsePage(_)
        | Action::ResponseList
        | Action::ResponseOpen
        | Action::ResponseMode
        | Action::ResponseSearch
        | Action::ResponseMatch(_)
        | Action::ResponseHome
        | Action::ResponseEnd
        | Action::Copy
        | Action::CopyRows
        | Action::ExternalEdit
        | Action::GitToggle
        | Action::GitRefresh
        | Action::GitMove(_)
        | Action::GitStage
        | Action::GitEdit
        | Action::GitCommit
        | Action::GitPull
        | Action::GitPush
        | Action::GitSide(_)
        | Action::GitPage(_)
        | Action::HelpMove(_)
        | Action::HelpPage(_) => true,
        // The terminal, the workspace, or the mouse does these. Each click has a key that does the
        // same: the arrows and Enter.
        Action::Resize
        | Action::Tick
        | Action::OpenDialog(_)
        | Action::PreferencesSaved(_)
        | Action::Files(_)
        | Action::OpenRequest(_)
        | Action::OpenSettings(_)
        | Action::TokenClick(_)
        | Action::GitSelect(_)
        | Action::GitScroll(_)
        | Action::ExternalEdited { .. }
        | Action::FocusPanel(_)
        | Action::TreeClick(_)
        | Action::ResponseTabAt(_)
        | Action::ResponseRow(_)
        | Action::DialogChoose(_)
        | Action::EditorClick { .. }
        | Action::Task { .. } => false,
    }
}

/// The name of the variant, without its values.
fn name(action: &Action) -> String {
    let text = format!("{action:?}");
    text.split(['(', ' ']).next().unwrap().to_owned()
}

#[test]
fn each_action_of_the_user_has_a_key_and_a_help_text() {
    let catalog = apiman_core::i18n::I18nCatalog::english();
    let bound: Vec<String> = BINDINGS
        .iter()
        .map(|binding| name(&binding.command.action()))
        .collect();
    for binding in BINDINGS {
        assert!(needs_a_key(&binding.command.action()), "{binding:?}");
        assert!(!catalog.get(binding.help_key).is_empty());
        assert_ne!(catalog.get(binding.help_key), binding.help_key);
    }
    // The source of the actions gives the names, so an action without a key is found.
    let source = include_str!("keyboard.rs");
    let list = source
        .split("match action {")
        .nth(1)
        .and_then(|rest| rest.split("=> true").next())
        .unwrap();
    let names: Vec<&str> = list
        .split("Action::")
        .skip(1)
        .map(|part| part.split(['(', ' ', '\n']).next().unwrap())
        .collect();
    assert!(names.len() > 60, "{names:?}");
    for wanted in names {
        assert!(
            bound.iter().any(|name| name == wanted),
            "{wanted} has no key"
        );
    }
}

#[test]
fn each_overlay_opens_with_a_key() {
    for overlay in [Overlay::Help, Overlay::Preferences, Overlay::LogViewer] {
        let opens = |action: Action| matches!(action, Action::OpenOverlay(open) if open == overlay);
        assert!(
            BINDINGS.iter().any(|b| opens(b.command.action())),
            "{overlay:?}"
        );
    }
    assert!(BINDINGS.iter().any(|b| b.context == Context::Name));
}

/// A collection whose requests have the built-in kind, because a save writes only those.
fn saving(files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
    let (dir, _) = requests(&[]);
    for (name, mode) in files {
        fs::write(dir.path().join(name), fake::request_text_as("http", mode)).unwrap();
    }
    let mut state = scanned(dir.path());
    state.registry = Arc::new(fake::registry_for(ProtocolKind::HTTP));
    (dir, state)
}

#[test]
fn the_keys_browse_edit_and_save() {
    let (dir, state) = saving(&[("fake.yml", "json")]);
    let file = dir.path().join("fake.yml");
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.key(KeyCode::Enter);
        user.sees("╔ Fake").await;
        // The target, and then the list of headers.
        user.key(KeyCode::Enter);
        user.key(KeyCode::Home);
        user.key(KeyCode::Delete);
        user.typed("H");
        user.key(KeyCode::Esc);
        user.sees("Https://fake.test").await;
        user.sees("Fake *").await;
        user.typed("jjj");
        user.typed("a");
        user.typed("X-One");
        user.key(KeyCode::Enter);
        user.typed("1");
        user.key(KeyCode::Enter);
        user.sees("X-One: 1").await;
        user.typed("a");
        user.typed("X-Two");
        user.key(KeyCode::Enter);
        user.typed("2");
        user.key(KeyCode::Enter);
        user.sees("X-Two: 2").await;
        // Left goes to the name, then to the choice of the entry, and Space disables the entry.
        user.key(KeyCode::Left);
        user.key(KeyCode::Left);
        user.key(KeyCode::Enter);
        user.sees(">* alpha").await;
        user.key(KeyCode::Down);
        user.sees(">  beta").await;
        user.key(KeyCode::Enter);
        user.sees("beta X-Two").await;
        user.key(KeyCode::Char(' '));
        user.sees("off").await;
        user.key(KeyCode::Up);
        user.typed("d");
        user.loses("X-One").await;

        // The text with more lines is on the other tab.
        user.typed("]");
        user.sees("tui.field.pay").await;
        user.key(KeyCode::Down);
        user.key(KeyCode::Enter);
        user.key(KeyCode::End);
        user.key(KeyCode::Enter);
        user.typed("second");
        user.key(KeyCode::Up);
        user.key(KeyCode::Home);
        user.typed("the ");
        user.sees("the body").await;
        user.key(KeyCode::Esc);
        user.ctrl('s');
        user.sees("The request is saved.").await;
        user.loses("Fake *").await;
    });
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("target: Https://fake.test"), "{text}");
    assert!(text.contains("X-Two") && !text.contains("X-One"), "{text}");
    assert!(
        text.contains("the body") && text.contains("second"),
        "{text}"
    );
}

#[test]
fn the_keys_create_rename_find_and_delete() {
    let (dir, state) = saving(&[("fake.yml", "json")]);
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.typed("A");
        user.sees("New folder").await;
        user.typed("Group");
        user.key(KeyCode::Enter);
        user.sees("▸ Group").await;
        user.typed("a");
        user.sees("New request").await;
        user.typed("Inner");
        user.key(KeyCode::Enter);
        user.sees("• Inner").await;
        user.key(KeyCode::BackTab);
        user.settle().await;
        while !user.text().contains("╔ Collection") {
            user.key(KeyCode::Tab);
            user.settle().await;
        }
        user.key(KeyCode::Home);
        user.typed("/fak");
        user.settle().await;
        user.key(KeyCode::Enter);
        user.key(KeyCode::F(2));
        user.sees("Rename").await;
        for _ in 0..4 {
            user.key(KeyCode::Backspace);
        }
        user.typed("Other");
        user.key(KeyCode::Enter);
        // The prompt shows the name too, so wait for the end of the job.
        user.sees("The item is renamed.").await;
        user.typed("d");
        user.sees("Delete the selected item?").await;
        user.key(KeyCode::BackTab);
        user.key(KeyCode::Enter);
        user.sees("The item is deleted.").await;
    });
    let group = fs::read_dir(dir.path()).unwrap().filter_map(|entry| {
        let entry = entry.unwrap();
        entry.path().is_dir().then(|| entry.path())
    });
    let group: Vec<_> = group.collect();
    assert_eq!(group.len(), 1);
    assert!(fs::read_dir(&group[0]).unwrap().count() >= 1);
    assert_eq!(requests_at_root(&dir), 0);
}

fn requests_at_root(dir: &tempfile::TempDir) -> usize {
    let files = fs::read_dir(dir.path()).unwrap();
    files
        .filter(|entry| {
            let path = entry.as_ref().unwrap().path();
            path.is_file() && !path.ends_with("opencollection.yml")
        })
        .count()
}

#[test]
fn the_keys_open_and_close_each_window() {
    let (_dir, state) = requests(&[("a.yml", "fast")]);
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        // Terminals send `?` with Shift or without it.
        for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
            let key = apiman_tui::input::Input::Key(KeyCode::Char('?'), modifiers);
            user.input(key);
            user.sees("╔ Help").await;
            user.typed("G");
            user.sees("╔ Help").await;
            user.key(KeyCode::Esc);
            user.loses("╔ Help").await;
        }
        for (key, title) in [
            (KeyCode::F(8), "Log"),
            (KeyCode::F(9), "Preferences"),
            (KeyCode::F(4), "╔ Environment"),
        ] {
            user.key(key);
            user.sees(title).await;
            user.key(KeyCode::Esc);
            user.loses("Close").await;
        }
        user.ctrl('t');
        user.loses("Collection ═").await;
        user.ctrl('t');
        user.sees("Collection").await;
        user.ctrl('o');
        user.sees("folder").await;
        user.key(KeyCode::Esc);
    });
    assert!(screen.state.overlay.is_none());
}

/// Shift+Tab comes as `BackTab`, with Shift or without it.
#[test]
fn shift_tab_goes_to_the_previous_panel_in_each_terminal() {
    let (_dir, state) = requests(&[]);
    let mut screen = Screen::new(120, 34, state);
    let key = |modifiers| apiman_tui::input::Input::Key(KeyCode::BackTab, modifiers);
    screen.drive(vec![key(KeyModifiers::NONE)]);
    assert_eq!(screen.state.focus, Focus::Response);
    screen.drive(vec![key(KeyModifiers::SHIFT)]);
    assert_eq!(screen.state.focus, Focus::Editor);
}

/// Opens the request and copies with the key `y` in each place.
async fn copies(user: &User) {
    user.key(KeyCode::Enter);
    user.sees("╔ Fake").await;
    user.key(KeyCode::Down);
    user.typed("y");
    user.sees("Copied. The text contains a secret").await;
    user.key(KeyCode::F(5));
    user.sees("token=[REDACTED]").await;
    user.key(KeyCode::Tab);
    user.typed("y");
    user.typed("Y");
    user.typed("[");
    user.sees("authorization: [REDACTED]").await;
    user.typed("y");
    user.settle().await;
    assert!(!user.text().contains("secret-token"));
    assert!(!user.text().contains("abc123"));
}

#[test]
fn each_copy_writes_the_real_value_one_time() {
    let full = "first line\ntoken=secret-token\nlast line";
    let expected = ["secret-token", full, full, "authorization: Bearer abc123"];
    for (mode, method) in [
        (ClipboardMode::Osc52, Method::Osc52(Wrap::Plain)),
        (ClipboardMode::Native, Method::Native),
    ] {
        let (_dir, mut state) = requests(&[("a.yml", "echo")]);
        state.preferences.clipboard = mode;
        state.clipboard_env = Environment::default();
        let mut screen = Screen::new(120, 34, state);
        screen.live(async |user| copies(&user).await);
        let written = &screen.clipboard.0;
        let texts: Vec<&str> = written.iter().map(|copy| &*copy.text).collect();
        assert_eq!(texts, expected);
        assert!(written.iter().all(|copy| copy.method == method));
    }
}

#[test]
fn a_copy_above_the_limit_writes_nothing() {
    // 80 KiB is above the limit of the terminal sequence. The body is on disk or in RAM.
    for ram_limit in [1024, 1024 * 1024] {
        let (_dir, mut state) = requests(&[("a.yml", "size-80")]);
        let tmp = tempfile::tempdir().unwrap();
        state.options.temp_dir = Some(tmp.path().to_path_buf());
        state.options.ram_limit = ram_limit;
        state.preferences.ram_limit = ram_limit;
        state.preferences.clipboard = ClipboardMode::Osc52;
        state.clipboard_env = Environment::default();
        let mut screen = Screen::new(120, 34, state);
        screen.live(async |user| {
            user.key(KeyCode::F(6));
            user.sees("xxxx").await;
            user.key(KeyCode::Tab);
            user.key(KeyCode::Tab);
            user.typed("y");
            user.sees("too large for the clipboard").await;
        });
        assert!(screen.clipboard.0.is_empty());

        // The native clipboard takes it, also from the disk.
        screen.state.preferences.clipboard = ClipboardMode::Native;
        screen.live(async |user| {
            user.typed("y");
            user.sees("Copied.").await;
        });
        assert_eq!(screen.clipboard.0.len(), 1);
        assert_eq!(screen.clipboard.0[0].text.len(), 80 * 1024);
    }
}

#[test]
fn the_preferences_open_the_list_of_their_values() {
    let (_dir, state) = requests(&[]);
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.key(KeyCode::F(9));
        user.sees("English ▾").await;
        user.key(KeyCode::Enter);
        user.sees(">* English").await;
        user.sees("Português (Brasil)").await;
        user.sees("Español").await;
        // Escape closes the list only.
        user.key(KeyCode::Down);
        user.key(KeyCode::Esc);
        user.loses("Español").await;
        user.sees("English ▾").await;
        // The clipboard, with Space.
        user.key(KeyCode::Down);
        user.key(KeyCode::Char(' '));
        user.sees(">* auto").await;
        user.key(KeyCode::Down);
        user.key(KeyCode::Down);
        user.key(KeyCode::Enter);
        user.sees("osc52 ▾").await;
        // A row that is on or off has no list.
        user.key(KeyCode::Down);
        user.key(KeyCode::Enter);
        user.sees("off").await;
        // The mouse: the row opens the list, and a click selects.
        user.click("10 MiB ▾");
        user.sees(">* 10 MiB").await;
        user.click("50 MiB");
        user.sees("50 MiB ▾").await;
        user.click("50 MiB ▾");
        user.sees(">* 50 MiB").await;
        user.click("Collection");
        user.loses(">* 50 MiB").await;
        user.sees("50 MiB ▾").await;
    });
    assert_eq!(screen.state.overlay, Some(Overlay::Preferences));
    let draft = screen.state.preferences_draft.as_ref().unwrap();
    assert_eq!(draft.language(), "en");
    assert_eq!(draft.clipboard, ClipboardMode::Osc52);
    assert_eq!(draft.ram_limit, 50 * 1024 * 1024);
    assert!(!draft.color);
    // Nothing applies before the save.
    assert!(screen.state.preferences.color);
}
