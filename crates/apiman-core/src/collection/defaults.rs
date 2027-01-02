//! The settings of a folder or a collection, as a document that a user can edit (R15).

use std::fmt;
use std::path::{Path, PathBuf};

use super::document::{Defaults, set_at, walk};
use super::manage::FORMAT_VERSION;
use super::prefixes::{self, PrefixDocument, prefix_key};
use super::scan::{COLLECTION_FILE, FOLDER_FILE};
use super::write::{self, Fingerprint, PreparedWrite, WriteOptions};
use super::{Collection, ItemId, ItemKind, WriteOutcome};
use crate::error::CoreError;
use crate::yaml::Node;
use crate::yaml::emit::emit;
use crate::yaml::parse::parse;
use crate::yaml::schema::FileKind;
use crate::yaml::view::View;

/// The section of the file that the descriptor paths start at.
const SECTION: &str = "request";

/// The item that has the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultsOwner {
    Collection,
    Folder(ItemId),
}

/// One `folder.yml` or `opencollection.yml` file. Its functions have the same rules as the
/// functions of `RequestDocument`.
#[derive(Clone)]
pub struct DefaultsDocument {
    owner: DefaultsOwner,
    /// The path of the item, relative to the root. It is empty for the collection.
    item: PathBuf,
    name: String,
    path: PathBuf,
    tree: Node,
    /// The tree before the first change.
    saved_tree: Option<Node>,
    fingerprint: Fingerprint,
    token_prefix: Option<String>,
}

impl fmt::Debug for DefaultsDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The tree can contain secrets.
        f.debug_struct("DefaultsDocument")
            .field("owner", &self.owner)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Collection {
    /// Opens the settings of a folder or of the collection. A missing file gives a document
    /// that the first save creates.
    pub fn open_defaults(&self, owner: DefaultsOwner) -> Result<DefaultsDocument, CoreError> {
        let (item, name, file) = match owner {
            DefaultsOwner::Collection => (PathBuf::new(), self.name(), COLLECTION_FILE),
            DefaultsOwner::Folder(id) => {
                let chain = self.chain(id)?;
                let folder = chain.last().filter(|item| item.kind == ItemKind::Folder);
                let folder = folder.ok_or_else(|| CoreError::NotFound {
                    path: self.root().to_path_buf(),
                })?;
                (folder.path.clone(), folder.name.as_str(), FOLDER_FILE)
            }
        };
        let directory = self.access().check(self.root(), &item)?;
        let mut path = directory.join(file);
        if path.exists() {
            path = self.access().check(self.root(), &item.join(file))?;
        }
        let bytes = write::read_limited(&path)?;
        let (mut tree, fingerprint) = match bytes {
            Some(bytes) => {
                let fingerprint = Fingerprint::of(&bytes);
                let tree = parse(&write::to_text(bytes, &path)?, &path)?.node;
                (tree, fingerprint)
            }
            None => (new_tree(owner, name), Fingerprint::Absent),
        };
        if tree.is_null() {
            tree = new_tree(owner, name);
        }
        let document = DefaultsDocument {
            owner,
            item,
            name: name.to_owned(),
            path,
            tree,
            saved_tree: None,
            fingerprint,
            token_prefix: None,
        };
        document.defaults()?;
        Ok(document)
    }
}

/// The content of a file that does not exist yet.
fn new_tree(owner: DefaultsOwner, name: &str) -> Node {
    let info = Node::Mapping(vec![("name".to_owned(), Node::string(name))]);
    let info = ("info".to_owned(), info);
    Node::Mapping(match owner {
        DefaultsOwner::Collection => vec![
            ("opencollection".to_owned(), Node::string(FORMAT_VERSION)),
            info,
        ],
        DefaultsOwner::Folder(_) => vec![info],
    })
}

impl DefaultsDocument {
    pub fn owner(&self) -> DefaultsOwner {
        self.owner
    }

    /// The path of the folder, relative to the root. It is empty for the collection.
    pub fn item(&self) -> &Path {
        &self.item
    }

    /// The name of the folder or the collection.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The file. It can be absent before the first save.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The tree of the full file.
    pub fn tree(&self) -> &Node {
        &self.tree
    }

    fn kind(&self) -> FileKind {
        match self.owner {
            DefaultsOwner::Collection => FileKind::Collection,
            DefaultsOwner::Folder(_) => FileKind::Folder,
        }
    }

    /// The defaults with the unsaved edits.
    pub fn defaults(&self) -> Result<Defaults, CoreError> {
        Defaults::from_node(&self.tree, self.kind(), &self.path)
    }

    /// The node at a descriptor path. The path starts at the section `request`.
    pub fn field(&self, path: &str) -> Option<&Node> {
        walk(&self.tree, SECTION, path)
    }

