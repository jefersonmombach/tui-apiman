//! Create, rename, and delete of the items of the collection (FR-014, FR-095 to FR-098). The file
//! work runs in a job. This module keeps the prompts and the state around it.

use std::path::{Path, PathBuf};

use apiman_core::collection::{IndexItem, ItemKind, file_stem};
use apiman_core::protocol::ProtocolKind;
use apiman_engine::report::Message;

use super::action::Action;
use super::dialog::{Dialog, DialogKind};
use super::document::OpenDocument;
use super::state::{AppState, Focus, Overlay, Work};
use super::update;
use super::update::Update;
use crate::input::text_input::TextInput;
use crate::log::Level;
use crate::tasks::Operation;

/// What the name prompt makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameAction {
    NewRequest,
    NewFolder,
    /// The text of the prompt is the path of the folder, not a name.
    NewCollection,
    Rename {
        from: PathBuf,
    },
}

/// The name prompt. It stays open until the job succeeds, so an error keeps the typed name.
#[derive(Debug)]
pub struct NameDraft {
    pub action: NameAction,
    /// The folder that gets the new item, relative to the collection root.
    pub parent: PathBuf,
    /// The index of the protocol of a new request, in `kinds`.
    pub protocol: usize,
    pub input: TextInput,
    /// True while the job runs.
    pub pending: bool,
}

/// The protocols that a new request can use, in the order of the registry.
pub fn kinds(state: &AppState) -> Vec<ProtocolKind> {
    state
        .registry
        .descriptors()
        .iter()
        .map(|descriptor| descriptor.kind())
        .collect()
}

/// The selected row as its path and kind.
fn selected(state: &AppState) -> Option<(PathBuf, ItemKind)> {
    let row = state.workspace.as_ref()?.tree.selected_row()?;
    Some((row.path.clone(), row.kind))
}

/// The selected item for a rename or a delete. The root is not an item, so it gives a message.
fn selected_item(state: &mut AppState, result: &mut Update) -> Option<(PathBuf, ItemKind)> {
    let item = selected(state)?;
    if item.0.as_os_str().is_empty() {
        let message = Message::new("tui.notice.root_selected", Vec::new());
        state.set_status(Level::Warning, message);
        result.changed = true;
        return None;
    }
    Some(item)
}

/// The folder that a new item goes into: the selected folder or root, or the folder of the selected
/// request. Without a selection the root gets it.
fn target_folder(state: &AppState) -> PathBuf {
    match selected(state) {
        Some((path, ItemKind::Folder)) => path,
        Some((path, _)) => path.parent().map(Path::to_path_buf).unwrap_or_default(),
        None => PathBuf::new(),
    }
}

/// Opens the name prompt for the action. It refuses while a job runs.
fn open_name(
    state: &mut AppState,
    result: &mut Update,
    action: NameAction,
    parent: PathBuf,
    initial: &str,
) {
    result.changed = true;
    if let Some(refusal) = state.refusal(Work::Change) {
        state.set_status(Level::Warning, refusal);
        return;
    }
    if state.workspace.is_none() {
        // Without a collection there is no folder to create in. Say so, so the key is not silent.
        state.set_status(
            Level::Error,
            Message::new(
                "tui.error.create_without_collection",
                vec![(
                    "key",
                    crate::render::hints::key_of(crate::input::keys::Command::OpenCollection),
                )],
            ),
        );
        return;
    }
    if action == NameAction::NewRequest && kinds(state).is_empty() {
        state.set_status(
            Level::Error,
            Message::new("tui.error.no_protocol", Vec::new()),
        );
        return;
    }
    state.name_draft = Some(NameDraft {
        action,
        parent,
        protocol: 0,
        input: TextInput::with_text(initial, true, false),
        pending: false,
    });
    state.dialog = None;
    state.overlay = Some(Overlay::NameInput);
}

/// Opens the prompt for a new request in the target folder. The new request replaces the open one
/// in the editor, so the prompt for unsaved edits comes first (FR-014).
pub fn new_request(state: &mut AppState, result: &mut Update) {
    let allowed = state.workspace.is_some() && state.refusal(Work::Change).is_none();
    if allowed && super::edits::must_wait(state, result, Action::NewRequest) {
        return;
    }
    let parent = target_folder(state);
    open_name(state, result, NameAction::NewRequest, parent, "");
}

/// Opens the prompt for a new folder in the target folder.
pub fn new_folder(state: &mut AppState, result: &mut Update) {
    let parent = target_folder(state);
    open_name(state, result, NameAction::NewFolder, parent, "");
}

