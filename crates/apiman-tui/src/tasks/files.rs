//! The file jobs (R3, FR-009, FR-046). Each job scans, applies one change, and scans again. The
//! blocking pool runs the work, so the event loop keeps drawing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use apiman_core::collection::{
    COLLECTION_FILE, Collection, DefaultsOwner, IndexItem, ItemId, ItemKind, WriteOptions,
    file_stem, prefix_key,
};
use apiman_core::error::CoreError;
use apiman_engine::report::Message;
use tokio::sync::mpsc::UnboundedSender;

use super::{FileJob, OpenJob, Operation, SaveRequest};
use crate::app::{Action, OpenDocument, SaveFailure, TaskEvent, TaskKind};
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

/// Starts a read of one item on the blocking pool.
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

/// Reads the request or the settings at the path. The result is a copy of the document, so the
/// editor owns its edits.
pub fn execute_open(job: &OpenJob) -> TaskEvent {
    let read = || -> Result<(OpenDocument, Option<String>), CoreError> {
        let collection = Collection::scan(&job.root, &job.access)?;
        let document = if job.settings {
            open_settings(&collection, &job.path)?
        } else {
            let id = item_id(&collection, &job.path)?;
            OpenDocument::from((*collection.open(id)?).clone())
        };
        let prefixes = &collection.defaults()?.token_prefixes;
        Ok((document, prefixes.get(&prefix_key(&job.path)).cloned()))
    };
    match read() {
        Ok((document, prefix)) => TaskEvent::Opened {
            path: job.path.clone(),
            document,
            prefix,
        },
        Err(error) => TaskEvent::Failed {
            operation: "open",
            message: Message::new(error.key(), error.args()),
        },
    }
}

fn open_settings(collection: &Collection, path: &Path) -> Result<OpenDocument, CoreError> {
    let owner = if path.as_os_str().is_empty() {
        DefaultsOwner::Collection
    } else {
        DefaultsOwner::Folder(item_id(collection, path)?)
    };
    collection.open_defaults(owner).map(OpenDocument::from)
}

/// Starts a write of the open item on the blocking pool.
pub fn spawn_save(
    jobs: &UnboundedSender<Action>,
    collection: Arc<Collection>,
    path: PathBuf,
    document: OpenDocument,
    request: SaveRequest,
) {
    let sender = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let event = execute_save(&collection, path, document, request);
        let _ = sender.send(Action::Task {
            kind: TaskKind::FileChange,
            generation: request.generation,
            event,
        });
    });
}

/// Writes the document and the prefix of its token, and returns the event. A conflict and a loss
/// of comments each get their own failure, so the dialog can offer the choices of FR-064 and
/// FR-065.
pub fn execute_save(
    collection: &Collection,
    path: PathBuf,
    mut document: OpenDocument,
    request: SaveRequest,
) -> TaskEvent {
    let prefix = document.token_prefix().map(str::to_owned);
    let file = document.path().to_path_buf();
    let saved = collection.save_with_prefix(
        &path,
        document.as_prefix_document(),
        request.options,
        request.collection_options,
    );
    match saved {
        Ok(_) => {
            // The collection keeps its settings in memory, so a change of them needs a new scan. If
            // the scan fails, the next reload shows the reason.
            let reread = prefix.is_some() || document.request().is_none();
            let scan = || Collection::scan(collection.root(), collection.access()).ok();
            TaskEvent::Saved {
                path,
                document,
                prefix,
                collection: reread.then(scan).flatten().map(Arc::new),
            }
        }
        Err(CoreError::WriteConflict { path }) if path == file => {
            TaskEvent::SaveFailed(SaveFailure::Conflict)
        }
        Err(CoreError::CommentLoss { path, .. }) if path == file => {
            TaskEvent::SaveFailed(SaveFailure::CommentLoss)
        }
        Err(CoreError::CommentLoss { path, .. }) => {
            TaskEvent::SaveFailed(SaveFailure::CollectionCommentLoss(path))
        }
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
        // The item itself is not changed yet, so the user can permit the write and continue.
        Err(CoreError::CommentLoss { path, .. }) if path.ends_with(COLLECTION_FILE) => {
            TaskEvent::CommentLoss {
                operation: job.operation.with_comment_loss(),
                file: path,
            }
        }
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
            collection_comment_loss,
        } => {
            let id = item_id(collection, path)?;
            let options = comment_loss(*allow_comment_loss);
            let collection_options = comment_loss(*collection_comment_loss);
            collection
                .rename(id, name, options, collection_options)
                .map(|_| ())
        }
        Operation::Delete {
            path,
            collection_comment_loss,
        } => {
            let id = item_id(collection, path)?;
            collection.delete(id, comment_loss(*collection_comment_loss))
        }
    }
}

/// Write options with only the permission to delete comments.
fn comment_loss(allow_comment_loss: bool) -> WriteOptions {
    WriteOptions {
        allow_comment_loss,
        allow_overwrite: false,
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
