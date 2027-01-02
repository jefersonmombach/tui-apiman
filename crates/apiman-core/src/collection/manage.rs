//! Create, rename, and delete of requests and folders (R6, FR-095 to FR-100).
//!
//! Each operation checks the path with `PathAccess::check` first. A link is never followed for
//! a delete: the link goes, and its target stays. The caller scans the collection again after a
//! success, because an `ItemId` belongs to one scan.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::document::RequestDocument;
use super::prefixes::{Prefixes, PreparedPrefixes, prefix_key};
use super::scan::{COLLECTION_FILE, ENVIRONMENT_DIR, FOLDER_FILE};
use super::write::{self, Fingerprint, WriteOptions};
use super::{Collection, IndexItem, ItemId, ItemKind};
use crate::error::CoreError;
use crate::protocol::ProtocolKind;
use crate::request::RequestModel;
use crate::yaml::Node;
use crate::yaml::emit::emit;
use crate::yaml::parse::parse;
use crate::yaml::schema::FileKind;

const REQUEST_EXTENSION: &str = "yml";

/// The version of the OpenCollection format in a new collection file.
pub(super) const FORMAT_VERSION: &str = "1.0.0";

/// The device names of Windows. A file with one of them as its first part is not usable there.
const RESERVED_WINDOWS: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The counts of a delete (data-model.md). `requests` counts the request files, and
/// `other_files` counts all other files and links, also each `folder.yml`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeletePreview {
    pub requests: usize,
    pub other_files: usize,
}

/// The file stem of an item name (R6). A character that is not allowed in a file name becomes
/// a minus sign. A name that is reserved gets a minus sign at its end. The name keeps its text
/// in the `name` field, so the stem is only the file name.
pub fn file_stem(name: &str) -> Result<String, CoreError> {
    let mut stem = safe_name(name)?;
    let request_file = format!("{stem}.{REQUEST_EXTENSION}");
    if [FOLDER_FILE, COLLECTION_FILE]
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(&request_file))
        || stem.eq_ignore_ascii_case(ENVIRONMENT_DIR)
    {
        stem.push('-');
    }
    Ok(stem)
}

/// The name as a file name that each system accepts. It has the rules of all names, and not the
/// reserved names of a collection.
pub(super) fn safe_name(name: &str) -> Result<String, CoreError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidName);
    }
    let mut stem: String = trimmed
        .chars()
        .map(|character| {
            if character.is_control() || "/\\:*?\"<>|".contains(character) {
                '-'
            } else {
                character
            }
        })
        .collect();
    // Windows removes trailing dots and spaces from names.
    let kept = stem.trim_end_matches(['.', ' ']).len();
    stem.truncate(kept);
    if stem.is_empty() || stem == "." || stem == ".." {
        return Err(CoreError::InvalidName);
    }
    let first_part = stem.split('.').next().unwrap_or_default();
    if RESERVED_WINDOWS
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(first_part))
    {
        stem.push('-');
    }
    Ok(stem)
}

