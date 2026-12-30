//! The open request: its tabs, its fields, and the drafts of hidden fields (R5, FR-010, FR-060).
//! The fields come from the descriptor of the protocol. The document is owned by the editor, so
//! the edits stay in it until a save.

use std::collections::BTreeMap;
use std::path::PathBuf;

use apiman_core::collection::RequestDocument;
use apiman_core::error::CoreError;
use apiman_core::protocol::{FieldCondition, FieldDescriptor, TabDescriptor};
use apiman_core::yaml::Node;

use crate::input::text_input::TextInput;

/// The parts of one entry of a list, for the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryParts {
    /// The value of the choice key, for example the kind of the entry.
    pub choice: Option<String>,
    pub name: String,
    pub value: String,
    pub disabled: bool,
}

/// The request that the editor shows.
#[derive(Clone, Debug)]
pub struct OpenRequest {
    /// The path relative to the collection root. A rename changes it.
    pub path: PathBuf,
    pub document: RequestDocument,
    /// The index of the tab in the descriptor.
    pub tab: usize,
    /// The index of the field among the visible fields of the tab.
    pub field: usize,
    /// The selected entry of a key-value list.
    pub list_entry: Option<usize>,
    /// The first visible row of the editor panel.
    pub offset: usize,
    /// The text of values that were hidden or cleared, by payload path. A value comes back from
    /// here when its field is shown again.
    pub drafts: BTreeMap<String, String>,
    /// The text field of the edit mode. It is set only while the user edits a value.
    pub input: Option<TextInput>,
}

impl OpenRequest {
    /// The editor of a document that was just read. The first tab and the first field are
    /// selected.
    pub fn new(path: PathBuf, document: RequestDocument) -> Self {
        Self {
            path,
            document,
            tab: 0,
            field: 0,
            list_entry: None,
            offset: 0,
            drafts: BTreeMap::new(),
            input: None,
        }
    }

    /// True when the document differs from its saved state.
    pub fn modified(&self) -> bool {
        self.document.is_modified()
    }

