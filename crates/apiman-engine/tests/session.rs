//! Run sessions: captured values, drafts, observers, cancels, and redaction (FR-002, FR-069,
//! FR-070, FR-072).

mod support;

use std::fs;
use std::sync::{Arc, Mutex};

use apiman_core::collection::{Collection, IndexItem, ItemId, RequestDocument};
use apiman_core::redact::Redactor;
use apiman_core::request::RequestModel;
use apiman_core::response::ResponseModel;
use apiman_core::yaml::Node;
use apiman_engine::cancel::CancelToken;
use apiman_engine::error::EngineError;
use apiman_engine::event::RunEvent;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::report::{RunReport, StepStatus};
use apiman_engine::runner::{CollectionRunner, RunControl, SessionRun};
use apiman_engine::session::{RunSession, StepObserver};

use support::{Reply, reply, runner, sample_collection, scan, write};

const LOGIN: &str = r#"{"token": "tk-123456"}"#;

/// Finds the id of the first item with this name, at any depth.
fn item_id(items: &[IndexItem], name: &str) -> ItemId {
    fn find(items: &[IndexItem], name: &str) -> Option<ItemId> {
        items.iter().find_map(|item| {
            if item.name == name {
                Some(item.id)
            } else {
                find(&item.children, name)
            }
        })
    }
    find(items, name).expect("the item exists")
}

fn options() -> RunOptions {
    RunOptions {
        environment: Some("test".into()),
        ..RunOptions::default()
    }
}

/// The bearer token of the resolved request.
fn bearer_token(request: &RequestModel) -> Option<&str> {
    request
        .payload
        .get_path(&["auth", "token"])
        .and_then(Node::as_str)
}

fn header_values(request: &RequestModel, name: &str) -> Vec<String> {
    request
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case(name))
        .map(|header| header.value.clone())
        .collect()
}

/// Records what the engine reports for each step.
struct Recorder {
    ram_limit: u64,
    log: Arc<Mutex<Vec<String>>>,
    responses: Vec<Option<ResponseModel>>,
}

impl StepObserver for Recorder {
    fn ram_limit(&mut self) -> u64 {
        self.ram_limit
    }

    fn finished(
        &mut self,
        index: usize,
        status: StepStatus,
        response: Option<ResponseModel>,
        _redactor: &Redactor,
    ) {
        self.log
            .lock()
            .unwrap()
            .push(format!("finished {index} {status:?}"));
        self.responses.push(response);
    }
}

/// Runs one target in a session, and keeps the report.
async fn run_in_session(
    runner: &CollectionRunner,
    collection: &Collection,
    target: RunTarget,
    draft: Option<&RequestDocument>,
    options: &RunOptions,
    session: &mut RunSession,
    control: &RunControl,
) -> Result<RunReport, EngineError> {
    let mut observer = Recorder {
        ram_limit: options.ram_limit,
        log: Arc::default(),
        responses: Vec::new(),
    };
    runner
        .run_in_session(
            SessionRun {
                collection,
                target,
                draft,
                options,
                control,
            },
            session,
            &mut observer,
        )
        .await
}

#[tokio::test]
async fn a_captured_token_reaches_the_next_run_until_clear() {
    let directory = sample_collection();
    let collection = scan(directory.path());
    let login = item_id(collection.items(), "Login");
    let profile = item_id(collection.items(), "Profile");
    let (runner, sent) = runner([reply(200, LOGIN), reply(200, "{}"), reply(200, "{}")]);
    let mut session = RunSession::default();
    let control = RunControl::default();

    run_in_session(
        &runner,
        &collection,
        RunTarget::Request(login),
        None,
        &options(),
        &mut session,
        &control,
    )
    .await
    .unwrap();
    run_in_session(
        &runner,
        &collection,
        RunTarget::Request(profile),
        None,
        &options(),
        &mut session,
        &control,
    )
    .await
    .unwrap();
    session.clear();
    run_in_session(
        &runner,
        &collection,
        RunTarget::Request(profile),
        None,
        &options(),
        &mut session,
        &control,
    )
    .await
    .unwrap();

    let sent = sent.lock().unwrap();
    assert_eq!(bearer_token(&sent[1]), Some("tk-123456"));
    assert_ne!(bearer_token(&sent[2]), Some("tk-123456"));
}

