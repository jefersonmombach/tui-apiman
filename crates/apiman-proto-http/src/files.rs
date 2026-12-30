//! Path permission checks for uploads and certificate files.
//!
//! The rules follow the "File paths" table of `contracts/http-payload.md`. The CA path does
//! not use these rules (FR-071).

#![cfg_attr(not(test), expect(dead_code, reason = "later tasks use each item"))]

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use apiman_core::collection::PathAccess;
use apiman_core::error::CoreError;

use crate::error;

/// A regular file that the request may send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadFile {
    /// The resolved path, with links removed.
    pub path: PathBuf,
    /// The size at the time of the check. The upload sends exactly this number of bytes.
    pub size: u64,
}

/// The files that one request may read.
#[derive(Clone, Debug, Default)]
pub struct FileScope {
    /// The collection root, or `None` for a request without a collection.
    root: Option<PathBuf>,
    /// The permitted paths outside the collection.
    permitted: Vec<PathBuf>,
}

impl FileScope {
    /// Creates the scope of one request.
    pub fn new(collection_root: Option<&Path>, permitted: &[PathBuf]) -> Self {
        Self {
            root: collection_root.map(Path::to_path_buf),
            permitted: permitted.to_vec(),
        }
    }

    /// Checks a regular file and returns it with its size. The file is opened one time, so
    /// that an unreadable file fails before the connect step.
    pub fn open_upload(&self, path: &Path) -> Result<UploadFile, CoreError> {
        let resolved = self.resolve(path)?;
        // The type check comes first, because an open call on a named pipe can block.
        let metadata = fs::metadata(&resolved).map_err(|error| CoreError::io(path, &error))?;
        if !metadata.is_file() {
            return Err(error::not_a_file(&path.display().to_string()));
        }
        File::open(&resolved).map_err(|error| CoreError::io(path, &error))?;
        Ok(UploadFile {
            path: resolved,
            size: metadata.len(),
        })
    }

    /// Resolves the path and applies the permission rule.
    fn resolve(&self, path: &Path) -> Result<PathBuf, CoreError> {
        let result = match &self.root {
            Some(root) => {
                let mut access = PathAccess::default();
                for permitted in &self.permitted {
                    access.permit(permitted);
                }
                access.check(root, path)
            }
            None => self.resolve_without_collection(path),
        };
        match result {
            Err(CoreError::Io { .. }) if !self.base().join(path).exists() => {
                Err(CoreError::NotFound {
                    path: path.to_path_buf(),
                })
            }
            other => other,
        }
    }

    /// The directory that a relative path starts from.
    fn base(&self) -> PathBuf {
        self.root
            .clone()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default()
    }

    /// Without a collection, only the permitted paths are allowed. `PathAccess::check` always
    /// permits its root, so this rule is separate.
    fn resolve_without_collection(&self, path: &Path) -> Result<PathBuf, CoreError> {
        let base = self.base();
        let target =
            fs::canonicalize(base.join(path)).map_err(|error| CoreError::io(path, &error))?;
        let allowed = self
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

    fn tree() -> (tempfile::TempDir, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("collection");
        fs::create_dir(&root).unwrap();
        (base, root)
    }

    #[test]
    fn regular_file_inside_the_collection_is_accepted() {
        let (_base, root) = tree();
        fs::write(root.join("data.bin"), b"12345").unwrap();
        let scope = FileScope::new(Some(&root), &[]);
        let upload = scope.open_upload(Path::new("data.bin")).unwrap();
        assert_eq!(upload.size, 5);
        assert!(upload.path.ends_with("data.bin"));
    }

    #[test]
    fn missing_file_gives_not_found() {
        let (_base, root) = tree();
        let scope = FileScope::new(Some(&root), &[]);
        let error = scope.open_upload(Path::new("none.bin")).unwrap_err();
        assert_eq!(error.key(), "error.file.not_found");
    }

    #[test]
    fn directory_is_not_a_file() {
        let (_base, root) = tree();
        fs::create_dir(root.join("sub")).unwrap();
        let scope = FileScope::new(Some(&root), &[]);
        let error = scope.open_upload(Path::new("sub")).unwrap_err();
        assert_eq!(error.key(), "error.http.not_a_file");
    }

    #[test]
    fn outside_path_needs_permission() {
        let (base, root) = tree();
        let outside = base.path().join("outside.bin");
        fs::write(&outside, b"x").unwrap();
        let scope = FileScope::new(Some(&root), &[]);
        let error = scope.open_upload(Path::new("../outside.bin")).unwrap_err();
        assert_eq!(error.key(), "error.file.outside_collection");

        let scope = FileScope::new(Some(&root), std::slice::from_ref(&outside));
        assert!(scope.open_upload(Path::new("../outside.bin")).is_ok());
    }

    #[test]
    fn without_a_collection_only_permitted_paths_are_allowed() {
        let (base, _root) = tree();
        let file = base.path().join("file.bin");
        fs::write(&file, b"abc").unwrap();
        let scope = FileScope::new(None, &[]);
        let error = scope.open_upload(&file).unwrap_err();
        assert_eq!(error.key(), "error.file.outside_collection");

        let scope = FileScope::new(None, &[base.path().to_path_buf()]);
        assert_eq!(scope.open_upload(&file).unwrap().size, 3);
    }

    #[cfg(unix)]
    #[test]
    fn named_pipe_is_not_a_file() {
        let (_base, root) = tree();
        let pipe = root.join("pipe");
        let status = std::process::Command::new("mkfifo").arg(&pipe).status();
        if !matches!(status, Ok(status) if status.success()) {
            return;
        }
        let scope = FileScope::new(Some(&root), &[]);
        let error = scope.open_upload(Path::new("pipe")).unwrap_err();
        assert_eq!(error.key(), "error.http.not_a_file");
    }
}
