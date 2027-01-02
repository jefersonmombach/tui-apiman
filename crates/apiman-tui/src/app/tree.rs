//! The collection tree (data-model.md "TreeState", FR-006, FR-008, FR-022). The rows come from
//! the index of the scan, so no file is read to draw the tree.

use std::collections::BTreeSet;
use std::path::PathBuf;

use apiman_core::collection::{IndexItem, ItemKind};

use crate::input::text_input::TextInput;

/// The width of the tree before the user changes it.
pub const DEFAULT_WIDTH: u16 = 26;
/// The smallest and the largest width that a key can give.
pub const MIN_WIDTH: u16 = 12;
pub const MAX_WIDTH: u16 = 80;

/// One visible row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The path relative to the collection root. It is the key of the row. The row of the root has
    /// an empty path and an empty name, and the screen shows the name of the collection.
    pub path: PathBuf,
    pub depth: usize,
    pub kind: ItemKind,
    pub name: String,
    /// True when the scan found an error for this item.
    pub error: bool,
    /// True for a folder with its children shown.
    pub open: bool,
}

/// The state of the tree. The expanded folders and the selection are kept by path, so they
/// survive a reload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeState {
    pub rows: Vec<Row>,
    pub expanded: BTreeSet<PathBuf>,
    pub selected: Option<PathBuf>,
    pub width: u16,
    pub visible: bool,
    /// The find box. It is open while the user types a name to find.
    pub find: Option<TextInput>,
    /// The folders that the text of the find box opened.
    pub found: Vec<PathBuf>,
}

impl Row {
    /// True for the row of the collection root. It is always open.
    pub fn is_root(&self) -> bool {
        self.path.as_os_str().is_empty()
    }
}

impl TreeState {
    /// The tree of a scan, with no folder open. The first item is selected if it is a request, so
    /// Enter opens it. If it is a folder, the root is selected. A new item thus goes to the root.
    pub fn new(items: &[IndexItem]) -> Self {
        let mut tree = Self {
            rows: Vec::new(),
            expanded: BTreeSet::new(),
            selected: None,
            width: DEFAULT_WIDTH,
            visible: true,
            find: None,
            found: Vec::new(),
        };
        tree.rebuild(items);
        if let Some(first) = items.first().filter(|item| item.kind == ItemKind::Request) {
            tree.selected = Some(first.path.clone());
        }
        tree
    }

    /// Builds the visible rows again from a scan. The selection stays on its path. When that
    /// item is gone, the row above its old place is selected, or the first row.
    pub fn rebuild(&mut self, items: &[IndexItem]) {
        let previous = self
            .selected
            .as_ref()
            .and_then(|selected| self.rows.iter().position(|row| &row.path == selected));
        let rows = visible_rows(items, &self.expanded);
        let kept = self
            .selected
            .take()
            .filter(|selected| rows.iter().any(|row| &row.path == selected));
        self.selected = kept.or_else(|| {
            // The row above the old place of the selection, or else the first row.
            let above = previous.map_or(0, |index| index.saturating_sub(1));
            rows.get(above.min(rows.len().saturating_sub(1)))
                .map(|row| row.path.clone())
        });
        self.rows = rows;
    }

    /// The index of the selected row.
    pub fn selected_index(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows.iter().position(|row| &row.path == selected)
    }

    /// The selected row.
    pub fn selected_row(&self) -> Option<&Row> {
        self.selected_index().map(|index| &self.rows[index])
    }

    /// Selects the first item whose name contains the text, without regard to case. A visible row
    /// comes first. Without one, the folders of a hidden item open. The folders that the last
    /// text opened close again. An empty text or no match leaves the selection as it is.
    pub fn select_matching(&mut self, items: &[IndexItem], query: &str) {
        let query = query.to_lowercase();
        if query.is_empty() {
            return;
        }
        let matches = |name: &str| name.to_lowercase().contains(&query);
        if !self.found.is_empty() {
            for folder in std::mem::take(&mut self.found) {
                self.expanded.remove(&folder);
            }
            self.rows = visible_rows(items, &self.expanded);
        }
        if let Some(row) = self.rows.iter().find(|row| matches(&row.name)) {
            self.selected = Some(row.path.clone());
        } else if let Some(mut folders) = path_to(items, &matches) {
            self.selected = folders.pop();
            folders.retain(|folder| self.expanded.insert(folder.clone()));
            self.found = folders;
        }
        self.rebuild(items);
    }

    /// Moves the selection by some rows. It stops at the first and the last row.
    pub fn move_by(&mut self, delta: isize) {
        if self.rows.is_empty() {
            return;
        }
        let current = self.selected_index().unwrap_or(0);
        let index = current
            .saturating_add_signed(delta)
            .min(self.rows.len() - 1);
        self.selected = Some(self.rows[index].path.clone());
    }

    /// Selects the first row.
    pub fn home(&mut self) {
        self.selected = self.rows.first().map(|row| row.path.clone());
    }

    /// Selects the last row.
    pub fn end(&mut self) {
        self.selected = self.rows.last().map(|row| row.path.clone());
    }

    /// Opens or closes a folder. Returns `false` when the path is not a folder, and for the root.
    pub fn set_open(&mut self, path: &PathBuf, open: bool) -> bool {
        let is_folder = self
            .rows
            .iter()
            .any(|row| &row.path == path && row.kind == ItemKind::Folder && !row.is_root());
        if is_folder {
            if open {
                self.expanded.insert(path.clone());
            } else {
                self.expanded.remove(path);
            }
        }
        is_folder
    }

    /// Changes the width by some columns, inside the limits.
    pub fn resize(&mut self, delta: i16) {
        let width = i32::from(self.width) + i32::from(delta);
        self.width = width.clamp(i32::from(MIN_WIDTH), i32::from(MAX_WIDTH)) as u16;
    }
}

/// The visible rows: the collection root and its items. Without items, there are no rows, and a
/// new item goes to the root.
fn visible_rows(items: &[IndexItem], expanded: &BTreeSet<PathBuf>) -> Vec<Row> {
    let mut rows = Vec::new();
    if !items.is_empty() {
        rows.push(Row {
            path: PathBuf::new(),
            depth: 0,
            kind: ItemKind::Folder,
            name: String::new(),
            error: false,
            open: true,
        });
        flatten(items, 1, expanded, &mut rows);
    }
    rows
}

/// Adds the visible rows: each item, and the children of each open folder.
fn flatten(items: &[IndexItem], depth: usize, expanded: &BTreeSet<PathBuf>, rows: &mut Vec<Row>) {
    for item in items {
        let open = item.kind == ItemKind::Folder && expanded.contains(&item.path);
        rows.push(Row {
            path: item.path.clone(),
            depth,
            kind: item.kind,
            name: item.name.clone(),
            error: item.error.is_some(),
            open,
        });
        if open {
            flatten(&item.children, depth + 1, expanded, rows);
        }
    }
}

/// The paths from the root to the first item whose name matches: its folders, and then the item.
fn path_to(items: &[IndexItem], matches: &impl Fn(&str) -> bool) -> Option<Vec<PathBuf>> {
    items.iter().find_map(|item| {
        if matches(&item.name) {
            return Some(vec![item.path.clone()]);
        }
        let mut path = path_to(&item.children, matches)?;
        path.insert(0, item.path.clone());
        Some(path)
    })
}
