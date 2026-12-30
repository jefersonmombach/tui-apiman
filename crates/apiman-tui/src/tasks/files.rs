//! The file jobs (R3, FR-009, FR-046). Each job scans, applies one change, and scans again. The
//! blocking pool runs the work, so the event loop keeps drawing.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use apiman_core::collection::{Collection, IndexItem, ItemId, RequestDocument, WriteOptions};
use apiman_core::error::CoreError;
use apiman_engine::report::Message;
use tokio::sync::mpsc::UnboundedSender;

use super::{FileJob, OpenJob, Operation, SaveRequest};
use crate::app::{Action, SaveFailure, TaskEvent, TaskKind};
use std::path::PathBuf;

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
    match run(job) {
        Ok(collection) => TaskEvent::Scanned {
            collection: Arc::new(collection),
            duration_ms: started.elapsed().as_millis(),
        },
        Err(error) => TaskEvent::Failed {
            operation: job.operation.name(),
            message: Message::new(error.key(), error.args()),
        },
    }
}

fn run(job: &FileJob) -> Result<Collection, CoreError> {
    if let Operation::ChangeCollection { path } = &job.operation {
        // A change reads another folder, so the old root is not used.
        return Collection::scan(path, &job.access);
    }
    let before = Collection::scan(&job.root, &job.access)?;
    apply(&before, &job.operation)?;
    match job.operation {
        Operation::Scan => Ok(before),
        _ => Collection::scan(&job.root, &job.access),
    }
}

fn apply(collection: &Collection, operation: &Operation) -> Result<(), CoreError> {
    match operation {
        Operation::Scan | Operation::ChangeCollection { .. } => Ok(()),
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
