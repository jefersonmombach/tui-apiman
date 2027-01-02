//! The open item: its tabs, its fields, and the drafts of hidden fields (R5, FR-010, FR-060).
//! The fields come from the descriptor of the protocol. The document is owned by the editor, so
//! the edits stay in it until a save.

use std::collections::BTreeMap;
use std::path::PathBuf;

use apiman_core::auth::DEFAULT_PREFIX;
use apiman_core::error::CoreError;
use apiman_core::protocol::{
    DefaultValue, FieldCondition, FieldDescriptor, FieldKind, FieldStore, TabDescriptor,
};
use apiman_core::yaml::Node;

use super::document::OpenDocument;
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

/// The part of a list entry under the cursor. Left and Right move between the parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryPart {
    /// The choice key, for a list whose entries have one.
    Choice,
    Name,
    Value,
}

/// The request that the editor shows, or the settings of a folder or of the collection.
#[derive(Clone, Debug)]
pub struct OpenRequest {
    /// The path of the item, relative to the collection root. A rename changes it. It is empty for
    /// the settings of the collection.
    pub path: PathBuf,
    pub document: OpenDocument,
    /// The prefix of the token in the saved collection file. `None` means the default prefix.
    pub saved_prefix: Option<String>,
    /// True after a rename of the folder of these settings, until the new file is read.
    pub moved: bool,
    /// The index of the tab in the descriptor.
    pub tab: usize,
    /// The index of the field among the visible fields of the tab. On the tab of the
    /// authorization, the row of the access token follows the last field.
    pub field: usize,
    /// The selected row below the field: an entry of a key-value list, or a line of a text.
    pub list_entry: Option<usize>,
    /// The part of the entry that an edit changes.
    pub part: EntryPart,
    /// The cleared sections and the values of hidden fields, by payload path. They come back from
    /// here when their choice is set again.
    pub drafts: BTreeMap<String, Node>,
    /// The text field of the edit mode. It is set only while the user edits a value.
    pub input: Option<TextInput>,
}