#[tokio::test]
async fn a_draft_replaces_the_file_for_one_run_and_the_file_does_not_change() {
    let directory = sample_collection();
    let collection = scan(directory.path());
    let profile = item_id(collection.items(), "Profile");
    let mut draft = (*collection.open(profile).unwrap()).clone();
    draft
        .set_field("method", Some(Node::string("POST")))
        .unwrap();
    let path = directory.path().join("profile.yml");
    let before = fs::read_to_string(&path).unwrap();

    let (runner, sent) = runner([reply(200, "{}")]);
    let report = run_in_session(
        &runner,
        &collection,
        RunTarget::Request(profile),
        Some(&draft),
        &options(),
        &mut RunSession::default(),
        &RunControl::default(),
    )
    .await
    .unwrap();

    assert_eq!(report.steps.len(), 1);
    let sent = sent.lock().unwrap();
    assert_eq!(sent[0].payload.get("method"), Some(&Node::string("POST")));
    // The collection defaults and the folder defaults still apply to the draft.
    assert_eq!(header_values(&sent[0], "x-collection"), ["yes"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

#[tokio::test]
async fn a_draft_with_a_folder_target_is_an_invalid_draft() {
    let directory = sample_collection();
    let collection = scan(directory.path());
    let folder = item_id(collection.items(), "Nested");
    let draft = (*collection
        .open(item_id(collection.items(), "Profile"))
        .unwrap())
    .clone();
    let (runner, _) = runner([]);
    let error = run_in_session(
        &runner,
        &collection,
        RunTarget::Folder(folder),
        Some(&draft),
        &options(),
        &mut RunSession::default(),
        &RunControl::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.key(), "error.engine.invalid_draft");
}

#[tokio::test]
async fn finished_comes_before_the_step_event_and_each_step_uses_its_ram_limit() {
    let directory = sample_collection();
    let collection = scan(directory.path());
    let (runner, _) = runner([reply(200, LOGIN), reply(200, LOGIN), reply(200, LOGIN)]);
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let events = Arc::clone(&log);
    let control = RunControl {
        cancel: CancelToken::new(),
        events: Some(Arc::new(move |event| {
            if let RunEvent::StepFinished { index, .. } = event {
                events
                    .lock()
                    .unwrap()
                    .push(format!("step_finished {index}"));
            }
        })),
    };
    let mut observer = Recorder {
        ram_limit: 4,
        log: Arc::clone(&log),
        responses: Vec::new(),
    };
    let report = runner
        .run_in_session(
            SessionRun {
                collection: &collection,
                target: RunTarget::Collection,
                draft: None,
                options: &options(),
                control: &control,
            },
            &mut RunSession::default(),
            &mut observer,
        )
        .await
        .unwrap();

    let log = log.lock().unwrap();
    for index in 0..3 {
        let finished = log
            .iter()
            .position(|line| line.starts_with(&format!("finished {index} ")));
        let step = log
            .iter()
            .position(|line| *line == format!("step_finished {index}"));
        assert!(finished.unwrap() < step.unwrap(), "{log:?}");
    }
    // Each response body is larger than the RAM limit of 4 bytes, so each step keeps it on disk.
    assert_eq!(observer.responses.len(), 3);
    for step in &report.steps {
        assert!(step.response.as_ref().unwrap().body_on_disk);
    }
}

#[tokio::test]
async fn a_cancelled_run_keeps_the_captured_values_of_completed_steps() {
    let directory = sample_collection();
    let collection = scan(directory.path());
    let profile = item_id(collection.items(), "Profile");
    let (runner, sent) = runner([reply(200, LOGIN), reply(200, "{}")]);
    let cancel = CancelToken::new();
    let stopper = cancel.clone();
    let control = RunControl {
        cancel,
        events: Some(Arc::new(move |event| {
            if let RunEvent::StepFinished { index: 0, .. } = event {
                stopper.cancel();
            }
        })),
    };
    let mut session = RunSession::default();
    let report = run_in_session(
        &runner,
        &collection,
        RunTarget::Collection,
        None,
        &options(),
        &mut session,
        &control,
    )
    .await
    .unwrap();
    assert_eq!(report.steps[0].status, StepStatus::Passed);
    assert_eq!(sent.lock().unwrap().len(), 1);

    let (next, sent) = runner_with_reply("{}");
    run_in_session(
        &next,
        &collection,
        RunTarget::Request(profile),
        None,
        &options(),
        &mut session,
        &RunControl::default(),
    )
    .await
    .unwrap();
    assert_eq!(bearer_token(&sent.lock().unwrap()[0]), Some("tk-123456"));
}

fn runner_with_reply(body: &str) -> (CollectionRunner, Arc<Mutex<Vec<RequestModel>>>) {
    runner([Reply::Response {
        status: 200,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }])
}

#[tokio::test]
async fn run_and_run_in_session_give_equal_reports_except_for_times() {
    let directory = sample_collection();
    let collection = scan(directory.path());
    let replies = || [reply(200, LOGIN), reply(200, "{}"), reply(200, "{}")];

    let (first, _) = runner(replies());
    let plain = first
        .run(
            &collection,
            RunTarget::Collection,
            &options(),
            &RunControl::default(),
        )
        .await
        .unwrap();

    let (second, _) = runner(replies());
    let session = run_in_session(
        &second,
        &collection,
        RunTarget::Collection,
        None,
        &options(),
        &mut RunSession::default(),
        &RunControl::default(),
    )
    .await
    .unwrap();

    assert_eq!(without_times(&plain), without_times(&session));
}

/// The JSON of a report without its times.
fn without_times(report: &RunReport) -> serde_json::Value {
    fn strip(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.remove("started_at");
                map.remove("duration_ms");
                map.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(report).unwrap();
    strip(&mut value);
    value
}

#[tokio::test]
async fn the_redactor_knows_each_secret_source() {
    let directory = sample_collection();
    write(
        directory.path(),
        "environments/secret.yml",
        "name: secret\nvariables:\n  - {name: user, value: ada}\n  - {name: pin, value: \"hunter2!\", secret: true}\n",
    );
    let collection = scan(directory.path());
    let login = item_id(collection.items(), "Login");
    let (runner, _) = runner([reply(200, LOGIN)]);
    let secret_options = RunOptions {
        environment: Some("secret".into()),
        ..RunOptions::default()
    };
    let mut session = RunSession::default();
    run_in_session(
        &runner,
        &collection,
        RunTarget::Request(login),
        None,
        &secret_options,
        &mut session,
        &RunControl::default(),
    )
    .await
    .unwrap();

    let without = runner
        .redactor(
            &collection,
            None,
            &RunOptions::default(),
            &RunSession::default(),
        )
        .unwrap();
    assert_eq!(without.text("tk-123456"), "tk-123456");

    // The session keeps the captured token, and the environment keeps its secret.
    let known = runner
        .redactor(&collection, None, &secret_options, &session)
        .unwrap();
    assert_eq!(known.text("tk-123456"), "[REDACTED]");
    assert_eq!(known.text("pin hunter2!"), "pin [REDACTED]");
}

/// FR-039 of feature 006: the end of a session also deletes the tokens of an earlier copy.
#[tokio::test]
async fn a_clear_deletes_the_tokens_of_each_copy() {
    let directory = tempfile::tempdir().unwrap();
    write(
        directory.path(),
        "a.yml",
        "info: {name: a, type: http}\nhttp:\n  url: https://api.example/a\n  auth:\n    \
         type: oauth2\n    flow: client_credentials\n    \
         accessTokenUrl: https://id.example/token\n    credentials: {clientId: app}\n",
    );
    let collection = scan(directory.path());
    let (registry, identity) = support::identity([], []);
    let runner = CollectionRunner::new(registry);
    let mut session = RunSession::default();
    for calls in [1, 1, 2] {
        if calls == 2 {
            session.clear();
        }
        run_in_session(
            &runner,
            &collection,
            RunTarget::Collection,
            None,
            &RunOptions::default(),
            &mut session,
            &RunControl::default(),
        )
        .await
        .unwrap();
        assert_eq!(identity.count(), calls);
    }
}
