//! One environment file as a document that a user can edit (feature 007, R1, R3).
//!
//! The tree is the source of truth. Each edit changes one node, so all other content stays.

use std::fmt;
use std::path::{Path, PathBuf};

use super::manage::set_key;
use super::write::{self, Fingerprint, PreparedWrite};
use crate::auth::is_secret_parameter;
use crate::error::CoreError;
use crate::variables::contains_token;
use crate::variables::environment::Environment;
use crate::yaml::Node;
use crate::yaml::emit::emit;
use crate::yaml::parse::parse;
use crate::yaml::schema::FileKind;
use crate::yaml::view::View;

const VARIABLES: &str = "variables";

/// The keys of a variable, in the sequence of the writer.
const ORDER: &[&str] = &["secret", "name", "value", "description", "disabled", "type"];

/// One variable of an environment file.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct EnvironmentVariable {
    pub name: String,
    /// The text in the environment file, or the text of the selected variant.
    pub value: Option<String>,
    pub secret: bool,
    pub disabled: bool,
    /// True if the value is a list of variants. It is then read-only.
    pub has_variants: bool,
}

impl fmt::Debug for EnvironmentVariable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvironmentVariable")
            .field("name", &self.name)
            .field("value", &self.value.as_ref().map(|_| "[REDACTED]"))
            .field("secret", &self.secret)
            .field("disabled", &self.disabled)
            .field("has_variants", &self.has_variants)
            .finish()
    }
}

/// One file in `environments/`. A change stays in memory until `Collection::save_environment`.
#[derive(Clone)]
pub struct EnvironmentDocument {
    name: String,
    path: PathBuf,
    tree: Node,
    /// The tree before the first change.
    saved_tree: Option<Node>,
    fingerprint: Fingerprint,
}

impl fmt::Debug for EnvironmentDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The tree can contain secrets.
        f.debug_struct("EnvironmentDocument")
            .field("name", &self.name)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn remove_key(node: &mut Node, key: &str) -> Option<Node> {
    let Node::Mapping(entries) = node else {
        return None;
    };
    let index = entries.iter().position(|(name, _)| name == key)?;
    Some(entries.remove(index).1)
}

fn variables_of(tree: &Node) -> &[Node] {
    tree.get(VARIABLES)
        .and_then(Node::as_sequence)
        .unwrap_or_default()
}

fn variables_mut(tree: &mut Node) -> Option<&mut Vec<Node>> {
    let Node::Mapping(entries) = tree else {
        return None;
    };
    let (_, list) = entries.iter_mut().find(|(name, _)| name == VARIABLES)?;
    match list {
        Node::Sequence(items) => Some(items),
        _ => None,
    }
}

impl EnvironmentDocument {
    /// Reads the file `path`. An empty file becomes a mapping with the name.
    pub(super) fn load(name: &str, path: PathBuf) -> Result<Self, CoreError> {
        let bytes = write::read_limited(&path)?.ok_or_else(|| CoreError::UnknownEnvironment {
            name: name.to_owned(),
        })?;
        let fingerprint = Fingerprint::of(&bytes);
        let mut tree = parse(&write::to_text(bytes, &path)?, &path)?.node;
        if tree.is_null() {
            tree = Node::Mapping(vec![("name".to_owned(), Node::string(name))]);
        }
        // The editor accepts only a file that a run also accepts.
        Environment::from_node(&tree, &path)?;
        Ok(Self {
            name: name.to_owned(),
            path,
            tree,
            saved_tree: None,
            fingerprint,
        })
    }

    /// The file name without `.yml`.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The tree of the full file.
    pub(super) fn tree(&self) -> &Node {
        &self.tree
    }

    pub(super) fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// The environment with the unsaved edits.
    pub fn environment(&self) -> Result<Environment, CoreError> {
        Ok(Environment::from_node(&self.tree, &self.path)?.0)
    }

    /// The variables in the sequence of the file.
    pub fn variables(&self) -> Vec<EnvironmentVariable> {
        let read = |node| self.read_variable(node);
        variables_of(&self.tree).iter().map(read).collect()
    }

    fn variable(&self, index: usize) -> Option<EnvironmentVariable> {
        let node = variables_of(&self.tree).get(index)?;
        Some(self.read_variable(node))
    }

