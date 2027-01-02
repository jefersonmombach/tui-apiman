//! The custom token prefixes in `opencollection.yml` (R3).
//!
//! The map is at `extensions.tui-apiman.oauth2.tokenPrefixes`. Its keys are item paths, and the
//! key `.` is the collection. An absent entry means `Bearer`, and an empty text means no prefix.

use std::collections::BTreeMap;
use std::path::Path;

use super::scan::COLLECTION_FILE;
use super::write::{self, Fingerprint, PreparedWrite, WriteOptions};
use super::{Collection, WriteOutcome};
use crate::auth::DEFAULT_PREFIX;
use crate::error::CoreError;
use crate::yaml::Node;
use crate::yaml::emit::emit;
use crate::yaml::parse::parse;
use crate::yaml::schema::FileKind;
use crate::yaml::view::View;

const KEYS: [&str; 4] = ["extensions", "tui-apiman", "oauth2", "tokenPrefixes"];
const COLLECTION_KEY: &str = ".";

pub(super) type Prefixes = BTreeMap<String, String>;

/// The key of an item in the map. An empty path is the collection. The key uses `/` on all
/// systems.
pub fn prefix_key(item: &Path) -> String {
    let parts: Vec<_> = item.iter().map(|part| part.to_string_lossy()).collect();
    if parts.is_empty() {
        COLLECTION_KEY.to_owned()
    } else {
        parts.join("/")
    }
}

/// Reads the map of a collection file.
pub(super) fn read(root: &View<'_>) -> Result<Prefixes, CoreError> {
    let mut view = root.clone();
    for key in KEYS {
        match view.get(key)? {
            Some(next) => view = next,
            None => return Ok(Prefixes::new()),
        }
    }
    let entries = view.node.as_mapping().ok_or_else(|| view.invalid())?;
    entries
        .iter()
        .map(|(key, _)| Ok((key.clone(), view.required_text(key)?)))
        .collect()
}

/// Writes the map into the tree of a collection file. It removes an entry with the default
/// prefix and each empty map of this application. All other keys stay.
pub(super) fn write(tree: &mut Node, prefixes: &Prefixes) {
    fn set(node: &mut Node, keys: &[&str], map: Option<Node>) {
        if node.is_null() {
            *node = Node::mapping();
        }
        let Node::Mapping(entries) = node else {
            return;
        };
        let (key, rest) = keys.split_first().expect("the path has keys");
        let position = entries.iter().position(|(name, _)| name == key);
        if rest.is_empty() {
            match (position, map) {
                (Some(index), Some(map)) => entries[index].1 = map,
                (Some(index), None) => {
                    entries.remove(index);
                }
                (None, Some(map)) => entries.push(((*key).to_owned(), map)),
                (None, None) => {}
            }
            return;
        }
        let index = match position {
            Some(index) => index,
            None if map.is_none() => return,
            None => {
                entries.push(((*key).to_owned(), Node::mapping()));
                entries.len() - 1
            }
        };
        set(&mut entries[index].1, rest, map);
        if entries[index].1.as_mapping().is_some_and(<[_]>::is_empty) {
            entries.remove(index);
        }
    }
    let entries: Vec<(String, Node)> = prefixes
        .iter()
        .filter(|(_, prefix)| *prefix != DEFAULT_PREFIX)
        .map(|(key, prefix)| (key.clone(), Node::string(prefix)))
        .collect();
    let map = (!entries.is_empty()).then_some(Node::Mapping(entries));
    set(tree, &KEYS, map);
}

/// Sets the prefix of one item. The default prefix removes the entry.
pub(super) fn set(prefixes: &mut Prefixes, key: &str, prefix: &str) {
    if prefix == DEFAULT_PREFIX {
        prefixes.remove(key);
    } else {
        prefixes.insert(key.to_owned(), prefix.to_owned());
    }
}

/// A change of the collection file that is checked and ready.
pub(super) struct PreparedPrefixes {
    write: PreparedWrite,
    expected: Fingerprint,
    options: WriteOptions,
}

impl PreparedPrefixes {
    pub(super) fn persist(self) -> Result<(), CoreError> {
        self.write.persist(self.expected, self.options).map(drop)
    }
}

