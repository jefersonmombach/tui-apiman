//! Collections on disk.

pub mod defaults;
pub mod document;
mod environment_document;
mod environments;
mod manage;
mod merge;
mod prefixes;
pub mod scan;
pub mod write;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

pub use defaults::{DefaultsDocument, DefaultsOwner};
pub use document::{Defaults, RequestDocument, WriteOutcome};
pub use environment_document::{EnvironmentDocument, EnvironmentVariable};
pub use environments::{
    CreatedEnvironment, EnvironmentEntry, EnvironmentState, EnvironmentSummary,
    EnvironmentWriteOptions, SecretChange, environment_name,
};
pub use manage::{DeletePreview, file_stem};
pub use prefixes::{PrefixDocument, prefix_key};
pub use write::WriteOptions;

use crate::error::{CoreError, FileWarning};
use crate::protocol::ProtocolKind;
use crate::variables::environment::Environment;
use crate::yaml::Node;
use crate::yaml::parse::parse;
use crate::yaml::schema::FileKind;
pub use scan::COLLECTION_FILE;
use scan::{ENVIRONMENT_DIR, FOLDER_FILE, Scanner};

/// The identifier of one item of one scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ItemId(u32);

/// The type of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Folder,
    Request,
}

/// The metadata of one folder or request. It has no headers, body, or assertions.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexItem {
    pub id: ItemId,
    pub kind: ItemKind,
    /// The path of the file or folder, relative to the collection root.
    pub path: PathBuf,
    pub name: String,
    /// `None` for a folder, and for a request with a damaged `info` section.
    pub protocol: Option<ProtocolKind>,
    pub seq: Option<f64>,
    pub tags: Vec<String>,
    /// The error that the scan found.
    pub error: Option<CoreError>,
    pub children: Vec<IndexItem>,
}

/// The index of a collection directory. It parses a file only when the caller asks for it.
#[derive(Debug)]
pub struct Collection {
    root: PathBuf,
    access: PathAccess,
    name: String,
    has_file: bool,
    items: Vec<IndexItem>,
    /// The child positions from the root to each item, in the order of the identifiers.
    positions: Vec<Vec<usize>>,
    cache: Mutex<HashMap<ItemId, Arc<RequestDocument>>>,
    defaults: OnceLock<Arc<Defaults>>,
    folder_defaults: Mutex<HashMap<ItemId, Arc<Defaults>>>,
    warnings: Mutex<Vec<FileWarning>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each update is one insert, so the data stays valid after a panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn locate(items: &[IndexItem], prefix: &mut Vec<usize>, positions: &mut Vec<(ItemId, Vec<usize>)>) {
    for (index, item) in items.iter().enumerate() {
        prefix.push(index);
        positions.push((item.id, prefix.clone()));
        locate(&item.children, prefix, positions);
        prefix.pop();
    }
}

impl Collection {
    /// The nearest directory with an `opencollection.yml` file, or `start`. `start` must be a
    /// directory.
    pub fn find_root(start: &Path) -> PathBuf {
        start
            .ancestors()
            .find(|dir| dir.join(COLLECTION_FILE).is_file())
            .unwrap_or(start)
            .to_path_buf()
    }