/// True when a directory has an entry with this name, in any letter case. An entry named
/// `except` is not a conflict, so an item may change the case of its own name.
pub(super) fn name_in_use(
    directory: &Path,
    file: &str,
    except: Option<&str>,
) -> Result<bool, CoreError> {
    let io_error = |error: io::Error| CoreError::io(directory, &error);
    for entry in fs::read_dir(directory).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let existing = entry.file_name();
        let existing = existing.to_string_lossy();
        if Some(existing.as_ref()) == except {
            continue;
        }
        if existing.eq_ignore_ascii_case(file) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The sequence number of a new request. It is the highest of its siblings plus 1. A sibling
/// without a sequence number gives no sequence number to the new request (FR-095).
fn next_seq(siblings: &[IndexItem]) -> Option<f64> {
    if siblings.iter().any(|sibling| sibling.seq.is_none()) {
        return None;
    }
    let highest = siblings
        .iter()
        .filter_map(|sibling| sibling.seq)
        .fold(0.0_f64, f64::max);
    Some(highest + 1.0)
}

/// Sets a key of a mapping. A key that is not there is added at the end.
pub(super) fn set_key(node: &mut Node, key: &str, value: Node) {
    if let Node::Mapping(entries) = node {
        match entries.iter_mut().find(|(name, _)| name == key) {
            Some((_, existing)) => *existing = value,
            None => entries.push((key.to_owned(), value)),
        }
    }
}

/// The `info` mapping of a file, created when it is missing.
fn info_of(tree: &mut Node) -> &mut Node {
    let Node::Mapping(entries) = tree else {
        unreachable!("a file tree is a mapping");
    };
    let index = match entries.iter().position(|(name, _)| name == "info") {
        Some(index) => index,
        None => {
            entries.push(("info".to_owned(), Node::mapping()));
            entries.len() - 1
        }
    };
    &mut entries[index].1
}

fn io_error(path: &Path, error: io::Error) -> CoreError {
    CoreError::io(path, &error)
}

impl Collection {
    /// Makes a collection of a directory (FR-120). It writes `opencollection.yml` with the name of
    /// the directory, and it changes no other file. A directory that is not there is created, but
    /// its parent must exist.
    pub fn create(directory: &Path) -> Result<(), CoreError> {
        let name = directory.file_name().ok_or(CoreError::InvalidName)?;
        let name = name.to_string_lossy();
        let created = match fs::create_dir(directory) {
            Ok(()) => true,
            Err(_) if directory.is_dir() => false,
            Err(error) => return Err(io_error(directory, error)),
        };
        let write = || {
            if name_in_use(directory, COLLECTION_FILE, None)? {
                return Err(CoreError::NameInUse {
                    name: COLLECTION_FILE.to_owned(),
                });
            }
            let info = Node::Mapping(vec![("name".to_owned(), Node::string(&*name))]);
            let tree = Node::Mapping(vec![
                ("opencollection".to_owned(), Node::string(FORMAT_VERSION)),
                ("info".to_owned(), info),
            ]);
            let text = emit(&tree, FileKind::Collection);
            let file = directory.join(COLLECTION_FILE);
            // The new file must be one that the loader accepts.
            parse(&text, &file)?;
            write::prepare(&file, text.as_bytes())?
                .commit(Fingerprint::Absent, WriteOptions::default())
        };
        let written = write().map(|_| ());
        if written.is_err() && created {
            // The directory is empty, so it can go. A failure to remove it is not reported.
            let _ = fs::remove_dir(directory);
        }
        written
    }

    /// The item with this identifier, at any depth.
    fn find_item(&self, id: ItemId) -> Result<&IndexItem, CoreError> {
        fn walk(items: &[IndexItem], id: ItemId) -> Option<&IndexItem> {
            items.iter().find_map(|item| {
                if item.id == id {
                    Some(item)
                } else {
                    walk(&item.children, id)
                }
            })
        }
        walk(self.items(), id).ok_or_else(|| CoreError::NotFound {
            path: PathBuf::new(),
        })
    }

    /// The items inside a folder, or the root items.
    fn siblings(&self, parent: Option<ItemId>) -> Result<&[IndexItem], CoreError> {
        match parent {
            None => Ok(self.items()),
            Some(id) => {
                let folder = self.find_item(id)?;
                if folder.kind != ItemKind::Folder {
                    return Err(CoreError::NotFound {
                        path: folder.path.clone(),
                    });
                }
                Ok(&folder.children)
            }
        }
    }

    /// The directory of a parent, relative to the root.
    fn parent_dir(&self, parent: Option<ItemId>) -> Result<PathBuf, CoreError> {
        match parent {
            None => Ok(PathBuf::new()),
            Some(id) => {
                let folder = self.find_item(id)?;
                if folder.kind != ItemKind::Folder {
                    return Err(CoreError::NotFound {
                        path: folder.path.clone(),
                    });
                }
                Ok(folder.path.clone())
            }
        }
    }

    /// The absolute directory of a relative one, after the access check.
    fn checked_dir(&self, relative: &Path) -> Result<PathBuf, CoreError> {
        self.access().check(self.root(), relative)
    }

    /// Creates a request file in a folder, or in the root (FR-095, FR-099).
    pub fn create_request(
        &self,
        parent: Option<ItemId>,
        name: &str,
        protocol: &ProtocolKind,
    ) -> Result<PathBuf, CoreError> {
        let file = format!("{}.{REQUEST_EXTENSION}", file_stem(name)?);
        let seq = next_seq(self.siblings(parent)?);
        let relative_dir = self.parent_dir(parent)?;
        let directory = self.checked_dir(&relative_dir)?;
        if name_in_use(&directory, &file, None)? {
            return Err(CoreError::NameInUse {
                name: name.to_owned(),
            });
        }
        let path = directory.join(&file);
        let mut tree =
            RequestDocument::new(path.clone(), RequestModel::new(name, protocol.clone()))
                .tree()
                .clone();
        if let Some(seq) = seq {
            set_key(info_of(&mut tree), "seq", Node::plain(seq.to_string()));
        }
        let text = emit(&tree, FileKind::Request);
        // The new file must be one that the loader accepts.
        parse(&text, &path)?;
        write::prepare(&path, text.as_bytes())?
            .commit(Fingerprint::Absent, WriteOptions::default())?;
        Ok(relative_dir.join(file))
    }

    /// Creates a folder with its `folder.yml` file (FR-096, FR-099). The folder name is not
    /// unique in its letter case, and an existing directory is never replaced.
    pub fn create_folder(&self, parent: Option<ItemId>, name: &str) -> Result<PathBuf, CoreError> {
        let stem = file_stem(name)?;
        let relative_dir = self.parent_dir(parent)?;
        let directory = self.checked_dir(&relative_dir)?;
        if name_in_use(&directory, &stem, None)? {
            return Err(CoreError::NameInUse {
                name: name.to_owned(),
            });
        }
        let folder = directory.join(&stem);
        fs::create_dir(&folder).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                CoreError::NameInUse {
                    name: name.to_owned(),
                }
            } else {
                io_error(&folder, error)
            }
        })?;
        let info = Node::Mapping(vec![("name".to_owned(), Node::string(name))]);
        let tree = Node::Mapping(vec![("info".to_owned(), info)]);
        let text = emit(&tree, FileKind::Folder);
        let file = folder.join(FOLDER_FILE);
        let written = parse(&text, &file)
            .and_then(|_| write::prepare(&file, text.as_bytes()))
            .and_then(|prepared| prepared.commit(Fingerprint::Absent, WriteOptions::default()));
        if let Err(error) = written {
            // The folder is empty, so it can go. A failure to remove it is not reported.
            let _ = fs::remove_dir(&folder);
            return Err(error);
        }
        Ok(relative_dir.join(stem))
    }

    /// Renames a request or a folder (R6, FR-097). The `name` field gets the exact text. The
    /// file or the directory gets the file stem of the text.
    ///
    /// The custom token prefixes follow the item. `collection_options` is the permission for
    /// `opencollection.yml`, which changes only if the item or its content has a prefix.
    pub fn rename(
        &self,
        id: ItemId,
        name: &str,
        options: WriteOptions,
        collection_options: WriteOptions,
    ) -> Result<PathBuf, CoreError> {
        let item = self.find_item(id)?.clone();
        let stem = file_stem(name)?;
        let relative_dir = item.path.parent().unwrap_or(Path::new("")).to_path_buf();
        let directory = self.checked_dir(&relative_dir)?;
        let new_file = match item.kind {
            ItemKind::Request => format!("{stem}.{REQUEST_EXTENSION}"),
            ItemKind::Folder => stem.clone(),
        };
        let old_file = item
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if new_file != old_file && name_in_use(&directory, &new_file, Some(&old_file))? {
            return Err(CoreError::NameInUse {
                name: name.to_owned(),
            });
        }
        let source = self.checked_dir(&item.path)?;
        let target = directory.join(&new_file);
        let new_path = relative_dir.join(&new_file);
        let (old_key, new_key) = (prefix_key(&item.path), prefix_key(&new_path));
        // The new keys come before the rename, and the old keys go after it. A stop between the
        // two steps thus loses no prefix.
        let added = if old_key == new_key {
            None
        } else {
            self.prepare_prefixes(|map| copy_keys(map, &old_key, &new_key), collection_options)?
        };
        let moved = added.is_some();
        let add_keys = || added.map_or(Ok(()), PreparedPrefixes::persist);
        let renamed = match item.kind {
            ItemKind::Request => rename_request(&source, &target, name, options, add_keys),
            ItemKind::Folder => add_keys().and_then(|()| rename_folder(&source, &target, name)),
        };
        if moved {
            let unused = if renamed.is_ok() { &old_key } else { &new_key };
            let removed = self.remove_keys(unused);
            renamed?;
            removed?;
        } else {
            renamed?;
        }
        Ok(new_path)
    }

    /// Removes the prefixes of an item and its content. The comments of the file are already
    /// gone, because the first write had the permission for this.
    fn remove_keys(&self, key: &str) -> Result<(), CoreError> {
        let options = WriteOptions {
            allow_comment_loss: true,
            allow_overwrite: false,
        };
        let change = |map: &mut Prefixes| map.retain(|name, _| !belongs_to(name, key));
        match self.prepare_prefixes(change, options)? {
            Some(prepared) => prepared.persist(),
            None => Ok(()),
        }
    }

    /// The counts that a delete would remove (FR-098). A link counts as one file.
    pub fn delete_preview(&self, id: ItemId) -> Result<DeletePreview, CoreError> {
        let item = self.find_item(id)?;
        let mut preview = DeletePreview::default();
        match item.kind {
            ItemKind::Request => preview.requests = 1,
            ItemKind::Folder => {
                let path = self.root().join(&item.path);
                let (files, _) = count_entries(&path)?;
                preview.requests = count_requests(&item.children);
                preview.other_files = files.saturating_sub(preview.requests);
            }
        }
        Ok(preview)
    }

    /// Deletes a request or a folder with all its content (FR-098). A link is removed and its
    /// target stays. The custom token prefixes of the item go too, and `collection_options` is
    /// the permission for this change of `opencollection.yml`.
    pub fn delete(&self, id: ItemId, collection_options: WriteOptions) -> Result<(), CoreError> {
        let item = self.find_item(id)?;
        let key = prefix_key(&item.path);
        let change = |map: &mut Prefixes| map.retain(|name, _| !belongs_to(name, &key));
        // All checks come before the delete.
        let prefixes = self.prepare_prefixes(change, collection_options)?;
        self.delete_files(item)?;
        prefixes.map_or(Ok(()), PreparedPrefixes::persist)
    }

    fn delete_files(&self, item: &IndexItem) -> Result<(), CoreError> {
        let path = self.root().join(&item.path);
        let metadata = fs::symlink_metadata(&path).map_err(|error| io_error(&path, error))?;
        if metadata.file_type().is_symlink() {
            let parent = item.path.parent().unwrap_or(Path::new(""));
            self.checked_dir(parent)?;
            return fs::remove_file(&path).map_err(|error| io_error(&path, error));
        }
        let checked = self.checked_dir(&item.path)?;
        if metadata.is_dir() {
            fs::remove_dir_all(&checked).map_err(|error| io_error(&checked, error))
        } else {
            fs::remove_file(&checked).map_err(|error| io_error(&checked, error))
        }
    }
}