    fn read_variable(&self, node: &Node) -> EnvironmentVariable {
        // `load` checks each variable, and no edit gives a node that is not valid.
        let Ok(variable) = View::root(node, &self.path).variable() else {
            return EnvironmentVariable::default();
        };
        EnvironmentVariable {
            name: variable.name,
            value: variable.value,
            secret: variable.secret,
            disabled: variable.disabled,
            has_variants: node.get("value").is_some_and(|v| v.as_sequence().is_some()),
        }
    }

    /// True when the content differs from the saved file.
    pub fn is_modified(&self) -> bool {
        self.saved_tree
            .as_ref()
            .is_some_and(|saved| *saved != self.tree)
    }

    /// Goes back to the saved content.
    pub fn discard_edits(&mut self) {
        if let Some(saved) = self.saved_tree.take() {
            self.tree = saved;
        }
    }

    fn remember_saved(&mut self) {
        if self.saved_tree.is_none() {
            self.saved_tree = Some(self.tree.clone());
        }
    }

    /// Changes the node of one variable. An index that does not exist has no effect.
    fn edit(&mut self, index: usize, change: impl FnOnce(&mut Node)) {
        if index >= variables_of(&self.tree).len() {
            return;
        }
        self.remember_saved();
        if let Some(node) = variables_mut(&mut self.tree).and_then(|list| list.get_mut(index)) {
            change(node);
        }
    }

    /// Adds a variable without a name at the end. It returns its index.
    pub fn add(&mut self) -> usize {
        self.remember_saved();
        if variables_mut(&mut self.tree).is_none() {
            set_key(&mut self.tree, VARIABLES, Node::Sequence(Vec::new()));
        }
        let Some(list) = variables_mut(&mut self.tree) else {
            return 0;
        };
        list.push(Node::Mapping(vec![
            ("name".to_owned(), Node::string("")),
            ("value".to_owned(), Node::string("")),
        ]));
        list.len() - 1
    }

    /// Removes a variable. The secret file does not change.
    pub fn remove(&mut self, index: usize) {
        if index >= variables_of(&self.tree).len() {
            return;
        }
        self.remember_saved();
        if let Some(list) = variables_mut(&mut self.tree) {
            list.remove(index);
        }
        // An add and a remove together are no change.
        let had_list = self
            .saved_tree
            .as_ref()
            .is_some_and(|saved| saved.get(VARIABLES).is_some());
        if !had_list && variables_of(&self.tree).is_empty() {
            remove_key(&mut self.tree, VARIABLES);
        }
    }

    pub fn rename(&mut self, index: usize, name: &str) {
        self.edit(index, |node| {
            node.insert_ordered("name", Node::string(name), ORDER);
        });
    }

    /// Changes the value of a plain variable and keeps its type.
    pub fn set_value(&mut self, index: usize, value: &str) -> Result<(), CoreError> {
        let Some(variable) = self.variable(index) else {
            return Ok(());
        };
        if variable.has_variants {
            return Err(CoreError::VariableHasVariants {
                name: variable.name,
            });
        }
        if variable.secret {
            return Err(CoreError::SecretValue {
                path: self.path.clone(),
                name: variable.name,
            });
        }
        if variable.value.as_deref() == Some(value) {
            return Ok(());
        }
        self.edit(index, |node| {
            let mut new = Node::string(value);
            if let Some(typed @ Node::Mapping(_)) = node.get("value") {
                let mut typed = typed.clone();
                typed.insert_ordered("data", new, &["type", "data"]);
                new = typed;
            }
            node.insert_ordered("value", new, ORDER);
        });
        Ok(())
    }

    pub fn set_disabled(&mut self, index: usize, disabled: bool) {
        self.edit(index, |node| {
            if disabled {
                node.insert_ordered("disabled", Node::plain("true"), ORDER);
            } else {
                remove_key(node, "disabled");
            }
        });
    }

    /// Marks a plain variable as secret. It returns the old value, so the caller can move it to
    /// the secret file.
    pub fn mark_secret(&mut self, index: usize) -> Result<Option<String>, CoreError> {
        let Some(variable) = self.variable(index).filter(|variable| !variable.secret) else {
            return Ok(None);
        };
        if variable.has_variants {
            return Err(CoreError::VariableHasVariants {
                name: variable.name,
            });
        }
        self.edit(index, |node| {
            let kind = remove_key(node, "value").and_then(|value| value.get("type").cloned());
            node.insert_ordered("secret", Node::plain("true"), ORDER);
            if let Some(kind) = kind {
                node.insert_ordered("type", kind, ORDER);
            }
        });
        Ok(variable.value)
    }