    /// The fields of the current tab that are shown now.
    pub fn visible_fields<'a>(&self, tabs: &'a [TabDescriptor]) -> Vec<&'a FieldDescriptor> {
        tabs.get(self.tab)
            .map(|tab| visible_fields(tab, &self.document))
            .unwrap_or_default()
    }

    /// The field under the cursor, if the tab has one.
    pub fn current_field<'a>(&self, tabs: &'a [TabDescriptor]) -> Option<&'a FieldDescriptor> {
        self.visible_fields(tabs).get(self.field).copied()
    }

    /// Moves to the next or the previous tab. The field goes back to the first one.
    pub fn move_tab(&mut self, delta: isize, tab_count: usize) {
        self.tab = step(self.tab, delta, tab_count);
        self.field = 0;
        self.list_entry = None;
        self.offset = 0;
    }

    /// Moves the cursor to another visible field of the tab. It stops at the ends.
    pub fn move_field(&mut self, delta: isize, field_count: usize) {
        self.field = step(self.field, delta, field_count);
    }

    /// The text of a field, or an empty text when it has no value.
    pub fn text_of(&self, field: &FieldDescriptor) -> String {
        text_at(&self.document, field.payload_path).unwrap_or_default()
    }

    /// Writes the text of a scalar value. Empty text removes the value.
    pub fn write_text(&mut self, path: &str, text: &str) -> Result<(), CoreError> {
        let value = (!text.is_empty()).then(|| Node::string(text));
        self.document.set_field(path, value)
    }

    /// Moves a choice to the next option, and the last option goes back to the first. A value
    /// that is not one of the options moves to the first option.
    pub fn cycle_choice(
        &mut self,
        field: &FieldDescriptor,
        options: &[&str],
    ) -> Result<(), CoreError> {
        if options.is_empty() {
            return Ok(());
        }
        let current = self.text_of(field);
        let next = match options.iter().position(|option| *option == current) {
            Some(index) => options[(index + 1) % options.len()],
            None => options[0],
        };
        self.document
            .set_field(field.payload_path, Some(Node::string(next)))
    }

    /// Flips a toggle between `true` and `false`. A missing value counts as `false`.
    pub fn flip_toggle(&mut self, field: &FieldDescriptor) -> Result<(), CoreError> {
        let on = self.text_of(field) == "true";
        let value = if on { "false" } else { "true" };
        self.document
            .set_field(field.payload_path, Some(Node::plain(value)))
    }

    /// Clears a choice that has a clear path (FR-013). The text at the clear path goes to the
    /// drafts first, so the user gets it back when the choice is set again. Returns `false` when
    /// the field has no clear path.
    pub fn clear_choice(&mut self, field: &FieldDescriptor) -> Result<bool, CoreError> {
        let Some(clear_path) = field.clear_path else {
            return Ok(false);
        };
        // The section that disappears is the one at the clear path, so its text is kept.
        if let Some(text) = text_at(&self.document, clear_path) {
            self.drafts.insert(clear_path.to_owned(), text);
        }
        self.document.set_field(field.payload_path, None)?;
        self.document.set_field(clear_path, None)?;
        Ok(true)
    }

    /// The text of a scalar value in the saved file, if the file has one.
    pub fn saved_text(&self, path: &str) -> Option<String> {
        self.document
            .saved_field(path)
            .and_then(|node| node.as_str())
            .map(str::to_owned)
    }

    /// The value of an entry in the saved file, if the file has that entry.
    pub fn saved_entry_value(&self, field: &FieldDescriptor, index: usize) -> Option<String> {
        match self.document.saved_field(field.payload_path) {
            Some(Node::Sequence(items)) => {
                items.get(index).and_then(|entry| entry_key(entry, "value"))
            }
            _ => None,
        }
    }

    /// The number of entries of a key-value list. The entries are not copied.
    pub fn entry_count(&self, field: &FieldDescriptor) -> usize {
        match self.document.field(field.payload_path) {
            Some(Node::Sequence(items)) => items.len(),
            _ => 0,
        }
    }

    /// The parts of one entry for the screen: its key, its name, its value, and whether it is
    /// disabled. The strings are copies of the entry, so the drawing takes only what it shows.
    pub fn entry_parts(&self, field: &FieldDescriptor, index: usize) -> Option<EntryParts> {
        let Some(Node::Sequence(items)) = self.document.field(field.payload_path) else {
            return None;
        };
        let entry = items.get(index)?;
        Some(EntryParts {
            choice: field
                .entry_choice
                .and_then(|choice| entry_key(entry, choice.key)),
            name: entry_key(entry, "name").unwrap_or_default(),
            value: entry_key(entry, "value").unwrap_or_default(),
            disabled: entry_key(entry, "disabled").as_deref() == Some("true"),
        })
    }

    /// The entries of a key-value list, in order. A missing list has no entries.
    pub fn entries(&self, field: &FieldDescriptor) -> Vec<Node> {
        match self.document.field(field.payload_path) {
            Some(Node::Sequence(items)) => items.clone(),
            _ => Vec::new(),
        }
    }

    /// The value of an entry, or an empty text.
    pub fn entry_value(&self, field: &FieldDescriptor, index: usize) -> String {
        self.entries(field)
            .get(index)
            .and_then(|entry| entry_key(entry, "value"))
            .unwrap_or_default()
    }

    /// Adds an entry at the end of a list. Its choice key gets the first option of the choice.
    pub fn add_entry(&mut self, field: &FieldDescriptor) -> Result<usize, CoreError> {
        let mut entries = self.entries(field);
        let mut mapping = vec![
            ("name".to_owned(), Node::string("")),
            ("value".to_owned(), Node::string("")),
        ];
        if let Some(choice) = field.entry_choice
            && let Some(first) = choice.options.first()
        {
            mapping.insert(0, (choice.key.to_owned(), Node::string(*first)));
        }
        entries.push(Node::Mapping(mapping));
        let index = entries.len() - 1;
        self.document
            .set_field(field.payload_path, Some(Node::Sequence(entries)))?;
        Ok(index)
    }

    /// Removes an entry. An empty list is removed with its key.
    pub fn remove_entry(&mut self, field: &FieldDescriptor, index: usize) -> Result<(), CoreError> {
        let mut entries = self.entries(field);
        if index >= entries.len() {
            return Ok(());
        }
        entries.remove(index);
        let value = (!entries.is_empty()).then_some(Node::Sequence(entries));
        self.document.set_field(field.payload_path, value)
    }

    /// Enables or disables an entry (FR-061). A disabled entry has `disabled: true`.
    pub fn toggle_entry(&mut self, field: &FieldDescriptor, index: usize) -> Result<(), CoreError> {
        self.update_entry(field, index, |mapping| {
            let disabled = entry_key(mapping, "disabled").as_deref() == Some("true");
            set_entry_key(
                mapping,
                "disabled",
                Node::plain(if disabled { "false" } else { "true" }),
            );
        })
    }

    /// Sets the value of an entry.
    pub fn set_entry_value(
        &mut self,
        field: &FieldDescriptor,
        index: usize,
        text: &str,
    ) -> Result<(), CoreError> {
        self.update_entry(field, index, |mapping| {
            set_entry_key(mapping, "value", Node::string(text));
        })
    }

    fn update_entry(
        &mut self,
        field: &FieldDescriptor,
        index: usize,
        change: impl FnOnce(&mut Node),
    ) -> Result<(), CoreError> {
        let mut entries = self.entries(field);
        let Some(entry) = entries.get_mut(index) else {
            return Ok(());
        };
        change(entry);
        self.document
            .set_field(field.payload_path, Some(Node::Sequence(entries)))
    }

    /// Keeps the value of each hidden field in the drafts, so a value that the user changes
    /// again comes back where it was (FR-060).
    pub fn stash_hidden(&mut self, tabs: &[TabDescriptor]) {
        for tab in tabs {
            for field in &tab.fields {
                let hidden = field
                    .visible_when
                    .as_ref()
                    .is_some_and(|condition| !condition_holds(&self.document, condition));
                if hidden && let Some(text) = text_at(&self.document, field.payload_path) {
                    self.drafts.insert(field.payload_path.to_owned(), text);
                }
            }
        }
    }
}

