//! The list of the values of a choice, such as the method (FR-119). It opens below the field, and
//! the value changes only when the user selects a row. The preferences use the same list.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::protocol::{FieldDescriptor, FieldKind};

use super::editor::{EntryPart, OpenRequest};
use super::state::{AppState, Overlay};
use super::update::{Update, edit_field, settle};
use crate::preferences::{Preferences, ROW_KEYS};

/// What a list changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The field under the cursor of this request. A list never changes another request.
    Request(PathBuf),
    /// A row of the preferences form.
    Preference(usize),
}

/// The open list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceList {
    pub source: Source,
    pub label_key: &'static str,
    /// The values. `None` is the row that clears the choice.
    pub options: Vec<Option<Cow<'static, str>>>,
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
        // The collection has no parent, so it cannot take the value of one.
        let whole = field.whole_value.map(|whole| whole.option);
        let inherits = |option: Option<&str>| option.is_some() && option == whole;
        let clears = matches!(field.kind, FieldKind::Choice { .. }) && field.clear_path.is_some();
        let options: Vec<_> = clears
            .then_some(None)
            .into_iter()
            .chain(options.iter().map(|option| Some(Cow::Borrowed(*option))))
            .filter(|option| !(open.document.is_collection() && inherits(option.as_deref())))
            .collect();
        // A value that is not in the file is the default value.
        let value = match open.default_of(field) {
            Some(default) if entry.is_none() && value.is_empty() => default.to_owned(),
            _ => value,
        };
        let current = options
            .iter()
            .position(|option| option.as_deref().unwrap_or_default() == value);
        (!options.is_empty()).then(|| Self {
            source: Source::Request(open.path.clone()),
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

/// Opens the list of the selected row of the preferences form. It returns `false` for a row
/// without a list.
pub fn open_preference(state: &mut AppState, result: &mut Update) -> bool {
    let row = state.form_row;
    let options = Preferences::options(row);
    let Some(draft) = state
        .preferences_draft
        .as_ref()
        .filter(|_| !options.is_empty())
    else {
        return false;
    };
    let current = draft.option_index(row);
    state.choices = Some(ChoiceList {
        source: Source::Preference(row),
        label_key: ROW_KEYS[row],
        options: options.into_iter().map(|o| Some(Cow::Owned(o))).collect(),
        current,
        cursor: current.unwrap_or(0),
    });
    state.overlay = Some(Overlay::ChoiceList);
    result.changed = true;
    true
}

/// Closes the list without a change. A list of the preferences goes back to the form.
pub fn close(state: &mut AppState, result: &mut Update) -> Option<ChoiceList> {
    let list = state.choices.take();
    let form = matches!(&list, Some(list) if matches!(list.source, Source::Preference(_)));
    state.overlay = form.then_some(Overlay::Preferences);
    result.changed = true;
    list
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
    let Some(list) = close(state, result) else {
        return;
    };
    if list.current == Some(list.cursor) {
        return;
    }
    if let Source::Preference(row) = list.source {
        if let Some(draft) = state.preferences_draft.as_mut() {
            draft.choose(row, list.cursor);
        }
        return;
    }
    let registry = Arc::clone(&state.registry);
    let outcome = edit_field(state, |open, field, _| {
        // The request can change while the list is open, for example after a slow read.
        let now = ChoiceList::of(open, field);
        if now.is_none_or(|now| (&now.source, &now.options) != (&list.source, &list.options)) {
            return Ok(());
        }
        match (&list.options[list.cursor], open.selected_entry(field)) {
            (Some(option), Some(index)) => open.set_entry_choice(field, index, option),
            (Some(option), None) => {
                let tabs = open.document.tabs(&registry).unwrap_or_default();
                open.set_choice(field, option, tabs)
            }
            (None, _) => open.clear_choice(field).map(|_| ()),
        }
    });
    settle(state, result, outcome);
}