    /// The node at the same path in the saved file.
    pub fn saved_field(&self, path: &str) -> Option<&Node> {
        walk(
            self.saved_tree.as_ref().unwrap_or(&self.tree),
            SECTION,
            path,
        )
    }

    /// Changes or removes a node. An error changes nothing.
    pub fn set_field(&mut self, path: &str, value: Option<Node>) -> Result<(), CoreError> {
        if value.is_none() && self.field(path).is_none() {
            return Ok(());
        }
        let mut tree = self.tree.clone();
        if set_at(&mut tree, SECTION, path, value).is_none() {
            return Err(CoreError::InvalidField {
                path: self.path.clone(),
                field: format!("{SECTION}.{path}"),
            });
        }
        Defaults::from_node(&tree, self.kind(), &self.path)?;
        if self.saved_tree.is_none() {
            self.saved_tree = Some(self.tree.clone());
        }
        self.tree = tree;
        Ok(())
    }

    /// True when the tree or the prefix differs from the saved files.
    pub fn is_modified(&self) -> bool {
        self.token_prefix.is_some() || self.tree_is_modified()
    }

    fn tree_is_modified(&self) -> bool {
        self.saved_tree
            .as_ref()
            .is_some_and(|saved| *saved != self.tree)
    }

    /// Goes back to the saved content.
    pub fn discard_edits(&mut self) -> Result<(), CoreError> {
        if let Some(saved) = self.saved_tree.take() {
            self.tree = saved;
        }
        self.token_prefix = None;
        Ok(())
    }

    /// The prefix that is not saved yet. `None` means that the prefix of the collection file
    /// applies.
    pub fn token_prefix(&self) -> Option<&str> {
        self.token_prefix.as_deref()
    }

    pub fn set_token_prefix(&mut self, prefix: Option<String>) {
        self.token_prefix = prefix;
    }

    /// Puts the unsaved edits on a new read of the same settings, for example after a rename of the
    /// folder. The prefix that is not saved yet stays too.
    pub fn rebase(&mut self, fresh: Self) {
        let edited = self
            .tree_is_modified()
            .then(|| self.tree.get(SECTION).cloned());
        let prefix = self.token_prefix.take();
        *self = fresh;
        self.token_prefix = prefix;
        if let (Some(section), Node::Mapping(entries)) = (edited, &mut self.tree) {
            let saved = Node::Mapping(entries.clone());
            entries.retain(|(key, _)| key != SECTION);
            entries.extend(section.map(|section| (SECTION.to_owned(), section)));
            self.saved_tree = Some(saved);
        }
    }

    /// The tree for the file. The settings of the collection contain the prefix too.
    fn new_content(&self) -> Result<Option<Node>, CoreError> {
        let mut tree = self.tree.clone();
        let mut changed = self.tree_is_modified();
        if let (DefaultsOwner::Collection, Some(prefix)) = (self.owner, &self.token_prefix) {
            let mut map = prefixes::read(&View::root(&tree, &self.path))?;
            prefixes::set(&mut map, &prefix_key(&self.item), prefix);
            prefixes::write(&mut tree, &map);
            changed |= tree != self.tree;
        }
        Ok(changed.then_some(tree))
    }

    fn prepare(&self, tree: &Node) -> Result<PreparedWrite, CoreError> {
        let text = emit(tree, self.kind());
        // The new content must be a file that the loader accepts.
        parse(&text, &self.path)?;
        write::prepare(&self.path, text.as_bytes())
    }

    /// Writes the file atomically. A prefix of a folder needs `Collection::save_with_prefix`.
    pub fn save(&mut self, options: WriteOptions) -> Result<WriteOutcome, CoreError> {
        let Some(tree) = self.new_content()? else {
            if self.owner == DefaultsOwner::Collection {
                self.token_prefix = None;
            }
            return Ok(WriteOutcome::Unchanged);
        };
        self.fingerprint = self.prepare(&tree)?.commit(self.fingerprint, options)?;
        self.tree = tree;
        self.saved_tree = None;
        if self.owner == DefaultsOwner::Collection {
            self.token_prefix = None;
        }
        Ok(WriteOutcome::Written)
    }
}

impl PrefixDocument for DefaultsDocument {
    fn token_prefix(&self) -> Option<&str> {
        self.token_prefix()
    }

    fn set_token_prefix(&mut self, prefix: Option<String>) {
        self.set_token_prefix(prefix);
    }

    fn check_file(&self, options: WriteOptions) -> Result<(), CoreError> {
        match self.new_content()? {
            Some(tree) => self.prepare(&tree)?.check(self.fingerprint, options),
            None => Ok(()),
        }
    }

    fn save_file(&mut self, options: WriteOptions) -> Result<WriteOutcome, CoreError> {
        self.save(options)
    }
}