/// Opens the prompt for a new collection (FR-120). An open folder without a collection file is the
/// first proposal, so Enter makes it a collection. In other cases the user adds a folder name to
/// the folder around the open collection. Unsaved edits open their own prompt first (FR-014).
pub fn new_collection(state: &mut AppState, result: &mut Update) {
    result.changed = true;
    if let Some(refusal) = state.refusal(Work::Reload) {
        state.set_status(Level::Warning, refusal);
        return;
    }
    if super::edits::must_wait(state, result, Action::NewCollection) {
        return;
    }
    let collection = state.workspace.as_ref().map(|w| &w.collection);
    let path = match collection {
        Some(open) if !open.has_file() => open.root().to_path_buf(),
        // The empty name gives the path a separator at its end.
        Some(open) => open.root().parent().unwrap_or(open.root()).join(""),
        None => std::env::current_dir().unwrap_or_default(),
    };
    state.name_draft = Some(NameDraft {
        action: NameAction::NewCollection,
        parent: PathBuf::new(),
        protocol: 0,
        input: TextInput::with_text(&path.display().to_string(), true, false),
        pending: false,
    });
    state.dialog = None;
    state.overlay = Some(Overlay::NameInput);
}

/// Opens the prompt to rename the selected item. It starts with the current name.
pub fn rename(state: &mut AppState, result: &mut Update) {
    let Some((path, kind)) = selected_item(state, result) else {
        return;
    };
    let initial = match kind {
        ItemKind::Folder => path.file_name(),
        _ => path.file_stem(),
    }
    .map(|name| name.to_string_lossy().into_owned())
    .unwrap_or_default();
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    open_name(
        state,
        result,
        NameAction::Rename { from: path },
        parent,
        &initial,
    );
}

/// Checks the name and starts the job. An invalid name keeps the prompt open with the error.
pub fn submit(state: &mut AppState, result: &mut Update) {
    result.changed = true;
    let Some(draft) = state.name_draft.as_ref() else {
        return;
    };
    if draft.pending {
        return;
    }
    let name = draft.input.text();
    let folder = draft.action == NameAction::NewCollection && !name.trim().is_empty();
    if !folder && let Err(error) = file_stem(&name) {
        state.set_status(Level::Error, Message::new(error.key(), error.args()));
        return;
    }
    let parent = (!draft.parent.as_os_str().is_empty()).then(|| draft.parent.clone());
    let operation = match &draft.action {
        NameAction::NewRequest => {
            let Some(protocol) = kinds(state).get(draft.protocol).cloned() else {
                return;
            };
            Operation::CreateRequest {
                parent,
                name,
                protocol,
            }
        }
        NameAction::NewFolder => Operation::CreateFolder { parent, name },
        NameAction::NewCollection => Operation::CreateCollection {
            path: PathBuf::from(name.trim()),
        },
        NameAction::Rename { from } => Operation::Rename {
            path: from.clone(),
            name,
            allow_comment_loss: false,
            collection_comment_loss: false,
        },
    };
    let inner = update(state, Action::Files(operation));
    if !inner.effects.is_empty() {
        result.effects.extend(inner.effects);
        if let Some(draft) = state.name_draft.as_mut() {
            draft.pending = true;
        }
    }
}

/// Moves the protocol of a new request. Other prompts have no protocol.
pub fn cycle_protocol(state: &mut AppState, delta: isize, result: &mut Update) {
    result.changed = true;
    let count = kinds(state).len();
    if count == 0 {
        return;
    }
    if let Some(draft) = state.name_draft.as_mut()
        && draft.action == NameAction::NewRequest
    {
        let next = (draft.protocol as isize + delta).rem_euclid(count as isize);
        draft.protocol = next as usize;
    }
}

/// The item of the index at this path, found at any depth.
fn item_at<'a>(items: &'a [IndexItem], path: &Path) -> Option<&'a IndexItem> {
    items.iter().find_map(|item| {
        if item.path.as_path() == path {
            Some(item)
        } else {
            item_at(&item.children, path)
        }
    })
}

/// Counts the requests and the folders under an item.
fn tally(item: &IndexItem, requests: &mut usize, folders: &mut usize) {
    for child in &item.children {
        match child.kind {
            ItemKind::Folder => {
                *folders += 1;
                tally(child, requests, folders);
            }
            _ => *requests += 1,
        }
    }
}

/// Opens the delete dialog for the selected item. It counts what the delete removes, and it warns
/// when the open request has unsaved edits that the delete discards.
pub fn delete(state: &mut AppState, result: &mut Update) {
    result.changed = true;
    if let Some(refusal) = state.refusal(Work::Change) {
        state.set_status(Level::Warning, refusal);
        return;
    }
    let Some((path, _)) = selected_item(state, result) else {
        return;
    };
    let Some(workspace) = state.workspace.as_ref() else {
        return;
    };
    let (mut requests, mut folders) = (0, 0);
    if let Some(item) = item_at(workspace.collection.items(), &path) {
        tally(item, &mut requests, &mut folders);
    }
    let mut detail = vec![Message::new(
        "tui.dialog.delete.counts",
        vec![
            ("requests", requests.to_string()),
            ("folders", folders.to_string()),
        ],
    )];
    let edited = workspace
        .open
        .as_ref()
        .is_some_and(|open| open.modified() && open.path.starts_with(&path));
    if edited {
        detail.push(Message::new("tui.dialog.delete.edits", Vec::new()));
    }
    state.pending_delete = Some(path);
    state.dialog = Some(Dialog::with_detail(DialogKind::Delete, detail));
    state.overlay = Some(Overlay::Confirmation);
}

