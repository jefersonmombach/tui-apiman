//! The collection tree state (data-model.md "TreeState"). The fixtures are real scans, and the
//! fixture files contain a protocol name, so this test lives outside the crate source.

use std::fs;
use std::path::{Path, PathBuf};

use apiman_core::collection::{Collection, PathAccess};
use apiman_tui::app::tree::{MAX_WIDTH, MIN_WIDTH, TreeState};

const REQUEST: &str =
    "info:\n  name: x\n  type: http\n\nhttp:\n  method: GET\n  url: https://a.test\n";

/// A scan of a small collection: the folder `users` with one request, and one request at
/// the root. The directory must live as long as the scan.
fn sample() -> (tempfile::TempDir, Collection) {
    let dir = tempfile::tempdir().unwrap();
    let request = "info:\n  name: x\n  type: http\n\nhttp:\n  method: GET\n  url: https://a.test\n";
    fs::write(dir.path().join("opencollection.yml"), "info:\n  name: S\n").unwrap();
    fs::create_dir(dir.path().join("users")).unwrap();
    fs::write(dir.path().join("users/a.yml"), request).unwrap();
    fs::write(dir.path().join("root.yml"), request).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    (dir, collection)
}

#[test]
fn folders_show_their_children_only_when_open() {
    let (_dir, collection) = sample();
    let mut tree = TreeState::new(collection.items());
    assert_eq!(tree.rows.len(), 3);
    assert!(tree.set_open(&PathBuf::from("users"), true));
    tree.rebuild(collection.items());
    assert_eq!(tree.rows.len(), 4);
    let child = tree
        .rows
        .iter()
        .find(|row| row.path.as_path() == Path::new("users/a.yml"))
        .unwrap();
    assert_eq!(child.depth, 2);
    let folder = tree
        .rows
        .iter()
        .find(|row| row.path.as_path() == Path::new("users"))
        .unwrap();
    assert!(folder.open);
}

#[test]
fn the_root_is_the_first_row_and_never_closes() {
    let (_dir, collection) = sample();
    let mut tree = TreeState::new(collection.items());
    assert!(tree.rows[0].is_root() && tree.rows[0].open);
    assert!(!tree.set_open(&PathBuf::new(), false));
    tree.rebuild(collection.items());
    assert_eq!(tree.rows.len(), 3);
}

#[test]
fn a_request_at_the_start_is_selected_first() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.yml"), REQUEST).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let tree = TreeState::new(collection.items());
    assert_eq!(tree.selected, Some(PathBuf::from("a.yml")));
}

#[test]
fn a_collection_without_items_has_no_rows() {
    let dir = tempfile::tempdir().unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let tree = TreeState::new(collection.items());
    assert!(tree.rows.is_empty() && tree.selected.is_none());
}

#[test]
fn a_request_cannot_be_opened_as_a_folder() {
    let (_dir, collection) = sample();
    let mut tree = TreeState::new(collection.items());
    assert!(!tree.set_open(&PathBuf::from("root.yml"), true));
}

#[test]
fn the_selection_moves_and_stops_at_the_ends() {
    let (_dir, collection) = sample();
    let mut tree = TreeState::new(collection.items());
    tree.move_by(5);
    assert_eq!(tree.selected_index(), Some(2));
    tree.move_by(-9);
    assert_eq!(tree.selected_index(), Some(0));
    tree.end();
    assert_eq!(tree.selected_index(), Some(2));
    tree.home();
    assert_eq!(tree.selected_index(), Some(0));
}

#[test]
fn a_vanished_selection_moves_to_the_row_above() {
    let (dir, collection) = sample();
    let mut tree = TreeState::new(collection.items());
    tree.end();
    fs::remove_file(dir.path().join("root.yml")).unwrap();
    let fresh = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    tree.rebuild(fresh.items());
    assert_eq!(tree.selected, Some(PathBuf::from("users")));
}

#[test]
fn the_width_stays_inside_its_limits() {
    let (_dir, collection) = sample();
    let mut tree = TreeState::new(collection.items());
    tree.resize(-100);
    assert_eq!(tree.width, MIN_WIDTH);
    tree.resize(1000);
    assert_eq!(tree.width, MAX_WIDTH);
}

#[test]
fn the_expanded_folders_survive_a_rebuild() {
    let (_dir, collection) = sample();
    let mut tree = TreeState::new(collection.items());
    tree.set_open(&PathBuf::from("users"), true);
    tree.rebuild(collection.items());
    tree.rebuild(collection.items());
    assert_eq!(tree.rows.len(), 4);
}

mod keys {
    use std::sync::Arc;

    use apiman_tui::app::{Action, AppState, Effect, Focus, TextEdit, Workspace, update};
    use apiman_tui::input::Input;
    use apiman_tui::input::keys::{Command, Context, find};
    use apiman_tui::preferences::Preferences;
    use crossterm::event::{KeyCode, KeyModifiers};

    use super::*;