    /// Removes the secret mark. The value becomes empty.
    pub fn unmark_secret(&mut self, index: usize) {
        if !self.variable(index).is_some_and(|variable| variable.secret) {
            return;
        }
        self.edit(index, |node| {
            remove_key(node, "secret");
            let empty = Node::string("");
            let value = match remove_key(node, "type") {
                Some(kind) => {
                    Node::Mapping(vec![("type".to_owned(), kind), ("data".to_owned(), empty)])
                }
                None => empty,
            };
            node.insert_ordered("value", value, ORDER);
        });
    }

    /// Removes the value of a secret variable from the environment file. The user typed a new
    /// value, which goes to the secret file. A value with variants stays.
    pub fn drop_literal(&mut self, index: usize) {
        let literal = |v: EnvironmentVariable| v.secret && v.value.is_some() && !v.has_variants;
        if self.variable(index).is_some_and(literal) {
            self.edit(index, |node| drop(remove_key(node, "value")));
        }
    }

    /// The names of the plain variables with a credential name and a literal value. A value with
    /// variants cannot get the mark, so its name is not in the list.
    pub fn credential_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for variable in self.variables() {
            let value = variable.value.unwrap_or_default();
            if !variable.secret
                && !variable.has_variants
                && !value.is_empty()
                && !contains_token(&value)
                && is_secret_parameter(&variable.name)
                && !names.contains(&variable.name)
            {
                names.push(variable.name);
            }
        }
        names
    }

    /// The tree without the values of its secret variables.
    pub(super) fn without_literals(&self) -> Node {
        let mut tree = self.tree.clone();
        for node in variables_mut(&mut tree).into_iter().flatten() {
            if node.get("secret").and_then(Node::as_bool) == Some(true) {
                remove_key(node, "value");
            }
        }
        tree
    }

    /// True when a write of `tree` changes the file.
    pub(super) fn differs(&self, tree: &Node) -> bool {
        self.saved_tree.as_ref().unwrap_or(&self.tree) != tree
    }

    /// Prepares the write of a tree. The new content must be a file that the loader accepts.
    pub(super) fn prepare(&self, tree: &Node, target: &Path) -> Result<PreparedWrite, CoreError> {
        let text = emit(tree, FileKind::Environment);
        Environment::from_node(&parse(&text, target)?.node, target)?;
        write::prepare(target, text.as_bytes())
    }

    /// Makes a written tree the saved content.
    pub(super) fn written(&mut self, tree: Node, fingerprint: Fingerprint) {
        self.tree = tree;
        self.saved_tree = None;
        self.fingerprint = fingerprint;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(text: &str) -> EnvironmentDocument {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("dev.yml");
        std::fs::write(&path, text).unwrap();
        EnvironmentDocument::load("dev", path).unwrap()
    }

    fn text(document: &EnvironmentDocument) -> String {
        emit(document.tree(), FileKind::Environment)
    }

    const FILE: &str = "name: dev

variables:
  - name: host
    value: a.test
    description: The server
  - name: port
    value:
      type: number
      data: \"5\"
    extra: kept
  - name: mode
    value:
      - title: one
        value: \"1\"
      - title: two
        selected: true
        value: \"2\"
";

    #[test]
    fn an_empty_file_becomes_a_mapping_with_its_name() {
        let mut document = document("");
        assert!(document.variables().is_empty());
        assert!(!document.is_modified());
        assert_eq!(document.add(), 0);
        assert_eq!(
            text(&document),
            "name: dev\n\nvariables:\n  - name: \"\"\n    value: \"\"\n"
        );
        document.remove(0);
        assert!(!document.is_modified());
    }

    #[test]
    fn the_variables_have_the_sequence_and_the_marks_of_the_file() {
        let document = document(FILE);
        assert_eq!(text(&document), FILE);
        let variables = document.variables();
        let names: Vec<_> = variables.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["host", "port", "mode"]);
        let values: Vec<_> = variables.iter().map(|v| v.value.as_deref()).collect();
        assert_eq!(values, [Some("a.test"), Some("5"), Some("2")]);
        let variants: Vec<_> = variables.iter().map(|v| v.has_variants).collect();
        assert_eq!(variants, [false, false, true]);
        assert!(!format!("{variables:?}{document:?}").contains("a.test"));
    }

    #[test]
    fn each_plain_edit_changes_one_node() {
        let mut document = document(FILE);
        document.rename(0, "server");
        document.set_value(0, "b.test").unwrap();
        document.set_value(1, "6").unwrap();
        document.set_disabled(1, true);
        let expected = FILE
            .replace("name: host", "name: server")
            .replace("a.test", "b.test")
            .replace("data: \"5\"", "data: \"6\"")
            .replace("    extra: kept", "    disabled: true\n    extra: kept");
        assert_eq!(text(&document), expected);
        assert!(document.is_modified());
        document.set_disabled(1, false);
        document.set_value(1, "5").unwrap();
        document.set_value(0, "a.test").unwrap();
        document.rename(0, "host");
        assert!(!document.is_modified());
    }

    #[test]
    fn a_value_with_variants_is_read_only() {
        let mut document = document(FILE);
        let error = document.set_value(2, "3").unwrap_err();
        assert_eq!(error.key(), "error.environment.variants");
        let error = document.mark_secret(2).unwrap_err();
        assert_eq!(error.key(), "error.environment.variants");
        document.rename(2, "level");
        assert_eq!(text(&document), FILE.replace("name: mode", "name: level"));
    }

    #[test]
    fn a_wrong_index_has_no_effect_and_a_discard_goes_back() {
        let mut document = document(FILE);
        document.rename(9, "x");
        document.set_value(9, "x").unwrap();
        document.set_disabled(9, true);
        document.remove(9);
        document.unmark_secret(9);
        assert_eq!(document.mark_secret(9).unwrap(), None);
        assert!(!document.is_modified());
        document.remove(0);
        document.add();
        assert!(document.is_modified());
        document.discard_edits();
        assert_eq!(text(&document), FILE);
    }

    #[test]
    fn the_secret_mark_moves_the_value_out_and_keeps_the_type() {
        let mut document = document(FILE);
        assert_eq!(document.mark_secret(0).unwrap().as_deref(), Some("a.test"));
        assert_eq!(document.mark_secret(1).unwrap().as_deref(), Some("5"));
        let marked = text(&document);
        assert!(!marked.contains("a.test"), "{marked}");
        assert!(
            marked.contains("  - secret: true\n    name: host\n    description: The server\n"),
            "{marked}"
        );
        let port = "  - secret: true\n    name: port\n    type: number\n    extra: kept\n";
        assert!(marked.contains(port), "{marked}");
        let error = document.set_value(0, "x").unwrap_err();
        assert_eq!(error.key(), "error.write.secret_value");
        assert_eq!(document.mark_secret(0).unwrap(), None);
        document.unmark_secret(0);
        document.unmark_secret(1);
        let plain = text(&document);
        assert!(plain.contains("name: host\n    value: \"\"\n"), "{plain}");
        assert!(
            plain.contains("value:\n      type: number\n      data: \"\"\n    extra: kept"),
            "{plain}"
        );
        assert!(!plain.contains("secret"), "{plain}");
    }

    #[test]
    fn a_literal_secret_leaves_the_file() {
        let secret = "name: dev\nvariables:\n  - {secret: true, name: t, value: abc}\n";
        let mut document = document(secret);
        assert_eq!(document.variables()[0].value.as_deref(), Some("abc"));
        assert!(document.differs(&document.without_literals()));
        document.drop_literal(0);
        assert_eq!(document.variables()[0].value, None);
        assert!(document.is_modified());
    }

    #[test]
    fn a_credential_name_needs_a_literal_value() {
        let text = "variables:
  - {name: api_key, value: abc}
  - {name: token, value: '{{other}}'}
  - {name: password, value: ''}
  - {name: host, value: abc}
  - {secret: true, name: secret_key}
  - {name: my_secret, value: x, disabled: true}
  - {name: key2, value: [{title: a, value: b}]}
";
        assert_eq!(document(text).credential_names(), ["api_key", "my_secret"]);
    }

    #[test]
    fn a_damaged_file_gives_its_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("dev.yml");
        for (text, key) in [
            ("name: [\n", "error.yaml.syntax"),
            ("- a\n", "error.yaml.invalid_field"),
            ("variables: 3\n", "error.yaml.invalid_field"),
        ] {
            std::fs::write(&path, text).unwrap();
            let error = EnvironmentDocument::load("dev", path.clone()).unwrap_err();
            assert_eq!(error.key(), key, "{text}");
        }
    }
}
