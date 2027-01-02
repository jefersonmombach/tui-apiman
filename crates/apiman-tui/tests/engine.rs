//! The engine thread: one run on its own thread, and the responses kept at its end (R3, R7, FR-106).

mod support;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use apiman_core::collection::{Collection, PathAccess};
use apiman_engine::cancel::CancelToken;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::report::{RunStatus, StepStatus};
use apiman_engine::runner::RunControl;
use apiman_engine::session::RunSession;
use apiman_tui::app::responses::BodyState;
use apiman_tui::tasks::engine::{RunJob, RunOutcome, spawn};
use support::fake;

fn collection_with(requests: &[(&str, &str)]) -> (tempfile::TempDir, Arc<Collection>) {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("opencollection.yml"),
        "info:\n  name: Engine\n",
    )
    .unwrap();
    for (file, mode) in requests {
        write(directory.path(), file, &fake::request_text(mode));
    }
    let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
    (directory, Arc::new(collection))
}

fn write(directory: &Path, file: &str, text: &str) {
    fs::write(directory.join(file), text).unwrap();
}

fn job(collection: Arc<Collection>, cancel: CancelToken, total_limit: Option<u64>) -> RunJob {
    RunJob {
        registry: Arc::new(fake::registry()),
        collection,
        target: RunTarget::Collection,
        draft: None,
        options: RunOptions::default(),
        control: RunControl {
            cancel,
            events: None,
        },
        session: RunSession::default(),
        total_limit,
        authorizer: None,
    }
}

fn run(job: RunJob) -> RunOutcome {
    spawn(job).unwrap().join().unwrap()
}

#[test]
fn each_step_keeps_its_result_headers_and_body_after_the_run() {
    let (_directory, collection) = collection_with(&[("a.yml", "fast"), ("b.yml", "fast")]);
    let outcome = run(job(collection, CancelToken::new(), None));
    let report = outcome.report.unwrap();
    assert_eq!(report.status, RunStatus::Passed);
    assert_eq!(report.steps.len(), 2);

    let entries = outcome.store.entries();
    assert_eq!(entries.len(), 2);
    for (position, entry) in entries.iter().enumerate() {
        assert_eq!(entry.index, position);
        assert_eq!(entry.result, report.steps[position]);
        assert_eq!(entry.result.status, StepStatus::Passed);
        assert!(!entry.headers.is_empty());
        let BodyState::Kept(body) = &entry.body else {
            panic!("the body of a passed step is kept");
        };
        assert_eq!(body.len(), 2);
    }
}

#[test]
fn a_run_cancelled_before_it_starts_keeps_no_response() {
    let (_directory, collection) = collection_with(&[("a.yml", "fast")]);
    let cancel = CancelToken::new();
    cancel.cancel();
    let outcome = run(job(collection, cancel, None));
    let report = outcome.report.unwrap();
    assert_eq!(report.status, RunStatus::Cancelled);
    assert!(
        outcome
            .store
            .entries()
            .iter()
            .all(|entry| { !matches!(entry.body, BodyState::Kept(_)) })
    );
}

#[test]
fn the_total_limit_removes_bodies_but_keeps_every_result() {
    // Each response is two bytes. A total of three bytes keeps only one body.
    let (_directory, collection) = collection_with(&[("a.yml", "fast"), ("b.yml", "fast")]);
    let outcome = run(job(collection, CancelToken::new(), Some(3)));
    let entries = outcome.store.entries();
    assert_eq!(entries.len(), 2);
    assert!(matches!(entries[0].body, BodyState::Removed));
    assert!(matches!(entries[1].body, BodyState::Kept(_)));
    assert_eq!(outcome.store.total_bytes(), 2);
    assert_eq!(entries[0].result.name, "Fake");
}

#[test]
#[ignore = "waits for a slow response to be cancelled; run with --ignored"]
fn a_cancel_during_a_slow_response_keeps_the_finished_steps() {
    let (_directory, collection) = collection_with(&[("a.yml", "fast"), ("b.yml", "slow")]);
    let cancel = CancelToken::new();
    let handle = spawn(job(collection, cancel.clone(), None)).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    cancel.cancel();
    let outcome = handle.join().unwrap();
    assert_eq!(outcome.report.unwrap().status, RunStatus::Cancelled);
    assert_eq!(outcome.store.entries().len(), 2);
    assert!(matches!(
        outcome.store.entries()[0].body,
        BodyState::Kept(_)
    ));
}
