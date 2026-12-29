//! Collections on disk.

pub mod document;
pub mod scan;
pub mod write;

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::CoreError;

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