impl OpenRequest {
    /// The editor of a document that was just read. The first tab and the first field are
    /// selected.
    pub fn new(path: PathBuf, document: impl Into<OpenDocument>) -> Self {
        Self {
            path,
            document: document.into(),
            saved_prefix: None,
            moved: false,
            tab: 0,
            field: 0,
            list_entry: None,
            part: EntryPart::Value,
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
    }

    /// The rows below the label of a field: the entries of a list, or the lines of a text that has
    /// more than one line.
    pub fn sub_rows(&self, field: &FieldDescriptor) -> usize {
        match field.kind {
            FieldKind::KeyValueList => self.entry_count(field),
            FieldKind::MultilineText => match self.text_ref(field).split('\n').count() {
                1 => 0,
                lines => lines,
            },
            _ => 0,
        }
    }

    /// Moves the cursor by some rows. The rows are the fields of the tab, with the entries of each
    /// list and the lines of each long text. With `token_row`, the row of the access token follows.
    /// It stops at the first and the last row.
    pub fn move_rows(&mut self, delta: isize, fields: &[&FieldDescriptor], token_row: bool) {
        let rows: Vec<usize> = fields
            .iter()
            .map(|field| 1 + self.sub_rows(field))
            .chain(token_row.then_some(1))
            .collect();
        let total: usize = rows.iter().sum();
        if total == 0 {
            return;
        }
        let before: usize = rows.iter().take(self.field).sum();
        let row = before + self.list_entry.map_or(0, |entry| entry + 1);
        let mut row = row.saturating_add_signed(delta).min(total - 1);
        for (index, count) in rows.iter().enumerate() {
            if row < *count {
                self.field = index;
                self.list_entry = row.checked_sub(1);
                return;
            }
            row -= count;
        }
    }

    /// Moves to another part of the selected entry. It stops at the first and the last part.
    pub fn move_part(&mut self, delta: isize, field: &FieldDescriptor) {
        const PARTS: [EntryPart; 3] = [EntryPart::Choice, EntryPart::Name, EntryPart::Value];
        let parts = if field.entry_choice.is_some() {
            &PARTS[..]
        } else {
            &PARTS[1..]
        };
        let index = parts.iter().position(|part| *part == self.part);
        self.part = parts[step(index.unwrap_or(0), delta, parts.len())];
    }

    /// The selected entry of a list. A line of a text is no entry.
    pub fn selected_entry(&self, field: &FieldDescriptor) -> Option<usize> {
        self.list_entry
            .filter(|_| field.kind == FieldKind::KeyValueList)
    }

    /// Starts the edit of the text under the cursor. `masked` is for a secret value. A name is no
    /// secret. The cursor of a long text starts at the selected line.
    pub fn start_input(&mut self, field: &FieldDescriptor, masked: bool) {
        self.input = match (field.kind, self.selected_entry(field)) {
            (FieldKind::Text, _) => Some(TextInput::with_text(self.text_ref(field), true, masked)),
            (FieldKind::MultilineText, _) => {
                let mut input = TextInput::with_text(self.text_ref(field), false, masked);
                if let Some(line) = self.list_entry {
                    input.go_to_line(line);
                }
                Some(input)
            }
            (FieldKind::KeyValueList, Some(index)) => {
                self.entry_parts(field, index).map(|parts| match self.part {
                    EntryPart::Value => TextInput::with_text(&parts.value, true, masked),
                    _ => TextInput::with_text(&parts.name, true, false),
                })
            }
            _ => None,
        };
    }

    /// Ends the edit in progress and writes its text (FR-012). A text that did not change is not
    /// written, so its line ends stay. A failed write keeps the edit, so the user can correct it.
    pub fn commit_input(&mut self, field: &FieldDescriptor) -> Result<(), CoreError> {
        let Some(input) = self.input.as_ref() else {
            return Ok(());
        };
        let text = input.text();
        match (field.kind, self.selected_entry(field)) {
            (FieldKind::Text | FieldKind::MultilineText, _) => {
                let single = field.kind == FieldKind::Text;
                let before = TextInput::with_text(self.text_ref(field), single, false).text();
                if text != before {
                    self.write_field(field, &text)?;
                }
                if !single {
                    let line = input_line(self.input.as_ref());
                    self.list_entry = (self.sub_rows(field) > 0).then_some(line);
                }
            }
            (FieldKind::KeyValueList, Some(index)) => {
                let key = match self.part {
                    EntryPart::Value => "value",
                    _ => "name",
                };
                self.set_entry_text(field, index, key, &text)?;
            }
            _ => {}
        }
        self.input = None;
        Ok(())
    }

    /// Goes back to the saved content. The cursor stays in its tab.
    pub fn discard(&mut self) -> Result<(), CoreError> {
        self.document.discard_edits()?;
        self.input = None;
        self.drafts.clear();
        self.field = 0;
        self.list_entry = None;
        Ok(())
    }

    /// The text of a field, or an empty text when it has no value.
    pub fn text_of(&self, field: &FieldDescriptor) -> String {
        self.text_ref(field).to_owned()
    }

    /// The text of a field without a copy. It does not include a default value, except for the
    /// prefix of the token, whose empty text has its own meaning.
    pub fn text_ref(&self, field: &FieldDescriptor) -> &str {
        if field.store == FieldStore::TokenPrefix {
            return self.prefix();
        }
        let text = |path: &str| self.document.field(path).and_then(|node| node.as_str());
        if let Some(text) = text(field.payload_path) {
            return text;
        }
        // One text can replace the section of the choice.
        let whole = field
            .whole_value
            .filter(|whole| text(whole.path).is_some_and(|current| current == whole.option));
        whole.map_or("", |whole| whole.option)
    }

    /// The prefix of the token that applies now: the unsaved one, the saved one, or the default.
    fn prefix(&self) -> &str {
        let saved = self.saved_prefix.as_deref().unwrap_or(DEFAULT_PREFIX);
        self.document.token_prefix().unwrap_or(saved)
    }

    /// True when a different field has the value that excludes this one.
    pub fn excluded(&self, field: &FieldDescriptor) -> bool {
        field
            .excludes
            .is_some_and(|path| self.document.field(path).is_some())
    }

    /// The default value of a field that has no value of its own. A value at the excluded path
    /// takes the place of the default.
    pub fn default_of(&self, field: &FieldDescriptor) -> Option<&'static str> {
        let Some(DefaultValue::Shown(default)) = field.default else {
            return None;
        };
        let own = match field.store {
            FieldStore::Document => !self.text_ref(field).is_empty(),
            FieldStore::TokenPrefix => self.prefix() != default,
        };
        (!self.excluded(field) && !own).then_some(default)
    }

