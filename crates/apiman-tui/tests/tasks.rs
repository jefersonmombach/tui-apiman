//! The file jobs (R3, FR-009, FR-046). The fixtures contain protocol names, so the tests stay
//! outside the crate source.

use std::fs;
use std::path::PathBuf;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::protocol::ProtocolKind;
use apiman_tui::app::{Action, TaskEvent, TaskKind};
use apiman_tui::tasks::files::{execute, item_count, spawn};
use apiman_tui::tasks::{FileJob, Operation};
use tokio::sync::mpsc;

const REQUEST: &str =
    "info:\n  name: Get\n  type: http\n\nhttp:\n  method: GET\n  url: https://a.test\n";

fn root_with(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("opencollection.yml"), "info:\n  name: S\n").unwrap();
    for (path, text) in files {
        let full = dir.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }
    dir
}

fn job(dir: &tempfile::TempDir, operation: Operation) -> FileJob {
    FileJob {
        root: dir.path().to_path_buf(),
        access: PathAccess::default(),
        generation: 1,
        operation,
    }
}

fn scanned(event: TaskEvent) -> Collection {
    match event {
        TaskEvent::Scanned { collection, .. } => {
            std::sync::Arc::try_unwrap(collection).expect("one owner")
        }
        other => panic!("not a scan: {other:?}"),
    }
}

fn failed_key(event: TaskEvent) -> &'static str {
    match event {
        TaskEvent::Failed { message, .. } => message.key,
        other => panic!("not a failure: {other:?}"),
    }
}

#[test]
fn a_scan_job_returns_the_index_of_the_disk() {
    let dir = root_with(&[("a.yml", REQUEST)]);
    let collection = scanned(execute(&job(&dir, Operation::Scan)));
    assert_eq!(item_count(collection.items()), 1);
}

#[test]
fn a_create_job_writes_the_file_and_returns_the_new_index() {
    let dir = root_with(&[]);
    let operation = Operation::CreateRequest {
        parent: None,
        name: "New".to_owned(),
        protocol: ProtocolKind::new("http").unwrap(),
    };
    let collection = scanned(execute(&job(&dir, operation)));
    assert!(dir.path().join("New.yml").exists());
    assert_eq!(item_count(collection.items()), 1);
}

#[test]
fn a_rename_that_loses_comments_fails_with_its_message() {
    let with_comment = REQUEST.replace("  name: Get", "  name: Get # keep");
    let dir = root_with(&[("a.yml", &with_comment)]);
    let operation = Operation::Rename {
        path: PathBuf::from("a.yml"),
        name: "B".to_owned(),
        allow_comment_loss: false,
        collection_comment_loss: false,
    };
    assert_eq!(
        failed_key(execute(&job(&dir, operation))),
        "error.write.comment_loss"
    );
    assert!(dir.path().join("a.yml").exists());
}

#[test]
fn a_delete_of_a_missing_item_fails_with_not_found() {
    let dir = root_with(&[]);
    let operation = Operation::Delete {
        path: PathBuf::from("missing.yml"),
        collection_comment_loss: false,
    };
    assert_eq!(
        failed_key(execute(&job(&dir, operation))),
        "error.file.not_found"
    );
}

#[test]
fn a_delete_removes_the_file_and_the_index_no_longer_has_it() {
    let dir = root_with(&[("a.yml", REQUEST), ("b.yml", REQUEST)]);
    let operation = Operation::Delete {
        path: PathBuf::from("a.yml"),
        collection_comment_loss: false,
    };
    let collection = scanned(execute(&job(&dir, operation)));
    assert!(!dir.path().join("a.yml").exists());
    assert_eq!(item_count(collection.items()), 1);
}

#[test]
fn operations_name_their_task_kind() {
    assert_eq!(Operation::Scan.kind(), TaskKind::Scan);
    assert_eq!(
        Operation::Delete {
            path: PathBuf::from("a.yml"),
            collection_comment_loss: false,
        }
        .kind(),
        TaskKind::FileChange
    );
}

#[test]
fn a_spawned_job_sends_its_result_back_as_a_task_message() {
    let dir = root_with(&[("a.yml", REQUEST)]);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let mut job = job(&dir, Operation::Scan);
    job.generation = 7;
    runtime.block_on(async {
        spawn(&sender, job);
        match receiver.recv().await {
            Some(Action::Task {
                kind,
                generation,
                event: TaskEvent::Scanned { .. },
            }) => {
                assert_eq!(kind, TaskKind::Scan);
                assert_eq!(generation, 7);
            }
            other => panic!("unexpected message: {other:?}"),
        }
    });
}