/// Starts the delete that the dialog confirmed.
pub fn start_delete(state: &mut AppState, result: &mut Update) {
    let Some(path) = state.pending_delete.clone() else {
        return;
    };
    let inner = update(
        state,
        Action::Files(Operation::Delete {
            path,
            collection_comment_loss: false,
        }),
    );
    if inner.effects.is_empty() {
        state.pending_delete = None;
    }
    result.effects.extend(inner.effects);
    result.changed = true;
}

/// Called after a scan replaced the collection. It finishes a delete and a create.
pub fn on_scanned(state: &mut AppState, result: &mut Update) {
    if let Some(path) = state.pending_delete.take() {
        if let Some(workspace) = state.workspace.as_mut() {
            let gone = workspace
                .open
                .as_ref()
                .is_some_and(|open| open.path.starts_with(&path));
            if gone {
                workspace.open = None;
            }
        }
        state.set_status(Level::Info, Message::new("tui.notice.deleted", Vec::new()));
        result.changed = true;
    }
    let Some(draft) = state.name_draft.take() else {
        return;
    };
    if !draft.pending {
        state.name_draft = Some(draft);
        return;
    }
    if state.overlay == Some(Overlay::NameInput) {
        state.overlay = None;
    }
    if draft.action == NameAction::NewCollection {
        // The next step is a request, and the keys of the tree create one.
        state.focus = Focus::Tree;
        let message = Message::new("tui.notice.collection_created", Vec::new());
        state.set_status(Level::Info, message);
        result.changed = true;
        return;
    }
    let name = draft.input.text();
    let Ok(stem) = file_stem(&name) else {
        return;
    };
    let created = match draft.action {
        NameAction::NewRequest => draft.parent.join(format!("{stem}.yml")),
        NameAction::NewFolder => draft.parent.join(&stem),
        NameAction::Rename { .. } | NameAction::NewCollection => return,
    };
    let Some(workspace) = state.workspace.as_mut() else {
        return;
    };
    workspace.set_folder_open(&draft.parent, true);
    workspace.tree.selected = Some(created.clone());
    state.set_status(Level::Info, Message::new("tui.notice.created", Vec::new()));
    result.changed = true;
    // A new request opens only when no edit would be lost.
    let edited = state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .is_some_and(|open| open.modified());
    if draft.action == NameAction::NewRequest && !edited {
        let inner = update(state, Action::OpenRequest(created));
        result.effects.extend(inner.effects);
    }
}

/// Called after a rename. An unmodified open request is read again from the new path. An edited
/// one is rebased, so its edits stay (FR-097). A folder rename moves the open request with it.
pub fn on_renamed(
    state: &mut AppState,
    from: &Path,
    to: PathBuf,
    document: Option<Box<apiman_core::collection::RequestDocument>>,
    result: &mut Update,
) {
    state.name_draft = None;
    if state.overlay == Some(Overlay::NameInput) {
        state.overlay = None;
    }
    result.changed = true;
    state.set_status(Level::Info, Message::new("tui.notice.renamed", Vec::new()));
    let Some(workspace) = state.workspace.as_mut() else {
        return;
    };
    let Some(open) = workspace.open.as_mut() else {
        return;
    };
    let Ok(rest) = open.path.strip_prefix(from) else {
        return;
    };
    state.token.stale = true;
    let same = open.path == from;
    // A join with an empty path adds a separator.
    let moved = if same { to } else { to.join(rest) };
    let modified = open.modified();
    match &mut open.document {
        OpenDocument::Request(edited) => match document {
            Some(document) if same && modified => {
                let name = document.model().name.clone();
                let file = document.path().to_path_buf();
                edited.rebase(file, &name, document.fingerprint());
                open.path = moved;
            }
            Some(_) if same => {
                workspace.open = None;
                let inner = update(state, Action::OpenRequest(moved));
                result.effects.extend(inner.effects);
            }
            _ => {
                // The rename moved the file and did not change its content.
                let name = edited.model().name.clone();
                let fingerprint = edited.fingerprint();
                let file = workspace.collection.root().join(&moved);
                edited.rebase(file, &name, fingerprint);
                open.path = moved;
            }
        },
        // The name of the folder is in the same file, so a job reads it again. The edits stay.
        OpenDocument::Settings(_) => {
            open.path = moved.clone();
            open.moved = true;
            let inner = update(state, Action::OpenSettings(moved));
            result.effects.extend(inner.effects);
        }
    }
}

/// Called when a job fails. The prompt keeps its text, so the user can change the name.
pub fn on_failed(state: &mut AppState) {
    if let Some(draft) = state.name_draft.as_mut() {
        draft.pending = false;
    }
    state.pending_delete = None;
}