    /// Writes the text of a field. A text in one of two fields that exclude each other removes the
    /// other value.
    fn write_field(&mut self, field: &FieldDescriptor, text: &str) -> Result<(), CoreError> {
        if let Some(path) = field.excludes.filter(|_| !text.is_empty()) {
            self.document.set_field(path, None)?;
        }
        match field.store {
            FieldStore::Document => self.write_text(field.payload_path, text),
            FieldStore::TokenPrefix => {
                let saved = self.saved_prefix.as_deref().unwrap_or(DEFAULT_PREFIX);
                // The saved prefix is no edit.
                let prefix = (text != saved).then(|| text.to_owned());
                self.document.set_token_prefix(prefix);
                Ok(())
            }
        }
    }

    /// Removes the value of a field that has a default value. It returns `false` for a field
    /// without one.
    pub fn restore_default(&mut self, field: &FieldDescriptor) -> Result<bool, CoreError> {
        let Some(DefaultValue::Shown(default)) = field.default else {
            return Ok(false);
        };
        match field.store {
            FieldStore::Document => self.document.set_field(field.payload_path, None)?,
            FieldStore::TokenPrefix => self.write_field(field, default)?,
        }
        Ok(true)
    }

    /// Writes the text of a scalar value. Empty text removes the value.
    pub fn write_text(&mut self, path: &str, text: &str) -> Result<(), CoreError> {
        let value = (!text.is_empty()).then(|| Node::string(text));
        self.document.set_field(path, value)
    }

    /// Sets a choice. A choice that was cleared gets the section of its clear path back first. The
    /// option for the whole section replaces it, and the section stays in the drafts.
    pub fn set_choice(
        &mut self,
        field: &FieldDescriptor,
        option: &str,
        tabs: &[TabDescriptor],
    ) -> Result<(), CoreError> {
        if let Some(whole) = field.whole_value {
            if option == whole.option {
                self.keep_draft(whole.path);
                return self
                    .document
                    .set_field(whole.path, Some(Node::string(option)));
            }
            if self.text_ref(field) == whole.option {
                self.document.set_field(whole.path, None)?;
            }
        }
        if let Some(path) = field.clear_path
            && self.document.field(path).is_none()
            && let Some(kept) = self.drafts.remove(path)
        {
            self.document.set_field(path, Some(kept))?;
        }
        self.document
            .set_field(field.payload_path, Some(Node::string(option)))?;
        self.settle_hidden(tabs)
    }

    /// Copies a value to the drafts. One text in the place of a section is no draft.
    fn keep_draft(&mut self, path: &str) {
        if let Some(section) = self
            .document
            .field(path)
            .filter(|node| node.as_mapping().is_some())
        {
            self.drafts.insert(path.to_owned(), section.clone());
        }
    }

    /// Moves the values of hidden fields to the drafts after a change of a choice, and brings the
    /// values of the visible fields back (R14). It also writes the defaults that a file needs.
    fn settle_hidden(&mut self, tabs: &[TabDescriptor]) -> Result<(), CoreError> {
        // A value that appears or disappears can be the condition of other fields.
        loop {
            let fields = || tabs.iter().flat_map(|tab| &tab.fields);
            let stored = |field: &&FieldDescriptor| field.store == FieldStore::Document;
            let (shown, hidden): (Vec<_>, Vec<_>) = fields()
                .filter(stored)
                .partition(|field| is_visible(field, &self.document));
            let mut changed = false;
            for field in hidden {
                let path = field.payload_path;
                // Two fields can show the same value, one for each choice.
                if shown.iter().any(|other| other.payload_path == path) {
                    continue;
                }
                if let Some(value) = self.document.field(path).cloned() {
                    self.document.set_field(path, None)?;
                    self.drafts.insert(path.to_owned(), value);
                    changed = true;
                }
            }
            for field in shown {
                let path = field.payload_path;
                let conditional = field.visible_when.is_some();
                if !conditional || self.document.field(path).is_some() {
                    continue;
                }
                let value = match (self.drafts.remove(path), field.default) {
                    (Some(draft), _) => draft,
                    (None, Some(DefaultValue::Written(default))) => Node::string(default),
                    _ => continue,
                };
                self.document.set_field(path, Some(value))?;
                changed = true;
            }
            if !changed {
                return Ok(());
            }
        }
    }

