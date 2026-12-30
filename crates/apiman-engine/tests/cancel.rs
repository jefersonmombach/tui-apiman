//! Cancellation and timeout with paused time.

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use apiman_core::protocol::ProtocolKind;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::{RunStatus, StepStatus};
use apiman_engine::runner::{CollectionRunner, RunControl};

use support::{FakeExecutor, Reply, reply, request, scan, write};

fn collection() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (seq, name) in [(1, "a"), (2, "b"), (3, "c")] {
        let file = format!("{name}.yml");
        write(directory.path(), &file, &request(name, seq, ""));
    }
    directory
}

struct Setup {
    runner: CollectionRunner,
    dropped: Arc<std::sync::atomic::AtomicUsize>,
    sent: Arc<std::sync::Mutex<Vec<apiman_core::request::RequestModel>>>,
}

fn setup() -> Setup {
    let executor = FakeExecutor::new(ProtocolKind::HTTP, [reply(200, ""), Reply::Hang]);
    let (dropped, sent) = (executor.dropped(), executor.sent());
    let mut registry = ExecutorRegistry::new();
    registry.register(Arc::new(executor)).unwrap();
    Setup {
        runner: CollectionRunner::new(Arc::new(registry)),
        dropped,
        sent,
    }
}

fn statuses(report: &apiman_engine::report::RunReport) -> Vec<StepStatus> {
    report.steps.iter().map(|step| step.status).collect()
}

#[tokio::test(start_paused = true)]
async fn cancels_before_the_first_step() {
    let directory = collection();
    let setup = setup();
    let control = RunControl::default();
    control.cancel.cancel();
    let report = setup
        .runner
        .run(
            &scan(directory.path()),
            RunTarget::Collection,
            &RunOptions::default(),
            &control,
        )
        .await
        .unwrap();
    assert_eq!(report.status, RunStatus::Cancelled);
    assert_eq!(statuses(&report), [StepStatus::Skipped; 3]);
    assert!(setup.sent.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn cancels_during_a_step() {
    let directory = collection();
    let setup = setup();
    let control = RunControl::default();
    let collection = scan(directory.path());
    let options = RunOptions::default();
    let run = setup
        .runner
        .run(&collection, RunTarget::Collection, &options, &control);
    let cancel = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        control.cancel.cancel();
    };
    let (report, ()) = tokio::join!(run, cancel);
    let report = report.unwrap();
    assert_eq!(report.status, RunStatus::Cancelled);
    assert_eq!(
        statuses(&report),
        [
            StepStatus::Passed,
            StepStatus::Cancelled,
            StepStatus::Skipped
        ]
    );
    assert_eq!(setup.dropped.load(Ordering::SeqCst), 1);
    assert_eq!(setup.sent.lock().unwrap().len(), 2);
    assert_eq!(report.duration_ms, 1000);
}

#[tokio::test(start_paused = true)]
async fn a_timeout_drops_the_request_and_the_run_continues() {
    let directory = collection();
    let setup = setup();
    let options = RunOptions {
        timeout: Some(Duration::from_millis(50)),
        ..RunOptions::default()
    };
    let report = setup
        .runner
        .run(
            &scan(directory.path()),
            RunTarget::Collection,
            &options,
            &RunControl::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        statuses(&report),
        [StepStatus::Passed, StepStatus::Error, StepStatus::Passed]
    );
    let error = report.steps[1].error.as_ref().unwrap();
    assert_eq!(error.key, "error.engine.timeout");
    assert_eq!(error.args, [("timeout_ms", "50".to_owned())]);
    assert_eq!(setup.dropped.load(Ordering::SeqCst), 1);
}
