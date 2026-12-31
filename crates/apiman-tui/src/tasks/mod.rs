//! Background tasks: engine thread, file access, Git, and search.
//!
//! A task runs on the blocking pool. Its result is an `Action::Task`, which applies only when its
//! generation is the current one of its kind (R3). A file operation names its item by the
//! relative path, because an item id belongs to one scan.

pub mod engine;
pub mod files;
pub mod git;
pub mod viewer;

use std::path::PathBuf;

use apiman_core::collection::PathAccess;
use apiman_core::protocol::ProtocolKind;

use crate::app::TaskKind;

/// A change to the files of the collection, or a new scan of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    /// Reads the collection again, so the tree shows the files of the disk.
    Scan,
    /// Creates a request in the folder at `parent`, or in the root.
    CreateRequest {
        parent: Option<PathBuf>,
        name: String,
        protocol: ProtocolKind,
    },
    /// Creates a folder in the folder at `parent`, or in the root.
    CreateFolder {
        parent: Option<PathBuf>,
        name: String,
    },
    /// Renames the request or the folder at `path`.
    Rename {
        path: PathBuf,
        name: String,
        allow_comment_loss: bool,
    },
    /// Deletes the request or the folder at `path`.
    Delete { path: PathBuf },
    /// Opens the collection that contains this folder, or this file's folder.
    ChangeCollection { path: PathBuf },
    /// Makes a collection of this folder, and opens it.
    CreateCollection { path: PathBuf },
    /// Reads the names of the environments of the collection.
    ListEnvironments,
}

impl Operation {
    /// The name of the operation in the log.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::CreateRequest { .. } => "create_request",
            Self::CreateFolder { .. } => "create_folder",
            Self::Rename { .. } => "rename",
            Self::Delete { .. } => "delete",
            Self::ChangeCollection { .. } => "change_collection",
            Self::CreateCollection { .. } => "create_collection",
            Self::ListEnvironments => "environments",
        }
    }

    /// The kind of task. A scan has its own kind, and the other changes share one.
    pub fn kind(&self) -> TaskKind {
        match self {
            Self::Scan => TaskKind::Scan,
            Self::ChangeCollection { .. } | Self::CreateCollection { .. } => TaskKind::Open,
            Self::ListEnvironments => TaskKind::Scan,
            _ => TaskKind::FileChange,
        }
    }
}

/// A request to write the open document. The runtime copies the document from the editor, so
/// the job runs with the content that the user saw when the save started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveRequest {
    pub generation: u64,
    pub options: apiman_core::collection::WriteOptions,
}

/// A request to read. The job finds the item by its path and reads the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenJob {
    pub root: PathBuf,
    pub access: PathAccess,
    pub generation: u64,
    pub path: PathBuf,
}

/// One job for the blocking pool. It holds the collection location, so the job needs no
/// reference to the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileJob {
    pub root: PathBuf,
    pub access: PathAccess,
    pub generation: u64,
    pub operation: Operation,
}