    /// Reads the directory tree and the `info` section of each file.
    pub fn scan(root: &Path, access: &PathAccess) -> Result<Self, CoreError> {
        let root = fs::canonicalize(root).map_err(|error| CoreError::io(root, &error))?;
        let mut scanner = Scanner::new(&root, access);
        let items = scanner.directory(Path::new(""), 0)?;
        let name = scanner.collection_name();
        let has_file = root.join(COLLECTION_FILE).is_file();
        let mut positions = Vec::new();
        locate(&items, &mut Vec::new(), &mut positions);
        positions.sort_by_key(|(id, _)| id.0);
        Ok(Self {
            positions: positions
                .into_iter()
                .map(|(_, position)| position)
                .collect(),
            root,
            access: access.clone(),
            name,
            has_file,
            items,
            cache: Mutex::default(),
            defaults: OnceLock::new(),
            folder_defaults: Mutex::default(),
            warnings: Mutex::default(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn access(&self) -> &PathAccess {
        &self.access
    }

    /// The name of the collection.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// True when the root has an `opencollection.yml` file. A folder without it also opens.
    pub fn has_file(&self) -> bool {
        self.has_file
    }

    /// The items of the root directory, in run order.
    pub fn items(&self) -> &[IndexItem] {
        &self.items
    }

    /// The item and the folders that contain it, from the root.
    fn chain(&self, id: ItemId) -> Result<Vec<&IndexItem>, CoreError> {
        let position = self
            .positions
            .get(id.0 as usize)
            .ok_or_else(|| CoreError::NotFound {
                path: self.root.clone(),
            })?;
        let mut items = self.items.as_slice();
        Ok(position
            .iter()
            .map(|&index| {
                let item = &items[index];
                items = &item.children;
                item
            })
            .collect())
    }

    /// Reads and parses one request file. The result stays in the cache.
    pub fn open(&self, id: ItemId) -> Result<Arc<RequestDocument>, CoreError> {
        if let Some(document) = lock(&self.cache).get(&id) {
            return Ok(Arc::clone(document));
        }
        let chain = self.chain(id)?;
        let Some(item) = chain.last().filter(|item| item.kind == ItemKind::Request) else {
            return Err(CoreError::NotFound {
                path: self.root.clone(),
            });
        };
        // The file can have changed into a link after the scan.
        let path = self.access.check(&self.root, &item.path)?;
        let folder = item.path.parent().unwrap_or(Path::new("")).to_path_buf();
        let document = Arc::new(RequestDocument::load(path, folder)?);
        lock(&self.cache).insert(id, Arc::clone(&document));
        Ok(document)
    }

    /// True when the cache holds the document of an item.
    pub fn is_loaded(&self, id: ItemId) -> bool {
        lock(&self.cache).contains_key(&id)
    }

    /// Removes a document from the cache.
    pub fn unload(&self, id: ItemId) {
        lock(&self.cache).remove(&id);
    }

    /// The folders of an item, with the nearest folder first. A folder item is its own nearest
    /// folder. The sequence is equal to the one of `folder_defaults`.
    pub fn folders(&self, id: ItemId) -> Result<Vec<&IndexItem>, CoreError> {
        let chain = self.chain(id)?.into_iter().rev();
        Ok(chain.filter(|item| item.kind == ItemKind::Folder).collect())
    }

    /// The tree of a file, or `None` if the file does not exist.
    fn read_tree(&self, relative: &Path) -> Result<Option<(Node, PathBuf)>, CoreError> {
        if fs::symlink_metadata(self.root.join(relative)).is_err() {
            return Ok(None);
        }
        let path = self.access.check(&self.root, relative)?;
        let Some(bytes) = write::read_limited(&path)? else {
            return Ok(None);
        };
        let node = parse(&write::to_text(bytes, &path)?, &path)?.node;
        Ok(Some((node, path)))
    }

    fn add_warnings(&self, new: Vec<FileWarning>) {
        let mut warnings = lock(&self.warnings);
        for warning in new {
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
    }

    fn read_defaults(&self, file: &Path, kind: FileKind) -> Result<Arc<Defaults>, CoreError> {
        let Some((node, path)) = self.read_tree(file)? else {
            return Ok(Arc::default());
        };
        let defaults = Defaults::from_node(&node, kind, &path)?;
        self.add_warnings(defaults.warnings.clone());
        Ok(Arc::new(defaults))
    }

    /// The defaults of `opencollection.yml`.
    pub fn defaults(&self) -> Result<Arc<Defaults>, CoreError> {
        if let Some(defaults) = self.defaults.get() {
            return Ok(Arc::clone(defaults));
        }
        let defaults = self.read_defaults(Path::new(COLLECTION_FILE), FileKind::Collection)?;
        Ok(Arc::clone(self.defaults.get_or_init(|| defaults)))
    }

    /// The defaults of the folders of an item, with the nearest folder first. A folder item
    /// is its own nearest folder.
    pub fn folder_defaults(&self, id: ItemId) -> Result<Vec<Arc<Defaults>>, CoreError> {
        self.folders(id)?
            .into_iter()
            .map(|folder| {
                if let Some(defaults) = lock(&self.folder_defaults).get(&folder.id) {
                    return Ok(Arc::clone(defaults));
                }
                // The scan reads `info`. A damaged `info` damages the full file.
                if let Some(error) = &folder.error {
                    return Err(error.clone());
                }
                let file = folder.path.join(FOLDER_FILE);
                let defaults = self.read_defaults(&file, FileKind::Folder)?;
                lock(&self.folder_defaults).insert(folder.id, Arc::clone(&defaults));
                Ok(defaults)
            })
            .collect()
    }

    /// The warnings of the collection, folder, and environment files that were parsed.
    pub fn warnings(&self) -> Vec<FileWarning> {
        lock(&self.warnings).clone()
    }

    /// The environment names, sorted. It reads only the directory. A missing directory gives
    /// an empty list.
    pub fn environments(&self) -> Result<Vec<String>, CoreError> {
        let directory = self.root.join(ENVIRONMENT_DIR);
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(CoreError::io(&directory, &error)),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| CoreError::io(&directory, &error))?;
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "yml")
                && path.is_file()
                && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
            {
                names.push(stem.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    /// Reads `environments/<name>.yml`.
    pub fn environment(&self, name: &str) -> Result<Environment, CoreError> {
        Ok(self.environment_with_warnings(name)?.0)
    }

    /// Reads `environments/<name>.yml` and returns the warnings of this file.
    pub fn environment_with_warnings(
        &self,
        name: &str,
    ) -> Result<(Environment, Vec<FileWarning>), CoreError> {
        let unknown = || CoreError::UnknownEnvironment {
            name: name.to_owned(),
        };
        if name.is_empty() || name.contains(['/', '\\']) {
            return Err(unknown());
        }
        let file = Path::new(ENVIRONMENT_DIR).join(format!("{name}.yml"));
        let (node, path) = self.read_tree(&file)?.ok_or_else(unknown)?;
        let (environment, warnings) = Environment::from_node(&node, &path)?;
        self.add_warnings(warnings.clone());
        Ok((environment, warnings))
    }

    /// Reads an environment file that the caller selects. The file can be outside the collection.
    ///
    /// The file gives no permission to `PathAccess`. Its paths still start at the collection
    /// root and obey the collection rules when the engine uses them.
    pub fn environment_from_file(
        &self,
        path: &Path,
    ) -> Result<(Environment, Vec<FileWarning>), CoreError> {
        let bytes = write::read_limited(path)?.ok_or_else(|| CoreError::NotFound {
            path: path.to_path_buf(),
        })?;
        let node = parse(&write::to_text(bytes, path)?, path)?.node;
        Environment::from_node(&node, path)
    }
}

/// The paths outside a collection that the caller permits. It is empty by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathAccess {
    permitted: Vec<PathBuf>,
}

impl PathAccess {
    /// Permits one file, or one directory with all its content.
    pub fn permit(&mut self, path: impl Into<PathBuf>) {
        self.permitted.push(path.into());
    }

    /// Returns the canonical form of `path`. A relative path starts at `root`. Links are
    /// resolved before the check.
    pub fn check(&self, root: &Path, path: &Path) -> Result<PathBuf, CoreError> {
        let canonical = |path: &Path| fs::canonicalize(path).map_err(|e| CoreError::io(path, &e));
        let root = canonical(root)?;
        let target = canonical(&root.join(path))?;
        let allowed = target.starts_with(&root)
            || self
                .permitted
                .iter()
                .filter_map(|permitted| fs::canonicalize(permitted).ok())
                .any(|permitted| target.starts_with(permitted));
        if allowed {
            Ok(target)
        } else {
            Err(CoreError::OutsideCollection {
                path: path.to_path_buf(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_outside_paths_without_permission() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("collection");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("in.yml"), "").unwrap();
        fs::write(base.path().join("out.env"), "").unwrap();

        let mut access = PathAccess::default();
        assert!(access.check(&root, Path::new("in.yml")).is_ok());
        let outside = Path::new("../out.env");
        let error = access.check(&root, outside).unwrap_err();
        assert_eq!(error.key(), "error.file.outside_collection");
        let missing = access.check(&root, Path::new("none")).unwrap_err();
        assert_eq!(missing.key(), "error.file.not_found");

        access.permit(base.path().join("out.env"));
        assert!(access.check(&root, outside).is_ok());
    }

    #[test]
    fn find_root_climbs_to_the_nearest_collection_file() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("top");
        let nested = root.join("a").join("b");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join(COLLECTION_FILE), "info:\n  name: t\n").unwrap();
        assert_eq!(Collection::find_root(&nested), root);
        assert_eq!(Collection::find_root(&root), root);
        assert_eq!(Collection::find_root(base.path()), base.path());
    }

    #[test]
    fn environments_are_sorted_and_missing_directory_is_empty() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("collection");
        fs::create_dir(&root).unwrap();
        let collection = Collection::scan(&root, &PathAccess::default()).unwrap();
        assert!(collection.environments().unwrap().is_empty());

        let environments = root.join(ENVIRONMENT_DIR);
        fs::create_dir(&environments).unwrap();
        fs::write(environments.join("staging.yml"), "").unwrap();
        fs::write(environments.join("dev.yml"), "").unwrap();
        fs::write(environments.join("notes.txt"), "").unwrap();
        fs::create_dir(environments.join("folder.yml")).unwrap();
        assert_eq!(collection.environments().unwrap(), ["dev", "staging"]);
    }

    #[test]
    fn environment_from_file_reads_outside_the_collection() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("collection");
        fs::create_dir(&root).unwrap();
        let collection = Collection::scan(&root, &PathAccess::default()).unwrap();

        let outside = base.path().join("ci.yml");
        fs::write(
            &outside,
            "variables:\n  - name: host\n    value: example.test\nclientCertificates:\n  - domain: example.test\n    type: pem\n    certificateFilePath: certs/client.pem\n    privateKeyFilePath: certs/client.key\n",
        )
        .unwrap();
        let (environment, _) = collection.environment_from_file(&outside).unwrap();
        assert_eq!(environment.variables.len(), 1);
        assert_eq!(environment.client_certificates.len(), 1);
        // The paths stay relative. The collection rules apply later.
        assert!(matches!(
            &environment.client_certificates[0].files,
            crate::request::CertificateFiles::Pem { certificate, .. }
                if certificate == Path::new("certs/client.pem")
        ));

        let missing = collection
            .environment_from_file(&base.path().join("none.yml"))
            .unwrap_err();
        assert_eq!(missing.key(), "error.file.not_found");
    }

    #[cfg(unix)]
    #[test]
    fn resolves_links_before_the_check() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("collection");
        fs::create_dir(&root).unwrap();
        fs::write(base.path().join("secret"), "").unwrap();
        std::os::unix::fs::symlink(base.path().join("secret"), root.join("link")).unwrap();
        let result = PathAccess::default().check(&root, Path::new("link"));
        assert_eq!(result.unwrap_err().key(), "error.file.outside_collection");
    }
}
