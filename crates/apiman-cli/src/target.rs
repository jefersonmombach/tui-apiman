//! Collection root and run target resolution (cli.md, target rules).

use std::fs;
use std::path::{Path, PathBuf};

use apiman_core::collection::{Collection, IndexItem, ItemKind, PathAccess};
use apiman_core::error::CoreError;
use apiman_core::i18n::I18nCatalog;
use apiman_engine::options::RunTarget;
use apiman_engine::report::Message;

const COLLECTION_FILE: &str = "opencollection.yml";

/// The collection and the part of it that a run executes.
pub struct ResolvedTarget {
    pub collection: Collection,
    pub target: RunTarget,
    /// The target as the user wrote it. It appears in messages.
    pub display: PathBuf,
}

/// Resolves a target path. An error is the translated text, without a prefix.
pub fn resolve(path: &Path, catalog: &I18nCatalog) -> Result<ResolvedTarget, String> {
    let fail = |error: &CoreError| Message::from(error).translate(catalog);
    let metadata = fs::metadata(path).map_err(|error| fail(&CoreError::io(path, &error)))?;
    if !metadata.is_dir() && !metadata.is_file() {
        return Err(catalog.format(
            "cli.error.not_a_file",
            &[("path", &path.display().to_string())],
        ));
    }
    // Links of the parent directory are resolved. A link of the file itself is kept.
    let (real, is_dir) = if metadata.is_dir() {
        let real = fs::canonicalize(path).map_err(|error| fail(&CoreError::io(path, &error)))?;
        (real, true)
    } else {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        let parent = parent.unwrap_or(Path::new("."));
        let name = path.file_name().unwrap_or_default();
        let real = fs::canonicalize(parent)
            .map_err(|error| fail(&CoreError::io(parent, &error)))?
            .join(name);
        (real, false)
    };
    let start = if is_dir {
        real.as_path()
    } else {
        real.parent().unwrap_or(Path::new("/"))
    };
    let root = start
        .ancestors()
        .find(|dir| dir.join(COLLECTION_FILE).is_file())
        .unwrap_or(start)
        .to_path_buf();
    let collection = Collection::scan(&root, &PathAccess::default()).map_err(|e| fail(&e))?;
    let relative = real
        .strip_prefix(collection.root())
        .unwrap_or(Path::new(""));
    let shown = path.display().to_string();

    let target = if is_dir {
        if relative.as_os_str().is_empty() {
            RunTarget::Collection
        } else {
            match find(collection.items(), relative) {
                Some(item) if item.kind == ItemKind::Folder => RunTarget::Folder(item.id),
                _ => return Err(catalog.format("cli.error.no_requests", &[("path", &shown)])),
            }
        }
    } else {
        match find(collection.items(), relative) {
            // A file with a scan error gives that error.
            Some(item) if item.error.is_some() => {
                return Err(fail(
                    item.error
                        .as_ref()
                        .unwrap_or(&CoreError::NotFound { path: real.clone() }),
                ));
            }
            Some(item) if item.kind == ItemKind::Request => RunTarget::Request(item.id),
            _ => return Err(catalog.format("cli.error.not_a_request", &[("path", &shown)])),
        }
    };
    Ok(ResolvedTarget {
        collection,
        target,
        display: path.to_path_buf(),
    })
}

/// Finds the item with a relative path, at any depth.
fn find<'a>(items: &'a [IndexItem], path: &Path) -> Option<&'a IndexItem> {
    items.iter().find_map(|item| {
        if item.path == path {
            Some(item)
        } else {
            find(&item.children, path)
        }
    })
}
