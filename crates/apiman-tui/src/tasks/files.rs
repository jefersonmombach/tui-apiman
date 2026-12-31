//! The file jobs (R3, FR-009, FR-046). Each job scans, applies one change, and scans again. The
//! blocking pool runs the work, so the event loop keeps drawing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use apiman_core::collection::{
    Collection, IndexItem, ItemId, ItemKind, RequestDocument, WriteOptions, file_stem,
};
use apiman_core::error::CoreError;
use apiman_engine::report::Message;
use tokio::sync::mpsc::UnboundedSender;

use super::{FileJob, OpenJob, Operation, SaveRequest};
use crate::app::{Action, SaveFailure, TaskEvent, TaskKind};
use crate::paths::typed_path;

/// Starts a job on the blocking pool. Its result is sent back as an `Action::Task`.
pub fn spawn(jobs: &UnboundedSender<Action>, job: FileJob) {
    let sender = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let kind = job.operation.kind();
        let generation = job.generation;
        let event = execute(&job);
        // A send fails only when the loop has ended, and then nobody needs the result.
        let _ = sender.send(Action::Task {
            kind,
            generation,
            event,
        });
    });
}

/// Starts a read of one request on the blocking pool.
pub fn spawn_open(jobs: &UnboundedSender<Action>, job: OpenJob) {
    let sender = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let generation = job.generation;
        let event = execute_open(&job);
        let _ = sender.send(Action::Task {
            kind: TaskKind::Open,
            generation,
            event,
        });
    });
}

/// Reads the request at the path. The result is a copy of the document, so the editor owns its
/// edits.
pub fn execute_open(job: &OpenJob) -> TaskEvent {
    let read = || -> Result<RequestDocument, CoreError> {
        let collection = Collection::scan(&job.root, &job.access)?;
        let id = item_id(&collection, &job.path)?;
        let document = collection.open(id)?;
        Ok((*document).clone())
    };
    match read() {
        Ok(document) => TaskEvent::Opened {
            path: job.path.clone(),
            document: Box::new(document),
        },
        Err(error) => TaskEvent::Failed {
            operation: "open",
            message: Message::new(error.key(), error.args()),
        },
    }
}

/// Starts a write of the open request on the blocking pool.
pub fn spawn_save(
    jobs: &UnboundedSender<Action>,
    path: PathBuf,
    document: RequestDocument,
    request: SaveRequest,
) {
    let sender = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let generation = request.generation;
        let event = execute_save(path, document, request.options);
        let _ = sender.send(Action::Task {
            kind: TaskKind::FileChange,
            generation,
            event,
        });
    });
}

/// Writes the document and returns the event. A conflict and a loss of comments each get their
/// own failure, so the dialog can offer the choices of FR-064 and FR-065.
pub fn execute_save(
    path: PathBuf,
    mut document: RequestDocument,
    options: WriteOptions,
) -> TaskEvent {
    match document.save(options) {
        Ok(_) => TaskEvent::Saved {
            path,
            document: Box::new(document),
        },
        Err(CoreError::WriteConflict { .. }) => TaskEvent::SaveFailed(SaveFailure::Conflict),
        Err(CoreError::CommentLoss { .. }) => TaskEvent::SaveFailed(SaveFailure::CommentLoss),
        Err(error) => {
            TaskEvent::SaveFailed(SaveFailure::Other(Message::new(error.key(), error.args())))
        }
    }
}

/// Runs a job and returns its event. The work does no output and no update of the state.
pub fn execute(job: &FileJob) -> TaskEvent {
    let started = Instant::now();
    if let Operation::ListEnvironments = job.operation {
        return match Collection::scan(&job.root, &job.access).and_then(|c| c.environments()) {
            Ok(names) => TaskEvent::Environments { names },
            Err(error) => TaskEvent::Failed {
                operation: "environments",
                message: Message::new(error.key(), error.args()),
            },
        };
    }
    match run(job) {
        Ok((collection, Some(to))) => match &job.operation {
            Operation::Rename { path, .. } => renamed(collection, path.clone(), to),
            _ => TaskEvent::Scanned {
                collection: Arc::new(collection),
                duration_ms: started.elapsed().as_millis(),
            },
        },
        Ok((collection, None)) => TaskEvent::Scanned {
            collection: Arc::new(collection),
            duration_ms: started.elapsed().as_millis(),
        },
        Err(error) => TaskEvent::Failed {
            operation: job.operation.name(),
            message: Message::new(error.key(), error.args()),
        },
    }
}