impl Collection {
    /// Prepares a change of the prefix map. The result is `None` when the map stays the same.
    ///
    /// It reads the file immediately before the change, so newer content of the file stays. The
    /// permission `allow_overwrite` has no effect.
    pub(super) fn prepare_prefixes(
        &self,
        change: impl FnOnce(&mut Prefixes),
        options: WriteOptions,
    ) -> Result<Option<PreparedPrefixes>, CoreError> {
        let options = WriteOptions {
            allow_overwrite: false,
            ..options
        };
        let relative = Path::new(COLLECTION_FILE);
        let content = if self.root().join(relative).exists() {
            let path = self.access().check(self.root(), relative)?;
            write::read_limited(&path)?.map(|bytes| (path, bytes))
        } else {
            None
        };
        let Some((path, bytes)) = content else {
            let mut prefixes = Prefixes::new();
            change(&mut prefixes);
            return if prefixes.is_empty() {
                Ok(None)
            } else {
                Err(CoreError::PrefixNeedsCollection)
            };
        };
        let expected = Fingerprint::of(&bytes);
        let mut tree = parse(&write::to_text(bytes, &path)?, &path)?.node;
        let old = read(&View::root(&tree, &path))?;
        let mut new = old.clone();
        change(&mut new);
        if new == old {
            return Ok(None);
        }
        if tree.is_null() {
            tree = Node::mapping();
        }
        self::write(&mut tree, &new);
        let text = emit(&tree, FileKind::Collection);
        parse(&text, &path)?;
        let write = write::prepare(&path, text.as_bytes())?;
        write.check(expected, options)?;
        Ok(Some(PreparedPrefixes {
            write,
            expected,
            options,
        }))
    }

    /// Saves a document and its changed prefix. `item` is the path of the item, relative to the
    /// root.
    ///
    /// It prepares and checks both files before it changes one of them. `options` is the
    /// permission for the file of the document, and `collection_options` is the permission for
    /// `opencollection.yml`.
    pub fn save_with_prefix(
        &self,
        item: &Path,
        document: &mut dyn PrefixDocument,
        options: WriteOptions,
        collection_options: WriteOptions,
    ) -> Result<WriteOutcome, CoreError> {
        let Some(prefix) = document.token_prefix().map(str::to_owned) else {
            return document.save_file(options);
        };
        let key = prefix_key(item);
        if key == COLLECTION_KEY {
            // The settings of the collection and the map are in the same file.
            return document.save_file(options);
        }
        let prefixes = self.prepare_prefixes(|map| set(map, &key, &prefix), collection_options)?;
        document.check_file(options)?;
        let changed = prefixes.is_some();
        if let Some(prefixes) = prefixes {
            prefixes.persist()?;
        }
        let outcome = document.save_file(options)?;
        document.set_token_prefix(None);
        Ok(if changed {
            WriteOutcome::Written
        } else {
            outcome
        })
    }
}

/// A document of an item that can have a custom token prefix.
pub trait PrefixDocument {
    /// The prefix that is not saved yet. `None` means that the prefix of the collection file
    /// applies.
    fn token_prefix(&self) -> Option<&str>;
    fn set_token_prefix(&mut self, prefix: Option<String>);
    /// All checks of a save. It changes no file.
    fn check_file(&self, options: WriteOptions) -> Result<(), CoreError>;
    /// Writes the file of the document.
    fn save_file(&mut self, options: WriteOptions) -> Result<WriteOutcome, CoreError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(text: &str) -> Node {
        parse(text, Path::new("opencollection.yml")).unwrap().node
    }

    fn prefixes(text: &str) -> Result<Prefixes, CoreError> {
        read(&View::root(&node(text), Path::new("opencollection.yml")))
    }

    const MAP: &str = "info:\n  name: a\n\nextensions:\n  other: 1\n  tui-apiman:\n    oauth2:\n      \
                       tokenPrefixes:\n        .: Token\n        users/get.yml: \"\"\n";

    #[test]
    fn reads_the_map_and_reports_an_incorrect_type() {
        let map = prefixes(MAP).unwrap();
        assert_eq!(map["."], "Token");
        assert_eq!(map["users/get.yml"], "");
        assert!(prefixes("info: {name: a}\n").unwrap().is_empty());
        let error = prefixes("extensions: {tui-apiman: {oauth2: {tokenPrefixes: {a: [1]}}}}\n")
            .unwrap_err();
        assert_eq!(error.key(), "error.yaml.invalid_field");
        assert_eq!(
            error.args()[1].1,
            "extensions.tui-apiman.oauth2.tokenPrefixes.a"
        );
    }

    #[test]
    fn a_change_sorts_the_keys_and_keeps_other_extensions() {
        let mut tree = node(MAP);
        let mut map = prefixes(MAP).unwrap();
        set(&mut map, "users", "JWT");
        write(&mut tree, &map);
        assert_eq!(
            emit(&tree, FileKind::Collection),
            MAP.replace("        users/get", "        users: JWT\n        users/get")
        );
        // The default prefix is absent, and the empty maps go.
        for key in [".", "users", "users/get.yml"] {
            set(&mut map, key, "Bearer");
        }
        write(&mut tree, &map);
        assert_eq!(
            emit(&tree, FileKind::Collection),
            "info:\n  name: a\n\nextensions:\n  other: 1\n"
        );
    }

    #[test]
    fn a_key_uses_slashes_and_a_dot_for_the_collection() {
        assert_eq!(prefix_key(Path::new("")), ".");
        assert_eq!(prefix_key(&Path::new("a").join("b.yml")), "a/b.yml");
    }
}