    /// Flips a toggle between `true` and `false`. A missing value counts as its default, or as
    /// `false`.
    pub fn flip_toggle(&mut self, field: &FieldDescriptor) -> Result<(), CoreError> {
        let text = self.text_ref(field);
        let on = match text {
            "" => self.default_of(field) == Some("true"),
            text => text == "true",
        };
        let value = if on { "false" } else { "true" };
        self.document
            .set_field(field.payload_path, Some(Node::plain(value)))
    }

    /// Clears a choice that has a clear path (FR-013). The section at the clear path goes to the
    /// drafts first, so the user gets it back when the choice is set again. Returns `false` when
    /// the field has no clear path.
    pub fn clear_choice(&mut self, field: &FieldDescriptor) -> Result<bool, CoreError> {
        let Some(clear_path) = field.clear_path else {
            return Ok(false);
        };
        // The section that disappears is the one at the clear path, so its text is kept.
        let whole = field
            .whole_value
            .is_some_and(|whole| self.text_ref(field) == whole.option);
        if let Some(section) = self.document.field(clear_path).filter(|_| !whole) {
            self.drafts.insert(clear_path.to_owned(), section.clone());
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

    /// True when the saved file has an entry with this name and this value.
    pub fn saved_has_entry(&self, field: &FieldDescriptor, name: &str, value: &str) -> bool {
        match self.document.saved_field(field.payload_path) {
            Some(Node::Sequence(items)) => items.iter().any(|entry| {
                entry_key(entry, "name").unwrap_or_default() == name
                    && entry_key(entry, "value").unwrap_or_default() == value
            }),
            _ => false,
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
        if !field.entry_toggle {
            return Ok(());
        }
        self.update_entry(field, index, |mapping| {
            let disabled = entry_key(mapping, "disabled").as_deref() == Some("true");
            set_entry_key(
                mapping,
                "disabled",
                Node::plain(if disabled { "false" } else { "true" }),
            );
        })
    }

    /// Sets the name or the value of an entry. The same text changes nothing.
    fn set_entry_text(
        &mut self,
        field: &FieldDescriptor,
        index: usize,
        key: &str,
        text: &str,
    ) -> Result<(), CoreError> {
        let same = match self.document.field(field.payload_path) {
            Some(Node::Sequence(items)) => items
                .get(index)
                .is_some_and(|entry| entry_key(entry, key).unwrap_or_default() == text),
            _ => true,
        };
        if same {
            return Ok(());
        }
        self.update_entry(field, index, |mapping| {
            set_entry_key(mapping, key, Node::string(text));
        })
    }

    /// Sets the choice key of an entry.
    pub fn set_entry_choice(
        &mut self,
        field: &FieldDescriptor,
        index: usize,
        option: &str,
    ) -> Result<(), CoreError> {
        match field.entry_choice {
            Some(choice) => self.set_entry_text(field, index, choice.key, option),
            None => Ok(()),
        }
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
}

/// The line of the cursor of a text field.
fn input_line(input: Option<&TextInput>) -> usize {
    input.map_or(0, |input| input.cursor().0)
}

/// The fields of a tab that are shown for a document (FR-060).
pub fn visible_fields<'a>(
    tab: &'a TabDescriptor,
    document: &OpenDocument,
) -> Vec<&'a FieldDescriptor> {
    let shown = |field: &&FieldDescriptor| is_visible(field, document);
    tab.fields.iter().filter(shown).collect()
}

fn is_visible(field: &FieldDescriptor, document: &OpenDocument) -> bool {
    let condition = field.visible_when.as_ref();
    condition.is_none_or(|condition| condition_holds(document, condition))
}

/// True when the value of the condition's field is one of the values of the condition.
pub fn condition_holds(document: &OpenDocument, condition: &FieldCondition) -> bool {
    document
        .field(condition.payload_path)
        .and_then(|node| node.as_str())
        .is_some_and(|current| condition.values.contains(&current))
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
    use apiman_core::protocol::{ProtocolKind, WholeValue};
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

    const PLACES: &[&str] = &["left", "right"];

    /// A section whose fields depend on its kind, with each new kind of metadata.
    fn tabs() -> Vec<TabDescriptor> {
        let field = |path, kind| FieldDescriptor::new(path, "tui.field", kind, "text");
        let when = |mut field: FieldDescriptor, value: &'static [&'static str]| {
            field.visible_when = Some(FieldCondition {
                payload_path: "login.kind",
                values: value,
            });
            field
        };
        let options = &["basic", "token", "parent"];
        vec![TabDescriptor {
            id: "login",
            label_key: "tui.tab",
            authorization: true,
            fields: vec![
                FieldDescriptor {
                    clear_path: Some("login"),
                    whole_value: Some(WholeValue {
                        option: "parent",
                        path: "login",
                    }),
                    ..field("login.kind", FieldKind::Choice { options })
                },
                when(field("login.user", FieldKind::Text), &["basic"]),
                FieldDescriptor {
                    default: Some(DefaultValue::Written("left")),
                    ..when(
                        field("login.side", FieldKind::Choice { options: PLACES }),
                        &["token"],
                    )
                },
                FieldDescriptor {
                    default: Some(DefaultValue::Shown("X-Login")),
                    excludes: Some("login.query"),
                    ..when(field("login.header", FieldKind::Text), &["token"])
                },
                FieldDescriptor {
                    default: Some(DefaultValue::Shown(DEFAULT_PREFIX)),
                    store: FieldStore::TokenPrefix,
                    excludes: Some("login.query"),
                    ..when(field("login.prefix", FieldKind::Text), &["token"])
                },
                FieldDescriptor {
                    excludes: Some("login.header"),
                    ..when(field("login.query", FieldKind::Text), &["token"])
                },
                FieldDescriptor {
                    default: Some(DefaultValue::Shown("true")),
                    ..when(field("login.renew", FieldKind::Toggle), &["token"])
                },
                FieldDescriptor {
                    entry_toggle: false,
                    credential_names: true,
                    ..when(field("login.more", FieldKind::KeyValueList), &["token"])
                },
            ],
        }]
    }

    struct Login {
        open: OpenRequest,
        tabs: Vec<TabDescriptor>,
    }

    impl Login {
        fn new() -> Self {
            Self {
                open: OpenRequest::new(PathBuf::from("draft.yml"), document()),
                tabs: tabs(),
            }
        }

        fn field(&self, path: &str) -> FieldDescriptor {
            let mut fields = self.tabs[0].fields.iter();
            fields.find(|f| f.payload_path == path).unwrap().clone()
        }

        fn choose(&mut self, option: &str) {
            let field = self.field("login.kind");
            self.open.set_choice(&field, option, &self.tabs).unwrap();
        }

        fn write(&mut self, path: &str, text: &str) {
            let field = self.field(path);
            self.open.write_field(&field, text).unwrap();
        }

        fn stored(&self, path: &str) -> Option<&str> {
            self.open.document.field(path)?.as_str()
        }

        /// The text on the screen, and the default that applies.
        fn shown(&self, path: &str) -> (&str, Option<&str>) {
            let field = self.field(path);
            (self.open.text_ref(&field), self.open.default_of(&field))
        }
    }

    /// The file must not have the fields of a different kind (FR-007).
    #[test]
    fn hidden_values_leave_the_document_and_come_back() {
        let mut login = Login::new();
        login.choose("basic");
        login.write("login.user", "ana");
        login.choose("token");
        assert_eq!(login.stored("login.user"), None);
        assert_eq!(
            login.stored("login.side"),
            Some("left"),
            "a written default"
        );
        login.write("login.query", "key");
        login.choose("basic");
        assert_eq!(login.stored("login.user"), Some("ana"));
        assert_eq!(login.stored("login.side"), None);
        assert_eq!(login.stored("login.query"), None);
        login.choose("token");
        assert_eq!(login.stored("login.query"), Some("key"));
    }

    #[test]
    fn one_option_replaces_the_whole_section() {
        let mut login = Login::new();
        login.choose("basic");
        login.write("login.user", "ana");
        login.choose("parent");
        assert_eq!(login.stored("login"), Some("parent"));
        assert_eq!(login.shown("login.kind").0, "parent");
        assert_eq!(login.open.visible_fields(&login.tabs).len(), 1);
        login.choose("basic");
        assert_eq!(login.stored("login.user"), Some("ana"));
        // Clearing the option does not make a draft of it.
        login.choose("parent");
        let kind = login.field("login.kind");
        login.open.clear_choice(&kind).unwrap();
        assert!(login.open.document.field("login").is_none());
        login.choose("token");
        assert_eq!(login.stored("login.kind"), Some("token"));
    }

    #[test]
    fn two_fields_can_exclude_each_other() {
        let mut login = Login::new();
        login.choose("token");
        assert_eq!(login.shown("login.header"), ("", Some("X-Login")));
        login.write("login.query", "key");
        assert_eq!(login.shown("login.header"), ("", None));
        assert_eq!(login.shown("login.prefix").1, None);
        login.write("login.header", "X-Other");
        assert_eq!(login.stored("login.query"), None);
        assert_eq!(login.shown("login.header"), ("X-Other", None));
        let header = login.field("login.header");
        assert!(login.open.restore_default(&header).unwrap());
        assert_eq!(login.shown("login.header"), ("", Some("X-Login")));
        let user = login.field("login.user");
        assert!(!login.open.restore_default(&user).unwrap());
    }

    #[test]
    fn a_toggle_starts_from_its_default() {
        let mut login = Login::new();
        login.choose("token");
        let renew = login.field("login.renew");
        login.open.flip_toggle(&renew).unwrap();
        assert_eq!(login.stored("login.renew"), Some("false"));
        login.open.flip_toggle(&renew).unwrap();
        assert_eq!(login.stored("login.renew"), Some("true"));
    }

    #[test]
    fn the_prefix_stays_outside_of_the_document() {
        let mut login = Login::new();
        login.choose("token");
        let before = login.open.document.field("login").cloned();
        let bearer = Some(DEFAULT_PREFIX);
        assert_eq!(login.shown("login.prefix"), (DEFAULT_PREFIX, bearer));
        login.write("login.prefix", "");
        assert_eq!(login.shown("login.prefix"), ("", None));
        assert_eq!(login.open.document.token_prefix(), Some(""));
        assert_eq!(login.open.document.field("login").cloned(), before);
        login.open.saved_prefix = Some("Token".to_owned());
        login.write("login.prefix", "Token");
        assert_eq!(login.open.document.token_prefix(), None, "no edit");
        let prefix = login.field("login.prefix");
        login.open.restore_default(&prefix).unwrap();
        assert_eq!(login.shown("login.prefix"), (DEFAULT_PREFIX, bearer));
        assert_eq!(login.open.document.token_prefix(), bearer);
    }

    #[test]
    fn an_entry_without_an_enable_control_stays_enabled() {
        let mut login = Login::new();
        login.choose("token");
        let more = login.field("login.more");
        let index = login.open.add_entry(&more).unwrap();
        login.open.toggle_entry(&more, index).unwrap();
        assert!(!login.open.entry_parts(&more, index).unwrap().disabled);
    }

    #[test]
    fn the_token_row_follows_the_last_field() {
        let mut login = Login::new();
        login.choose("basic");
        let fields = login.open.visible_fields(&login.tabs);
        login.open.move_rows(9, &fields, true);
        assert_eq!(login.open.field, 2);
        assert!(login.open.current_field(&login.tabs).is_none());
        login.open.move_rows(-1, &fields, true);
        assert_eq!(login.open.field, 1);
    }
}