/// True when a key of the prefix map is the item or a part of its content.
fn belongs_to(name: &str, item: &str) -> bool {
    name.strip_prefix(item)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Adds the keys of a renamed item and its content. The old keys stay.
fn copy_keys(map: &mut Prefixes, old: &str, new: &str) {
    let copies: Vec<(String, String)> = map
        .iter()
        .filter(|(name, _)| belongs_to(name, old))
        .map(|(name, prefix)| (format!("{new}{}", &name[old.len()..]), prefix.clone()))
        .collect();
    map.extend(copies);
}

/// The request files of the subtree, counted from the index.
fn count_requests(items: &[IndexItem]) -> usize {
    items
        .iter()
        .map(|item| match item.kind {
            ItemKind::Request => 1 + count_requests(&item.children),
            ItemKind::Folder => count_requests(&item.children),
        })
        .sum()
}

/// The files and links below a directory, and the number of directories. A link is not
/// followed, so a link to another tree adds one entry and nothing more.
fn count_entries(path: &Path) -> Result<(usize, usize), CoreError> {
    let mut files = 0;
    let mut directories = 1;
    for entry in fs::read_dir(path).map_err(|error| io_error(path, error))? {
        let entry = entry.map_err(|error| io_error(path, error))?;
        let child = entry.path();
        let kind = entry.file_type().map_err(|error| io_error(&child, error))?;
        if kind.is_dir() {
            let (child_files, child_directories) = count_entries(&child)?;
            files += child_files;
            directories += child_directories;
        } else {
            files += 1;
        }
    }
    Ok((files, directories))
}

/// The steps of a request rename (R6). The new file is written first, and the old one is
/// deleted after it. `before_write` runs after the checks. A failed delete removes the new file, so the old item stays complete.
fn rename_request(
    source: &Path,
    target: &Path,
    name: &str,
    options: WriteOptions,
    before_write: impl FnOnce() -> Result<(), CoreError>,
) -> Result<(), CoreError> {
    let old_bytes = write::read_limited(source)?.ok_or_else(|| CoreError::NotFound {
        path: source.to_path_buf(),
    })?;
    let text = write::to_text(old_bytes, source)?;
    let parsed = parse(&text, source)?;
    if parsed.comment_count > 0 && !options.allow_comment_loss {
        return Err(CoreError::CommentLoss {
            path: source.to_path_buf(),
            count: parsed.comment_count,
        });
    }
    let mut tree = parsed.node;
    set_key(info_of(&mut tree), "name", Node::string(name));
    let new_text = emit(&tree, FileKind::Request);
    parse(&new_text, target)?;
    before_write()?;

    let same_file = target.file_name().map(|n| n.to_ascii_lowercase())
        == source.file_name().map(|n| n.to_ascii_lowercase());
    let differs_only_in_case = same_file && target != source;
    if differs_only_in_case {
        // One rename is enough, because both names are the same file on a case-blind system.
        fs::rename(source, target).map_err(|error| io_error(source, error))?;
        return write::replace(target, new_text.as_bytes());
    }
    write::prepare(target, new_text.as_bytes())?.commit(
        Fingerprint::Absent,
        WriteOptions {
            allow_comment_loss: options.allow_comment_loss,
            allow_overwrite: false,
        },
    )?;
    if let Err(error) = fs::remove_file(source) {
        // The old file stays. The new file goes, so only one copy remains.
        let _ = fs::remove_file(target);
        return Err(io_error(source, error));
    }
    Ok(())
}

/// The steps of a folder rename (R6). The new name is written into `folder.yml` first, and the
/// old content comes back if the directory cannot be renamed.
fn rename_folder(source: &Path, target: &Path, name: &str) -> Result<(), CoreError> {
    let folder_file = source.join(FOLDER_FILE);
    let old_content = write::read_limited(&folder_file)?;
    let new_text = match &old_content {
        Some(bytes) => {
            let text = write::to_text(bytes.clone(), &folder_file)?;
            let mut tree = parse(&text, &folder_file)?.node;
            set_key(info_of(&mut tree), "name", Node::string(name));
            Some(emit(&tree, FileKind::Folder))
        }
        None => {
            let file_stem = target.file_name().unwrap_or_default().to_string_lossy();
            if name == file_stem {
                None
            } else {
                let info = Node::Mapping(vec![("name".to_owned(), Node::string(name))]);
                let tree = Node::Mapping(vec![("info".to_owned(), info)]);
                Some(emit(&tree, FileKind::Folder))
            }
        }
    };
    if let Some(text) = &new_text {
        parse(text, &folder_file)?;
        write::replace(&folder_file, text.as_bytes())?;
    }
    let restore = || -> Result<(), CoreError> {
        match &old_content {
            Some(bytes) => write::replace(&folder_file, bytes),
            None if new_text.is_some() => {
                fs::remove_file(&folder_file).map_err(|error| io_error(&folder_file, error))
            }
            None => Ok(()),
        }
    };
    if let Err(error) = fs::rename(source, target) {
        let _ = restore();
        return Err(io_error(source, error));
    }
    Ok(())
}
