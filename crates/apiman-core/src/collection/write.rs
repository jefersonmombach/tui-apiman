//! Atomic write with a conflict check and a comment check.

use std::fs::{self, File};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use tempfile::{Builder, NamedTempFile};

use crate::error::{CoreError, Limit};
use crate::limits::MAX_YAML_FILE_BYTES;
use crate::yaml::parse::parse;

/// The content that the loader read, or `Absent` for a new file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fingerprint {
    Absent,
    Content { length: u64, hash: u64 },
}

impl Fingerprint {
    /// The fingerprint of the bytes of a file.
    pub fn of(bytes: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write(bytes);
        Self::Content {
            length: bytes.len() as u64,
            hash: hasher.finish(),
        }
    }
}

/// The permissions of the caller for one write. Both are off by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WriteOptions {
    pub allow_comment_loss: bool,
    pub allow_overwrite: bool,
}

/// A temporary file with the new content. A drop deletes it and keeps the target.
#[derive(Debug)]
pub struct PreparedWrite {
    file: NamedTempFile,
    target: PathBuf,
    fingerprint: Fingerprint,
}

/// Writes the bytes to a temporary file in the directory of the target.
pub fn prepare(target: &Path, bytes: &[u8]) -> Result<PreparedWrite, CoreError> {
    prepare_with(target, bytes, false)
}

/// Like [`prepare`], for a file with secrets. Only the owner can read a new file (Unix). An
/// existing file keeps its permissions.
pub fn prepare_private(target: &Path, bytes: &[u8]) -> Result<PreparedWrite, CoreError> {
    prepare_with(target, bytes, true)
}