    fn workspace_state(names: &[&str]) -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("opencollection.yml"), "info:\n  name: S\n").unwrap();
        fs::create_dir(dir.path().join("users")).unwrap();
        for name in names {
            // The tree shows the name of the request, so each one gets its own name.
            let text = REQUEST.replace("name: x", &format!("name: {name}"));
            fs::write(dir.path().join(name), text).unwrap();
        }
        let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
        let mut state = AppState::new(Preferences::default());
        state.workspace = Some(Workspace::new(Arc::new(collection), None));
        state.focus = Focus::Tree;
        (dir, state)
    }

    #[test]
    fn the_tree_keys_belong_to_the_tree_panel() {
        assert_eq!(
            find(
                KeyCode::Down,
                KeyModifiers::NONE,
                &[Context::Panel(Focus::Tree)]
            ),
            Some(Command::TreeDown)
        );
        assert_eq!(
            find(
                KeyCode::Down,
                KeyModifiers::NONE,
                &[Context::Panel(Focus::Response)]
            ),
            Some(Command::ResponseMove(1))
        );
        assert_eq!(
            find(
                KeyCode::Char('/'),
                KeyModifiers::NONE,
                &[Context::Panel(Focus::Tree)]
            ),
            Some(Command::TreeFind)
        );
    }

    #[test]
    fn enter_opens_a_request_and_a_folder_opens_in_place() {
        let (_dir, mut state) = workspace_state(&["a.yml"]);
        select(&mut state, "users");
        update(&mut state, Action::TreeActivate);
        let folder = state
            .workspace
            .as_ref()
            .unwrap()
            .tree
            .rows
            .iter()
            .find(|row| row.path == Path::new("users"))
            .unwrap();
        assert!(folder.open);
        select(&mut state, "users");
        update(&mut state, Action::TreeActivate);
        select(&mut state, "a.yml");
        let result = update(&mut state, Action::TreeActivate);
        assert!(matches!(result.effects.as_slice(), [Effect::Open(_)]));
    }

    fn select(state: &mut AppState, name: &str) {
        let tree = &mut state.workspace.as_mut().unwrap().tree;
        tree.selected = Some(PathBuf::from(name));
    }

    #[test]
    fn the_find_box_selects_the_first_match_and_escape_closes_it_first() {
        let (_dir, mut state) = workspace_state(&["alpha.yml", "beta.yml"]);
        update(&mut state, Action::FindOpen);
        for character in "BET".chars() {
            update(&mut state, Action::Text(TextEdit::Insert(character)));
        }
        let tree = &state.workspace.as_ref().unwrap().tree;
        assert_eq!(tree.selected, Some(PathBuf::from("beta.yml")));
        // The first Escape closes the find box and keeps the overlay state.
        update(&mut state, Action::CloseOverlay);
        assert!(state.workspace.as_ref().unwrap().tree.find.is_none());
    }

    #[test]
    fn the_tree_hides_and_the_focus_moves_to_the_editor() {
        let (_dir, mut state) = workspace_state(&[]);
        update(&mut state, Action::ToggleTree);
        assert!(!state.workspace.as_ref().unwrap().tree.visible);
        assert_eq!(state.focus, Focus::Editor);
        update(&mut state, Action::ToggleTree);
        assert!(state.workspace.as_ref().unwrap().tree.visible);
    }

    #[test]
    fn the_width_keys_change_the_width_inside_its_limits() {
        let (_dir, mut state) = workspace_state(&[]);
        let before = state.workspace.as_ref().unwrap().tree.width;
        update(&mut state, Action::TreeResize(2));
        assert_eq!(state.workspace.as_ref().unwrap().tree.width, before + 2);
    }

    #[test]
    fn the_key_table_maps_the_find_box_to_text_commands() {
        let input = Input::Key(KeyCode::Char('x'), KeyModifiers::NONE);
        let routed = apiman_tui::input::route(&input, &[Context::TextField, Context::Global]);
        assert_eq!(routed, apiman_tui::input::Routed::Character('x'));
    }
}

#[test]
fn a_find_opens_the_folders_of_a_hidden_item_and_closes_them_for_another_text() {
    let (dir, _) = sample();
    let named = |name: &str| REQUEST.replace("name: x", &format!("name: {name}"));
    fs::create_dir(dir.path().join("users/admin")).unwrap();
    fs::write(dir.path().join("users/admin/new.yml"), named("Create user")).unwrap();
    fs::write(dir.path().join("root.yml"), named("Search")).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let items = collection.items();
    let mut tree = TreeState::new(items);
    assert_eq!(tree.rows.len(), 3);
    tree.select_matching(items, "create");
    let hidden = Path::new("users/admin/new.yml");
    assert_eq!(tree.selected.as_deref(), Some(hidden));
    assert_eq!(tree.selected_row().unwrap().depth, 3);
    // A visible row comes first, and the folders close again.
    tree.select_matching(items, "sea");
    assert_eq!(tree.selected.as_deref(), Some(Path::new("root.yml")));
    assert_eq!(tree.rows.len(), 3);
}