/// The fields of a tab that are shown for a document (FR-060).
pub fn visible_fields<'a>(
    tab: &'a TabDescriptor,
    document: &RequestDocument,
) -> Vec<&'a FieldDescriptor> {
    tab.fields
        .iter()
        .filter(|field| {
            field
                .visible_when
                .as_ref()
                .is_none_or(|condition| condition_holds(document, condition))
        })
        .collect()
}

/// True when the value of the condition's field is one of the values of the condition.
pub fn condition_holds(document: &RequestDocument, condition: &FieldCondition) -> bool {
    text_at(document, condition.payload_path)
        .is_some_and(|current| condition.values.contains(&current.as_str()))
}

/// The text of a scalar value at a payload path, if the document has one.
pub fn text_at(document: &RequestDocument, path: &str) -> Option<String> {
    document
        .field(path)
        .and_then(|node| node.as_str())
        .map(str::to_owned)
}

/// The text of a key of an entry mapping.
fn entry_key(entry: &Node, key: &str) -> Option<String> {
    let Node::Mapping(entries) = entry else {
        return None;
    };
    entries
        .iter()
        .find(|(name, _)| name == key)
        .and_then(|(_, value)| value.as_str().map(str::to_owned))
}

/// Sets a key of an entry mapping, and adds it at the end when it is missing.
fn set_entry_key(entry: &mut Node, key: &str, value: Node) {
    if let Node::Mapping(entries) = entry {
        match entries.iter_mut().find(|(name, _)| name == key) {
            Some((_, existing)) => *existing = value,
            None => entries.push((key.to_owned(), value)),
        }
    }
}

/// Moves an index by a delta inside `0..count`. An empty range gives 0.
fn step(index: usize, delta: isize, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    index.saturating_add_signed(delta).min(count - 1)
}

#[cfg(test)]
mod tests {
    use apiman_core::collection::RequestDocument;
    use apiman_core::protocol::ProtocolKind;
    use apiman_core::request::RequestModel;

    use super::*;

    fn document() -> RequestDocument {
        let model = RequestModel::new("Draft", ProtocolKind::new("fake-one").unwrap());
        RequestDocument::new(PathBuf::from("draft.yml"), model)
    }

    #[test]
    fn a_step_stops_at_both_ends() {
        assert_eq!(step(0, -1, 3), 0);
        assert_eq!(step(1, 5, 3), 2);
        assert_eq!(step(0, 1, 0), 0);
    }

    #[test]
    fn moving_a_tab_resets_the_field_and_the_list_entry() {
        let mut editor = OpenRequest::new(PathBuf::from("draft.yml"), document());
        editor.field = 2;
        editor.list_entry = Some(1);
        editor.move_tab(1, 3);
        assert_eq!((editor.tab, editor.field, editor.list_entry), (1, 0, None));
    }
}