fn prepare_with(target: &Path, bytes: &[u8], private: bool) -> Result<PreparedWrite, CoreError> {
    let directory = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let io_error = |error: io::Error| CoreError::io(target, &error);
    let mut builder = Builder::new();
    builder.prefix(".apiman-").suffix(".tmp");
    // A new file gets the usual permissions of the user. The process mask applies.
    #[cfg(unix)]
    if private || !target.exists() {
        use std::os::unix::fs::PermissionsExt;
        let mode = if private { 0o600 } else { 0o666 };
        builder.permissions(fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = builder.tempfile_in(directory).map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    file.as_file().sync_all().map_err(io_error)?;
    Ok(PreparedWrite {
        file,
        target: target.to_path_buf(),
        fingerprint: Fingerprint::of(bytes),
    })
}

/// Replaces a file atomically. It keeps the permissions of an existing file.
///
/// It does not check the old content. After a failure, the old file is unchanged.
pub fn replace(target: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let prepared = prepare(target, bytes)?;
    if target.exists() {
        prepared.share_permissions()?;
    }
    let PreparedWrite { file, .. } = prepared;
    file.persist(target)
        .map(drop)
        .map_err(|failure| CoreError::io(target, &failure.error))
}

/// The bytes of a file, or `None` if it does not exist. It applies the size limit.
pub(super) fn read_limited(path: &Path) -> Result<Option<Vec<u8>>, CoreError> {
    let io_error = |error: io::Error| CoreError::io(path, &error);
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(error)),
        Ok(metadata) if !metadata.is_file() => {
            return Err(io_error(io::Error::from(io::ErrorKind::InvalidInput)));
        }
        Ok(_) => {}
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(io_error)?
        .take(MAX_YAML_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > MAX_YAML_FILE_BYTES {
        return Err(CoreError::LimitExceeded {
            path: path.to_path_buf(),
            limit: Limit::FileSize,
        });
    }
    Ok(Some(bytes))
}

/// The text of a YAML file.
pub(super) fn to_text(bytes: Vec<u8>, path: &Path) -> Result<String, CoreError> {
    String::from_utf8(bytes).map_err(|_| CoreError::YamlSyntax {
        path: path.to_path_buf(),
        line: 1,
        column: 1,
    })
}

impl PreparedWrite {
    /// Copies the permissions of the existing target to the temporary file.
    fn share_permissions(&self) -> Result<(), CoreError> {
        self.copy_permissions(&self.target)
    }

    /// Copies the permissions of a file to the temporary file.
    pub(super) fn copy_permissions(&self, source: &Path) -> Result<(), CoreError> {
        let io_error = |error: io::Error| CoreError::io(source, &error);
        let permissions = fs::metadata(source).map_err(io_error)?.permissions();
        self.file
            .as_file()
            .set_permissions(permissions)
            .map_err(io_error)
    }

    /// Checks the target and renames the temporary file over it.
    ///
    /// `expected` is the content that the caller loaded. The result identifies the new
    /// content.
    pub fn commit(
        self,
        expected: Fingerprint,
        options: WriteOptions,
    ) -> Result<Fingerprint, CoreError> {
        self.check(expected, options)?;
        self.persist(expected, options)
    }

    fn conflict(&self) -> CoreError {
        CoreError::WriteConflict {
            path: self.target.clone(),
        }
    }

    /// Checks the content of the target. It changes no file.
    pub(super) fn check(
        &self,
        expected: Fingerprint,
        options: WriteOptions,
    ) -> Result<(), CoreError> {
        let target = self.target.as_path();
        let current = read_limited(target)?;
        let found = current
            .as_deref()
            .map_or(Fingerprint::Absent, Fingerprint::of);
        if found != expected && !options.allow_overwrite {
            return Err(self.conflict());
        }
        if let Some(bytes) = current
            && !options.allow_comment_loss
        {
            let count = parse(&to_text(bytes, target)?, target)?.comment_count;
            if count > 0 {
                return Err(CoreError::CommentLoss {
                    path: target.to_path_buf(),
                    count,
                });
            }
        }
        Ok(())
    }

    /// Renames the temporary file over the target. The caller calls `check` first.
    pub(super) fn persist(
        self,
        expected: Fingerprint,
        options: WriteOptions,
    ) -> Result<Fingerprint, CoreError> {
        if self.target.exists() {
            self.share_permissions()?;
        }
        let conflict = self.conflict();
        let Self {
            file,
            target,
            fingerprint,
        } = self;
        // A new file must not replace a file that appeared after the check.
        let persisted = if expected == Fingerprint::Absent && !options.allow_overwrite {
            file.persist_noclobber(&target)
        } else {
            file.persist(&target)
        };
        match persisted {
            Ok(_) => Ok(fingerprint),
            Err(failure) if failure.error.kind() == io::ErrorKind::AlreadyExists => Err(conflict),
            Err(failure) => Err(CoreError::io(&target, &failure.error)),
        }
    }
}

#[cfg(test)]
mod replace_tests {
    use super::*;

    #[test]
    fn replace_creates_and_overwrites_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("report.json");
        replace(&target, b"first").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");
        replace(&target, b"second").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second");
    }

    #[cfg(unix)]
    #[test]
    fn replace_keeps_the_permissions_of_an_existing_file() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("report.json");
        fs::write(&target, b"old").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        replace(&target, b"new").unwrap();
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
        assert_eq!(fs::read(&target).unwrap(), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn a_new_private_file_is_readable_only_by_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join(".env.dev");
        let mode = || fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        let write = |bytes: &[u8], expected| {
            let prepared = prepare_private(&target, bytes).unwrap();
            prepared.persist(expected, WriteOptions::default()).unwrap()
        };
        let first = write(b"A=1\n", Fingerprint::Absent);
        assert_eq!(mode(), 0o600);
        // An existing file keeps its mode.
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        write(b"A=2\n", first);
        assert_eq!(mode(), 0o640);
        assert_eq!(fs::read(&target).unwrap(), b"A=2\n");
    }

    #[test]
    fn a_failed_replace_leaves_the_old_file() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("report.json");
        fs::write(&target, b"old").unwrap();
        // A missing parent directory fails before the old file is touched.
        let missing = directory.path().join("missing/report.json");
        assert!(replace(&missing, b"new").is_err());
        assert_eq!(fs::read(&target).unwrap(), b"old");
        // A directory cannot be replaced by a file.
        let folder = directory.path().join("folder");
        fs::create_dir(&folder).unwrap();
        assert!(replace(&folder, b"new").is_err());
        assert!(folder.is_dir());
    }
}