/// Runs the job. A rename also gives the path of the item after the rename.
fn run(job: &FileJob) -> Result<(Collection, Option<PathBuf>), CoreError> {
    // These two read another folder, so the old root is not used.
    match &job.operation {
        Operation::ChangeCollection { path } => {
            let path = typed_path(path);
            return Ok((Collection::scan(&path, &job.access)?, None));
        }
        Operation::CreateCollection { path } => {
            // An absolute path also gives a name to `.`.
            let path = typed_path(path);
            let path = std::path::absolute(&path).map_err(|error| CoreError::io(&path, &error))?;
            Collection::create(&path)?;
            return Ok((Collection::scan(&path, &job.access)?, None));
        }
        _ => {}
    }
    let before = Collection::scan(&job.root, &job.access)?;
    let to = match &job.operation {
        Operation::Rename { path, name, .. } => {
            let kind = item_at(before.items(), path)
                .map(|item| item.kind)
                .ok_or_else(|| CoreError::NotFound { path: path.clone() })?;
            let stem = file_stem(name)?;
            let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
            Some(match kind {
                ItemKind::Request => parent.join(format!("{stem}.yml")),
                _ => parent.join(stem),
            })
        }
        _ => None,
    };
    apply(&before, &job.operation)?;
    let after = match job.operation {
        Operation::Scan => before,
        _ => Collection::scan(&job.root, &job.access)?,
    };
    Ok((after, to))
}

/// The event of a rename. A request comes with its fresh document, so an open edit can be moved.
fn renamed(collection: Collection, from: PathBuf, to: PathBuf) -> TaskEvent {
    let document = match item_at(collection.items(), &to) {
        Some(item) if item.kind == ItemKind::Request => match collection.open(item.id) {
            Ok(document) => Some(Box::new(Arc::unwrap_or_clone(document))),
            Err(error) => {
                return TaskEvent::Failed {
                    operation: "rename",
                    message: Message::new(error.key(), error.args()),
                };
            }
        },
        _ => None,
    };
    TaskEvent::Renamed {
        collection: Arc::new(collection),
        from,
        to,
        document,
    }
}

/// The item of the index at this path, found at any depth.
fn item_at<'a>(items: &'a [IndexItem], path: &Path) -> Option<&'a IndexItem> {
    items.iter().find_map(|item| {
        if item.path.as_path() == path {
            Some(item)
        } else {
            item_at(&item.children, path)
        }
    })
}

fn apply(collection: &Collection, operation: &Operation) -> Result<(), CoreError> {
    match operation {
        Operation::Scan
        | Operation::ChangeCollection { .. }
        | Operation::CreateCollection { .. }
        | Operation::ListEnvironments => Ok(()),
        Operation::CreateRequest {
            parent,
            name,
            protocol,
        } => {
            let parent = optional_id(collection, parent.as_deref())?;
            collection
                .create_request(parent, name, protocol)
                .map(|_| ())
        }
        Operation::CreateFolder { parent, name } => {
            let parent = optional_id(collection, parent.as_deref())?;
            collection.create_folder(parent, name).map(|_| ())
        }
        Operation::Rename {
            path,
            name,
            allow_comment_loss,
        } => {
            let id = item_id(collection, path)?;
            let options = WriteOptions {
                allow_comment_loss: *allow_comment_loss,
                allow_overwrite: false,
            };
            collection.rename(id, name, options).map(|_| ())
        }
        Operation::Delete { path } => {
            let id = item_id(collection, path)?;
            collection.delete(id)
        }
    }
}

fn optional_id(collection: &Collection, path: Option<&Path>) -> Result<Option<ItemId>, CoreError> {
    path.map(|path| item_id(collection, path)).transpose()
}

/// The identifier of the item at a relative path, at any depth.
fn item_id(collection: &Collection, path: &Path) -> Result<ItemId, CoreError> {
    fn find(items: &[IndexItem], path: &Path) -> Option<ItemId> {
        items.iter().find_map(|item| {
            if item.path.as_path() == path {
                Some(item.id)
            } else {
                find(&item.children, path)
            }
        })
    }
    find(collection.items(), path).ok_or_else(|| CoreError::NotFound {
        path: path.to_path_buf(),
    })
}

/// The number of items of an index, at any depth.
pub fn item_count(items: &[IndexItem]) -> usize {
    items
        .iter()
        .map(|item| 1 + item_count(&item.children))
        .sum()
}
