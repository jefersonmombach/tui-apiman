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
    let directory = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let io_error = |error: io::Error| CoreError::io(target, &error);
    let mut builder = Builder::new();
    builder.prefix(".apiman-").suffix(".tmp");
    // A new file gets the usual permissions of the user. The process mask applies.
    #[cfg(unix)]
    if !target.exists() {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    let mut file = builder.tempfile_in(directory).map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    file.as_file().sync_all().map_err(io_error)?;
    Ok(PreparedWrite {
        file,
        target: target.to_path_buf(),
        fingerprint: Fingerprint::of(bytes),
    })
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
    /// Checks the target and renames the temporary file over it.
    ///
    /// `expected` is the content that the caller loaded. The result identifies the new
    /// content.
    pub fn commit(
        self,
        expected: Fingerprint,
        options: WriteOptions,
    ) -> Result<Fingerprint, CoreError> {
        let target = self.target.as_path();
        let conflict = || CoreError::WriteConflict {
            path: target.to_path_buf(),
        };
        let current = read_limited(target)?;
        let found = current
            .as_deref()
            .map_or(Fingerprint::Absent, Fingerprint::of);
        if found != expected && !options.allow_overwrite {
            return Err(conflict());
        }
        let exists = current.is_some();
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
        if exists {
            let io_error = |error: io::Error| CoreError::io(target, &error);
            let permissions = fs::metadata(target).map_err(io_error)?.permissions();
            self.file
                .as_file()
                .set_permissions(permissions)
                .map_err(io_error)?;
        }
        // A new file must not replace a file that appeared after the check.
        let persisted = if expected == Fingerprint::Absent && !options.allow_overwrite {
            self.file.persist_noclobber(target)
        } else {
            self.file.persist(target)
        };
        match persisted {
            Ok(_) => Ok(self.fingerprint),
            Err(failure) if failure.error.kind() == io::ErrorKind::AlreadyExists => Err(conflict()),
            Err(failure) => Err(CoreError::io(target, &failure.error)),
        }
    }
}
