//! The list of the values of a choice, such as the method (FR-119). It opens below the field, and
//! the value changes only when the user selects a row.

use std::path::PathBuf;

use apiman_core::protocol::{FieldDescriptor, FieldKind};

use super::editor::{EntryPart, OpenRequest};
use super::state::{AppState, Overlay};
use super::update::{Update, edit_field, settle};

/// The open list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceList {
    /// The request of the list. A list never changes another request.
    path: PathBuf,
    pub label_key: &'static str,
    /// The values. `None` is the row that clears the choice.
    pub options: Vec<Option<&'static str>>,
    /// The row of the value that the request has now. A value outside of the list has no row.
    pub current: Option<usize>,
    pub cursor: usize,
}

impl ChoiceList {
    /// The list of the field under the cursor, or of the choice of the selected entry.
    fn of(open: &OpenRequest, field: &FieldDescriptor) -> Option<Self> {
        let entry = open
            .selected_entry(field)
            .filter(|_| open.part == EntryPart::Choice);
        let (options, value) = match (field.kind, field.entry_choice, entry) {
            (FieldKind::Choice { options }, ..) => (options, open.text_of(field)),
            (_, Some(choice), Some(index)) => {
                let value = open.entry_parts(field, index)?.choice.unwrap_or_default();
                (choice.options, value)
            }
            _ => return None,
        };
        let clears = matches!(field.kind, FieldKind::Choice { .. }) && field.clear_path.is_some();
        let options: Vec<_> = clears
            .then_some(None)
            .into_iter()
            .chain(options.iter().map(|option| Some(*option)))
            .collect();
        let current = options
            .iter()
            .position(|option| option.unwrap_or_default() == value);
        (!options.is_empty()).then(|| Self {
            path: open.path.clone(),
            label_key: field.label_key,
            options,
            current,
            cursor: current.unwrap_or(0),
        })
    }
}

/// Opens the list of the choice under the cursor. It returns `false` when the cursor is on
/// something else. `entries` permits the choice of a list entry.
pub fn open(state: &mut AppState, result: &mut Update, entries: bool) -> bool {
    let mut list = None;
    let outcome = edit_field(state, |open, field, _| {
        if entries || matches!(field.kind, FieldKind::Choice { .. }) {
            list = ChoiceList::of(open, field);
        }
        Ok(())
    });
    if list.is_none() || outcome.is_err() {
        return false;
    }
    state.choices = list;
    state.overlay = Some(Overlay::ChoiceList);
    result.changed = true;
    true
}

/// Moves the cursor of the list. It stops at the first and the last row.
pub fn move_by(state: &mut AppState, result: &mut Update, delta: isize) {
    if let Some(list) = state.choices.as_mut() {
        list.cursor = list
            .cursor
            .saturating_add_signed(delta)
            .min(list.options.len() - 1);
        result.changed = true;
    }
}

/// Closes the list and writes the selected value. The current value changes nothing.
pub fn confirm(state: &mut AppState, result: &mut Update) {
    state.overlay = None;
    result.changed = true;
    let Some(list) = state.choices.take() else {
        return;
    };
    if list.current == Some(list.cursor) {
        return;
    }
    let outcome = edit_field(state, |open, field, _| {
        // The request can change while the list is open, for example after a slow read.
        let now = ChoiceList::of(open, field);
        if now.is_none_or(|now| (&now.path, &now.options) != (&list.path, &list.options)) {
            return Ok(());
        }
        match (list.options[list.cursor], open.selected_entry(field)) {
            (Some(option), Some(index)) => open.set_entry_choice(field, index, option),
            (Some(option), None) => open.set_choice(field, option),
            (None, _) => open.clear_choice(field).map(|_| ()),
        }
    });
    settle(state, result, outcome);
}
