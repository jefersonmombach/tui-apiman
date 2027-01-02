//! The token steps of a request with a fake identity provider (feature 006, R20). The engine has
//! no network crate, so each test counts the calls of a fake executor.

mod support;

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use apiman_core::collection::{Collection, DefaultsOwner, IndexItem, ItemId, RequestDocument};
use apiman_core::protocol::BoxFuture;
use apiman_core::redact::Redactor;
use apiman_core::request::RequestModel;
use apiman_core::response::ResponseModel;
use apiman_core::yaml::Node;
use apiman_core::yaml::parse::parse;
use apiman_engine::error::EngineError;
use apiman_engine::oauth2::{
    AuthorizationCode, OAuth2InteractiveAuthorizer, SignInRequest, TokenAction, TokenState,
};
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::report::{RunReport, StepStatus};
use apiman_engine::runner::{AuthItem, AuthView, CollectionRunner, RunControl, SessionRun};
use apiman_engine::session::{RunSession, StepObserver};
use tempfile::TempDir;

use support::{Identity, Reply, identity, reply, scan, token_body, write};

const CLIENT: &str = "type: oauth2
flow: client_credentials
accessTokenUrl: https://id.example/token
credentials: {clientId: app, clientSecret: \"{{secret}}\"}
";

const CODE: &str = "type: oauth2
flow: authorization_code
authorizationUrl: https://id.example/authorize
accessTokenUrl: https://id.example/token
credentials: {clientId: app}
state: s1
";

fn indent(text: &str, columns: usize) -> String {
    let pad = " ".repeat(columns);
    text.lines().map(|line| format!("{pad}{line}\n")).collect()
}

/// A request file with an authentication section. An empty section gives no `auth` key.
fn request(name: &str, seq: u32, auth: &str) -> String {
    let auth = match auth {
        "" => String::new(),
        "inherit" => "  auth: inherit\n".to_owned(),
        section => format!("  auth:\n{}", indent(section, 4)),
    };
    format!(
        "info: {{name: {name}, type: http, seq: {seq}}}\nhttp:\n  url: https://api.example/{name}\n{auth}"
    )
}

/// A collection file with an authentication section.
fn collection_file(auth: &str) -> String {
    format!(
        "opencollection: 1.0.0\ninfo: {{name: Sample}}\nrequest:\n  variables:\n    \
         - {{name: secret, value: top-secret-1}}\n  auth:\n{}",
        indent(auth, 4)
    )
}

fn folder(files: &[(&str, String)]) -> TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (name, text) in files {
        write(directory.path(), name, text);
    }
    directory
}

/// One request with its own section. The collection supplies the variable `secret`.
fn single(auth: &str) -> TempDir {
    folder(&[
        ("opencollection.yml", collection_file("type: none\n")),
        ("a.yml", request("a", 1, auth)),
    ])
}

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

/// Records the steps that had a token.
#[derive(Default)]
struct Attached(Vec<usize>);

impl StepObserver for Attached {
    fn ram_limit(&mut self) -> u64 {
        1024
    }

    fn finished(&mut self, _: usize, _: StepStatus, _: Option<ResponseModel>, _: &Redactor) {}

    fn token_attached(&mut self, index: usize) {
        self.0.push(index);
    }
}

/// A runner with its session, so that the tokens stay between two runs.
struct Bench {
    runner: CollectionRunner,
    identity: Identity,
    session: RunSession,
    options: RunOptions,
    control: RunControl,
    attached: Attached,
}

impl Bench {
    fn new(answers: impl IntoIterator<Item = Reply>) -> Self {
        Self::with_api(answers, [])
    }

    fn with_api(
        answers: impl IntoIterator<Item = Reply>,
        api: impl IntoIterator<Item = Reply>,
    ) -> Self {
        let (registry, identity) = identity(answers, api);
        Self {
            runner: CollectionRunner::new(registry),
            identity,
            session: RunSession::default(),
            options: RunOptions::default(),
            control: RunControl::default(),
            attached: Attached::default(),
        }
    }

    async fn run(&mut self, collection: &Collection, target: RunTarget) -> RunReport {
        let run = SessionRun {
            collection,
            target,
            draft: None,
            options: &self.options,
            control: &self.control,
        };
        self.runner
            .run_in_session(run, &mut self.session, &mut self.attached)
            .await
            .unwrap()
    }

    async fn all(&mut self, directory: &TempDir) -> RunReport {
        self.run(&scan(directory.path()), RunTarget::Collection)
            .await
    }

    fn view(&self, directory: &TempDir, name: &str) -> AuthView {
        let collection = scan(directory.path());
        let id = item_id(collection.items(), name);
        let document = collection.open(id).unwrap();
        self.runner
            .authorization(
                AuthItem::Request {
                    collection: &collection,
                    id,
                    document: &document,
                },
                &self.options,
                &self.session,
            )
            .unwrap()
    }

    /// The state of the token of a request.
    fn state(&self, directory: &TempDir, name: &str) -> TokenState {
        let key = self.view(directory, name).key.unwrap();
        self.session.tokens().state(&key).state
    }

    async fn act(
        &self,
        directory: &TempDir,
        action: TokenAction,
    ) -> Result<Vec<&'static str>, EngineError> {
        let collection = scan(directory.path());
        let id = item_id(collection.items(), "a");
        let document = collection.open(id).unwrap();
        let item = AuthItem::Request {
            collection: &collection,
            id,
            document: &document,
        };
        let outcome = self
            .runner
            .token_action(item, action, &self.options, &self.control, &self.session)
            .await?;
        Ok(outcome.warnings.iter().map(|warning| warning.key).collect())
    }
}

fn error_keys(report: &RunReport) -> Vec<&'static str> {
    report
        .steps
        .iter()
        .map(|step| step.error.as_ref().map_or("", |error| error.key))
        .collect()
}

fn warning_keys(report: &RunReport, step: usize) -> Vec<&'static str> {
    let warnings = report.steps[step].warnings.iter();
    warnings.map(|warning| warning.key).collect()
}

/// A token response with a lifetime in seconds.
fn short(access: &str, seconds: u64, more: &str) -> Reply {
    reply(
        200,
        &format!(r#"{{"access_token":"{access}","expires_in":{seconds}{more}}}"#),
    )
}

#[tokio::test]
async fn a_send_gets_a_token_and_uses_it_again() {
    let directory = single(CLIENT);
    let mut bench = Bench::new([]);
    let report = bench.all(&directory).await;
    assert_eq!(report.steps[0].status, StepStatus::Passed);
    // A token call is not a step, and the report does not contain the token (FR-024).
    assert_eq!(report.steps.len(), 1);
    assert_eq!(bench.identity.count(), 1);
    assert_eq!(bench.identity.tokens(), ["Bearer access-1"]);
    assert_eq!(bench.attached.0, [0]);
    assert!(matches!(
        bench.state(&directory, "a"),
        TokenState::Active { remaining: Some(_) }
    ));
    bench.all(&directory).await;
    assert_eq!(bench.identity.count(), 1);
    assert_eq!(
        bench.identity.tokens(),
        ["Bearer access-1", "Bearer access-1"]
    );
}

#[tokio::test]
async fn without_automatic_fetch_a_request_needs_an_action() {
    let directory = single(&format!("{CLIENT}settings: {{autoFetchToken: false}}\n"));
    let mut bench = Bench::new([]);
    let report = bench.all(&directory).await;
    assert_eq!(error_keys(&report), ["error.oauth2.no_token"]);
    assert_eq!(
        (bench.identity.count(), bench.identity.tokens().len()),
        (0, 0)
    );
    assert!(bench.attached.0.is_empty());

    bench.act(&directory, TokenAction::Get).await.unwrap();
    let report = bench.all(&directory).await;
    assert_eq!(error_keys(&report), [""]);
    assert_eq!(bench.identity.tokens(), ["Bearer access-1"]);

    // The run command gets the token without an action (FR-057).
    let mut bench = Bench::new([]);
    bench.options.always_fetch_tokens = true;
    assert_eq!(error_keys(&bench.all(&directory).await), [""]);
}

/// SC-003 and FR-019: a configuration problem makes no network call.
#[tokio::test]
async fn a_validation_error_makes_no_call() {
    let cases = [
        ("flow: implicit", "error.oauth2.unsupported_grant"),
        ("flow: other", "error.oauth2.invalid_field"),
        ("accessTokenUrl: \"\"", "error.oauth2.missing_field"),
        (
            "accessTokenUrl: \"ftp://a\"",
            "error.oauth2.invalid_address",
        ),
        (
            "accessTokenUrl: \"{{missing}}\"",
            "error.variable.undefined",
        ),
        (
            "tokenConfig: {source: id_token}",
            "error.oauth2.unsupported_source",
        ),
        (
            "additionalParameters: {accessTokenRequest: [{name: scope, value: a}]}",
            "error.oauth2.reserved_parameter",
        ),
    ];
    for (line, key) in cases {
        let name = line.split(':').next().unwrap();
        let mut section: String = CLIENT
            .lines()
            .filter(|old| !old.starts_with(&format!("{name}:")))
            .map(|old| format!("{old}\n"))
            .collect();
        section.push_str(line);
        let directory = single(&section);
        let mut bench = Bench::new([]);
        // The resolution is strict also when a run permits undefined variables.
        bench.options.strict_variables = false;
        let report = bench.all(&directory).await;
        assert_eq!(error_keys(&report), [key], "{line}");
        assert_eq!(bench.identity.count(), 0, "{line}");
        assert!(bench.identity.tokens().is_empty(), "{line}");
        let view = bench.view(&directory, "a");
        assert_eq!(view.key, None);
        assert_eq!(view.problem.unwrap().key, key);
        let error = bench.act(&directory, TokenAction::Get).await.unwrap_err();
        assert_eq!(error.key(), key);
    }
}

#[tokio::test]
async fn a_registry_without_the_http_executor_gives_its_error() {
    let directory = tempfile::tempdir().unwrap();
    let text = request("a", 1, CLIENT)
        .replace("type: http", "type: websocket")
        .replace("\nhttp:", "\nwebsocket:");
    write(
        directory.path(),
        "opencollection.yml",
        &collection_file("type: none\n"),
    );
    write(directory.path(), "a.yml", &text);
    let executor = support::FakeExecutor::new(apiman_core::protocol::ProtocolKind::WEBSOCKET, []);
    let sent = executor.sent();
    let mut registry = apiman_engine::registry::ExecutorRegistry::new();
    registry.register(Arc::new(executor)).unwrap();
    let report = CollectionRunner::new(Arc::new(registry))
        .run(
            &scan(directory.path()),
            RunTarget::Collection,
            &RunOptions::default(),
            &RunControl::default(),
        )
        .await
        .unwrap();
    assert_eq!(error_keys(&report), ["error.engine.unregistered_protocol"]);
    assert!(sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_cancel_stops_a_token_call() {
    let directory = single(CLIENT);
    let mut bench = Bench::new([Reply::Hang, Reply::Hang]);
    let cancel = bench.control.cancel.clone();
    let identity = bench.identity.clone();
    let stop = async {
        while identity.count() == 0 {
            tokio::task::yield_now().await;
        }
        cancel.cancel();
    };
    let (report, ()) = tokio::join!(bench.all(&directory), stop);
    assert_eq!(report.steps[0].status, StepStatus::Cancelled);
    assert_eq!(bench.identity.dropped.load(Ordering::SeqCst), 1);
    assert!(bench.identity.tokens().is_empty());
    assert_eq!(bench.state(&directory, "a"), TokenState::None);
}

#[tokio::test(start_paused = true)]
async fn a_token_call_has_its_own_time_limit() {
    let directory = single(CLIENT);
    let mut bench = Bench::new([Reply::Hang]);
    bench.options.timeout = Some(Duration::from_millis(700));
    let report = bench.all(&directory).await;
    let error = report.steps[0].error.as_ref().unwrap();
    assert_eq!(error.key, "error.oauth2.token_timeout");
    assert_eq!(error.args, [("timeout_ms", "700".to_owned())]);
    assert_eq!(
        warning_keys(&report, 0),
        ["warning.oauth2.token_call_failed"]
    );
}

#[tokio::test]
async fn a_failed_get_action_keeps_the_old_token() {
    let directory = single(CLIENT);
    let failures = [
        reply(200, &token_body(1)),
        reply(
            400,
            r#"{"error":"invalid_client","error_description":"top-secret-1 is bad"}"#,
        ),
        Reply::Fail("https://id.example/token?k=top-secret-1".into()),
    ];
    let bench = Bench::new(failures);
    bench.act(&directory, TokenAction::Get).await.unwrap();
    for key in ["error.oauth2.provider", "error.fake.failed"] {
        let error = bench.act(&directory, TokenAction::Get).await.unwrap_err();
        assert_eq!(error.key(), key);
        assert!(!format!("{:?}", error.args()).contains("top-secret-1"));
        let view = bench.view(&directory, "a").key.unwrap();
        let token = bench.session.tokens().access_token(&view);
        assert_eq!(token.as_deref(), Some("access-1"));
    }
    // A successful action replaces the token.
    bench.act(&directory, TokenAction::Get).await.unwrap();
    let key = bench.view(&directory, "a").key.unwrap();
    let token = bench.session.tokens().access_token(&key);
    assert_eq!(token.as_deref(), Some("access-4"));
}

#[tokio::test]
async fn an_insecure_address_gives_a_warning() {
    let directory = single(&CLIENT.replace("https://", "http://"));
    let mut bench = Bench::new([]);
    let report = bench.all(&directory).await;
    assert_eq!(
        warning_keys(&report, 0),
        ["warning.oauth2.insecure_address"]
    );
    // A stored token makes no call, so it gives no warning.
    let report = bench.all(&directory).await;
    assert!(report.steps[0].warnings.is_empty());
    let warnings = bench.act(&directory, TokenAction::Get).await.unwrap();
    assert_eq!(warnings, ["warning.oauth2.insecure_address"]);
}

#[tokio::test]
async fn a_single_request_uses_an_empty_store() {
    let (registry, identity) = identity([], []);
    let runner = CollectionRunner::new(registry);
    let mut model = RequestModel::new("a", apiman_core::protocol::ProtocolKind::HTTP);
    let section = CLIENT.replace("{{secret}}", "s");
    let text = format!("url: https://api.example/a\nauth:\n{}", indent(&section, 2));
    model.payload = parse(&text, std::path::Path::new("a")).unwrap().node;
    for _ in 0..2 {
        let run = runner
            .run_request(
                &model,
                Default::default(),
                &RunOptions::default(),
                &RunControl::default(),
            )
            .await
            .unwrap();
        assert_eq!(run.report.steps[0].status, StepStatus::Passed);
    }
    assert_eq!(identity.count(), 2);
}

/// SC-005: one configuration on a collection serves all its requests with one token call.
#[tokio::test]
async fn many_requests_that_inherit_share_one_token_call() {
    let mut files = vec![("opencollection.yml", collection_file(CLIENT))];
    let names: Vec<String> = (0..100).map(|index| format!("r{index:03}.yml")).collect();
    for (index, name) in names.iter().enumerate() {
        let stem = name.trim_end_matches(".yml");
        files.push((name, request(stem, index as u32, "inherit")));
    }
    let directory = folder(&files);
    let mut bench = Bench::new([]);
    let report = bench.all(&directory).await;
    assert!(
        report
            .steps
            .iter()
            .all(|step| step.status == StepStatus::Passed)
    );
    assert_eq!(bench.identity.count(), 1);
    assert_eq!(bench.identity.tokens(), vec!["Bearer access-1"; 100]);
    assert_eq!(bench.attached.0.len(), 100);
}

#[tokio::test]
async fn concurrent_callers_of_one_key_make_one_call() {
    let directory = single(CLIENT);
    let collection = scan(directory.path());
    let bench = Bench::new([]);
    let tokens = bench.session.tokens().clone();
    let run = |mut session: RunSession| {
        let (collection, bench) = (&collection, &bench);
        async move {
            let run = SessionRun {
                collection,
                target: RunTarget::Collection,
                draft: None,
                options: &bench.options,
                control: &bench.control,
            };
            let mut attached = Attached::default();
            bench
                .runner
                .run_in_session(run, &mut session, &mut attached)
                .await
                .unwrap();
        }
    };
    // A copy of a session shares the token store.
    let (a, b, c) = (
        bench.session.clone(),
        bench.session.clone(),
        bench.session.clone(),
    );
    tokio::join!(run(a), run(b), run(c));
    assert_eq!(bench.identity.count(), 1);
    assert_eq!(bench.identity.tokens(), vec!["Bearer access-1"; 3]);
    let key = bench.view(&directory, "a").key.unwrap();
    assert!(tokens.access_token(&key).is_some());
}

/// SC-006: an expired token needs no action of the user.
#[tokio::test(start_paused = true)]
async fn an_expired_token_is_refreshed() {
    let directory = single(CLIENT);
    let mut bench = Bench::new([
        short("one", 60, r#","refresh_token":"r1","scope":"read""#),
        // The identity provider keeps the refresh token.
        short("two", 60, ""),
        short("three", 60, r#","refresh_token":"r3""#),
    ]);
    for (token, calls) in [("one", 1), ("two", 2), ("three", 3)] {
        bench.all(&directory).await;
        assert_eq!(
            bench.identity.tokens().last().unwrap(),
            &format!("Bearer {token}")
        );
        assert_eq!(bench.identity.count(), calls);
        // A token is used until 10 seconds before its end.
        tokio::time::advance(Duration::from_secs(45)).await;
        bench.all(&directory).await;
        assert_eq!(bench.identity.count(), calls);
        tokio::time::advance(Duration::from_secs(6)).await;
        assert_eq!(
            bench.state(&directory, "a"),
            TokenState::Expired { can_refresh: true }
        );
    }
    for call in [1, 2] {
        assert_eq!(
            bench.identity.field(call, "grant_type").as_deref(),
            Some("refresh_token")
        );
        assert_eq!(
            bench.identity.field(call, "refresh_token").as_deref(),
            Some("r1")
        );
    }
    let key = bench.view(&directory, "a").key.unwrap();
    assert_eq!(
        bench.session.tokens().state(&key).scope.as_deref(),
        Some("read")
    );
}

#[tokio::test(start_paused = true)]
async fn a_rejected_refresh_gets_a_new_token() {
    let directory = single(CLIENT);
    let mut bench = Bench::new([
        short("one", 60, r#","refresh_token":"r1""#),
        reply(400, r#"{"error":"invalid_grant"}"#),
        short("two", 60, ""),
    ]);
    bench.all(&directory).await;
    tokio::time::advance(Duration::from_secs(100)).await;
    let report = bench.all(&directory).await;
    assert_eq!(error_keys(&report), [""]);
    assert_eq!(bench.identity.tokens(), ["Bearer one", "Bearer two"]);
    assert_eq!(bench.identity.count(), 3);
    assert_eq!(
        warning_keys(&report, 0),
        ["warning.oauth2.token_call_failed"]
    );

    // Without a refresh token, an expired token causes a normal token call.
    tokio::time::advance(Duration::from_secs(100)).await;
    bench.all(&directory).await;
    assert_eq!(
        bench.identity.field(3, "grant_type").as_deref(),
        Some("client_credentials")
    );
}

#[tokio::test(start_paused = true)]
async fn the_settings_can_turn_the_automatic_steps_off() {
    let off = "settings: {autoFetchToken: false, autoRefreshToken: false}\n";
    let directory = single(&format!("{CLIENT}{off}"));
    let mut bench = Bench::new([short("one", 60, r#","refresh_token":"r1""#)]);
    bench.act(&directory, TokenAction::Get).await.unwrap();
    tokio::time::advance(Duration::from_secs(100)).await;
    let report = bench.all(&directory).await;
    assert_eq!(error_keys(&report), ["error.oauth2.no_token"]);
    assert_eq!(bench.identity.count(), 1);
    // The refresh is still possible as an action.
    bench.act(&directory, TokenAction::Refresh).await.unwrap();
    assert_eq!(error_keys(&bench.all(&directory).await), [""]);
}

#[tokio::test]
async fn a_refresh_action_needs_a_refresh_token_and_a_failure_deletes_the_token() {
    let directory = single(CLIENT);
    let bench = Bench::new([
        short("one", 60, ""),
        short("two", 60, r#","refresh_token":"r1""#),
        reply(500, "oops"),
    ]);
    let key = |result: Result<_, EngineError>| result.unwrap_err().key();
    let refresh = || bench.act(&directory, TokenAction::Refresh);
    assert_eq!(key(refresh().await), "error.oauth2.no_refresh_token");
    bench.act(&directory, TokenAction::Get).await.unwrap();
    assert_eq!(key(refresh().await), "error.oauth2.no_refresh_token");
    assert!(matches!(
        bench.state(&directory, "a"),
        TokenState::Active { .. }
    ));
    bench.act(&directory, TokenAction::Get).await.unwrap();
    assert_eq!(key(refresh().await), "error.oauth2.token_status");
    assert_eq!(bench.state(&directory, "a"), TokenState::None);
}

/// A token with a very short lifetime serves the request that got it, and no other (R9).
#[tokio::test(start_paused = true)]
async fn a_short_token_serves_one_request() {
    let directory = folder(&[
        ("opencollection.yml", collection_file(CLIENT)),
        ("a.yml", request("a", 1, "inherit")),
        ("b.yml", request("b", 2, "inherit")),
    ]);
    let mut bench = Bench::new([short("one", 5, ""), short("two", 5, "")]);
    let report = bench.all(&directory).await;
    assert_eq!(error_keys(&report), ["", ""]);
    assert_eq!(bench.identity.tokens(), ["Bearer one", "Bearer two"]);
}

/// FR-031 and FR-032: a token belongs to one resolved configuration in one environment.
#[tokio::test]
async fn each_configuration_and_environment_has_its_own_token() {
    let with_id = |id: &str| format!("{CLIENT}tokenConfig: {{id: {id}}}\n");
    let scope = format!("{CLIENT}scope: \"{{{{level}}}}\"\n");
    let directory = folder(&[
        ("opencollection.yml", collection_file(CLIENT)),
        ("a.yml", request("a", 1, "inherit")),
        // An equal configuration shares the token.
        ("b.yml", request("b", 2, CLIENT)),
        ("c.yml", request("c", 3, &with_id("one"))),
        ("d.yml", request("d", 4, &with_id("two"))),
        ("e.yml", request("e", 5, &scope)),
        (
            "environments/dev.yml",
            "name: dev\nvariables: [{name: level, value: low}]\n".into(),
        ),
        (
            "environments/prod.yml",
            "name: prod\nvariables: [{name: level, value: low}]\n".into(),
        ),
    ]);
    let mut bench = Bench::new([]);
    bench.options.environment = Some("dev".into());
    bench.all(&directory).await;
    assert_eq!(
        bench.identity.tokens(),
        ["1", "1", "2", "3", "4"].map(|number| format!("Bearer access-{number}"))
    );
    bench.options.environment = Some("prod".into());
    bench.all(&directory).await;
    assert_eq!(bench.identity.count(), 8);
    // The tokens of the first environment stay.
    bench.options.environment = Some("dev".into());
    bench.all(&directory).await;
    assert_eq!(bench.identity.count(), 8);
}

#[tokio::test]
async fn a_clear_and_a_401_answer_change_only_what_they_must() {
    let directory = single(CLIENT);
    let mut bench = Bench::with_api([], [reply(401, "{}"), reply(401, "{}")]);
    bench.all(&directory).await;
    bench.all(&directory).await;
    // The answer 401 causes no token call, and the token stays (FR-080).
    assert_eq!(bench.identity.count(), 1);
    assert!(matches!(
        bench.state(&directory, "a"),
        TokenState::Active { .. }
    ));
    let key = bench.view(&directory, "a").key.unwrap();
    bench.session.tokens().clear(&key);
    let snapshot = bench.session.tokens().state(&key);
    assert_eq!(snapshot.state, TokenState::None);
    assert!(!snapshot.has_refresh_token);
    bench.all(&directory).await;
    assert_eq!(
        bench.identity.field(1, "grant_type").as_deref(),
        Some("client_credentials")
    );
    // The end of the session deletes all tokens, also for an earlier copy of the handle.
    let handle = bench.session.tokens().clone();
    bench.session.clear();
    assert!(handle.access_token(&key).is_none());
}

/// FR-061: one run does not repeat a failed token call.
#[tokio::test]
async fn a_failed_token_call_is_not_repeated_in_one_run() {
    let other = format!("{CLIENT}scope: other\n");
    let directory = folder(&[
        ("opencollection.yml", collection_file(CLIENT)),
        ("f/folder.yml", "info: {name: f, seq: 1}\n".into()),
        ("f/a.yml", request("a", 1, "inherit")),
        ("f/b.yml", request("b", 2, "inherit")),
        ("f/c.yml", request("c", 3, &other)),
        ("z.yml", request("z", 9, "inherit")),
    ]);
    let collection = scan(directory.path());
    let id = item_id(collection.items(), "f");
    for target in [RunTarget::Collection, RunTarget::Folder(id)] {
        let steps = if target == RunTarget::Collection {
            4
        } else {
            3
        };
        let mut bench = Bench::new([Reply::Fail("x".into())]);
        let report = bench.run(&collection, target).await;
        let mut expected = vec![
            "error.fake.failed",
            "error.fake.failed",
            "",
            "error.fake.failed",
        ];
        expected.truncate(steps);
        assert_eq!(error_keys(&report), expected);
        assert_eq!(bench.identity.count(), 2);
        assert_eq!(bench.identity.requests.lock().unwrap().len(), 1);
        for step in [0, 1] {
            assert_eq!(
                warning_keys(&report, step),
                ["warning.oauth2.token_call_failed"]
            );
        }
        assert!(report.steps[2].warnings.is_empty());
        // A new run makes a new call.
        let report = bench.run(&collection, target).await;
        assert_eq!(error_keys(&report), vec![""; steps]);
    }

    let mut bench = Bench::new([Reply::Fail("x".into())]);
    bench.options.stop_on_failure = true;
    let report = bench.run(&collection, RunTarget::Collection).await;
    assert_eq!(report.steps[0].status, StepStatus::Error);
    assert!(
        report.steps[1..]
            .iter()
            .all(|step| step.status == StepStatus::Skipped)
    );
    assert_eq!(bench.identity.count(), 1);
}

fn auth_node(text: &str) -> Node {
    parse(text, std::path::Path::new("auth.yml")).unwrap().node
}

/// The unsaved content of an open folder or collection applies, and the view names the parent.
#[tokio::test]
async fn folders_and_collections_have_their_own_view() {
    let directory = folder(&[
        ("opencollection.yml", collection_file(CLIENT)),
        (
            "f/folder.yml",
            "info: {name: Users}\nrequest: {auth: inherit}\n".into(),
        ),
        ("f/a.yml", request("a", 1, "inherit")),
        ("none.yml", request("none", 2, "")),
    ]);
    let collection = scan(directory.path());
    let mut bench = Bench::new([]);
    let root_key = {
        let document = collection.open_defaults(DefaultsOwner::Collection).unwrap();
        let item = AuthItem::Collection {
            collection: &collection,
            document: &document,
        };
        let view = bench
            .runner
            .authorization(item, &bench.options, &bench.session)
            .unwrap();
        assert_eq!(view.inherited_from, None);
        bench
            .runner
            .token_action(
                item,
                TokenAction::Get,
                &bench.options,
                &bench.control,
                &bench.session,
            )
            .await
            .unwrap();
        view.key.unwrap()
    };
    let view = bench.view(&directory, "a");
    assert_eq!(view.inherited_from.as_deref(), Some("Sample"));
    assert_eq!(view.key.as_ref(), Some(&root_key));
    assert_eq!(bench.view(&directory, "none"), AuthView::default());

    let id = item_id(collection.items(), "Users");
    let mut document = collection.open_defaults(DefaultsOwner::Folder(id)).unwrap();
    fn view_of(
        bench: &Bench,
        collection: &Collection,
        id: ItemId,
        document: &apiman_core::collection::DefaultsDocument,
    ) -> AuthView {
        let item = AuthItem::Folder {
            collection,
            id,
            document,
        };
        bench
            .runner
            .authorization(item, &bench.options, &bench.session)
            .unwrap()
    }
    let view = view_of(&bench, &collection, id, &document);
    assert_eq!(view.inherited_from.as_deref(), Some("Sample"));
    assert_eq!(view.key.as_ref(), Some(&root_key));
    document
        .set_field("auth", Some(auth_node(&format!("{CLIENT}scope: own\n"))))
        .unwrap();
    let view = view_of(&bench, &collection, id, &document);
    assert_eq!(view.inherited_from, None);
    assert_ne!(view.key.as_ref(), Some(&root_key));
    // The send uses the token of the collection.
    bench.all(&directory).await;
    assert_eq!(bench.identity.count(), 1);
}

#[tokio::test]
async fn the_prefix_comes_from_the_item_that_has_the_section() {
    let prefixes = "extensions:\n  tui-apiman:\n    oauth2:\n      tokenPrefixes:\n        \
                    .: Root\n        f: Folder\n        f/own.yml: \"\"\n";
    let other = format!("{CLIENT}scope: other\n");
    let directory = folder(&[
        (
            "opencollection.yml",
            format!("{}{prefixes}", collection_file(CLIENT)),
        ),
        (
            "f/folder.yml",
            format!(
                "info: {{name: f}}\nrequest:\n  auth:\n{}",
                indent(&other, 4)
            ),
        ),
        ("f/deep.yml", request("deep", 1, "inherit")),
        ("f/own.yml", request("own", 2, CLIENT)),
        ("top.yml", request("top", 3, "inherit")),
        ("plain.yml", request("plain", 4, CLIENT)),
    ]);
    let mut bench = Bench::new([]);
    bench.all(&directory).await;
    assert_eq!(
        bench.identity.tokens(),
        [
            "Root access-1",
            "Bearer access-2",
            "Folder access-3",
            "access-4"
        ]
    );

    // The unsaved prefix of a draft applies to a send.
    let collection = scan(directory.path());
    let id = item_id(collection.items(), "plain");
    let mut draft: RequestDocument = (*collection.open(id).unwrap()).clone();
    draft.set_token_prefix(Some("Draft".into()));
    let run = SessionRun {
        collection: &collection,
        target: RunTarget::Request(id),
        draft: Some(&draft),
        options: &bench.options,
        control: &bench.control,
    };
    bench
        .runner
        .run_in_session(run, &mut bench.session, &mut bench.attached)
        .await
        .unwrap();
    assert_eq!(bench.identity.tokens().last().unwrap(), "Draft access-5");
}

/// Answers each sign-in with the next function.
type Script = Box<dyn Fn(&SignInRequest) -> Option<Result<AuthorizationCode, EngineError>> + Send>;

struct Scripted {
    script: Mutex<VecDeque<Script>>,
    addresses: Arc<Mutex<Vec<String>>>,
}

impl OAuth2InteractiveAuthorizer for Scripted {
    fn authorize<'a>(
        &'a self,
        request: &'a SignInRequest,
    ) -> BoxFuture<'a, Result<AuthorizationCode, EngineError>> {
        self.addresses
            .lock()
            .unwrap()
            .push(request.address().to_owned());
        let script = self
            .script
            .lock()
            .unwrap()
            .pop_front()
            .expect("one more sign-in");
        let answer = script(request);
        Box::pin(async move {
            match answer {
                Some(answer) => answer,
                // The user does nothing.
                None => std::future::pending().await,
            }
        })
    }
}

fn with_user(
    answers: impl IntoIterator<Item = Reply>,
    script: Vec<Script>,
) -> (Bench, Arc<Mutex<Vec<String>>>) {
    let mut bench = Bench::new(answers);
    let addresses = Arc::new(Mutex::new(Vec::new()));
    let authorizer = Scripted {
        script: Mutex::new(script.into()),
        addresses: Arc::clone(&addresses),
    };
    bench.runner = bench.runner.with_authorizer(Arc::new(authorizer));
    (bench, addresses)
}

fn accept(query: &'static str) -> Script {
    Box::new(move |request| Some(request.accept_callback(query)))
}

fn parameter(address: &str, name: &str) -> Option<String> {
    let query = address.split_once('?')?.1;
    apiman_core::auth::address::query_pairs(query)
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

#[tokio::test]
async fn the_default_authorizer_fails_immediately() {
    let directory = single(CODE);
    let mut bench = Bench::new([]);
    let report = bench.all(&directory).await;
    let error = report.steps[0].error.as_ref().unwrap();
    assert_eq!(error.key, "error.oauth2.sign_in_required");
    assert_eq!(error.args, [("grant", "authorization_code".to_owned())]);
    assert!(report.steps[0].warnings.is_empty());
    assert_eq!(
        (bench.identity.count(), bench.identity.tokens().len()),
        (0, 0)
    );
}

#[tokio::test]
async fn a_sign_in_gives_a_token() {
    for (more, method) in [
        ("", Some("S256")),
        ("pkce: {method: plain}\n", Some("plain")),
        ("pkce: {disabled: true}\n", None),
    ] {
        let directory = single(&format!("{CODE}{more}"));
        let (mut bench, addresses) = with_user([], vec![accept("code=the-code&state=s1")]);
        let report = bench.all(&directory).await;
        assert_eq!(error_keys(&report), [""], "{more}");
        assert_eq!(bench.identity.tokens(), ["Bearer access-1"]);
        let field = |name: &str| bench.identity.field(0, name);
        assert_eq!(field("grant_type").as_deref(), Some("authorization_code"));
        assert_eq!(field("code").as_deref(), Some("the-code"));
        let address = addresses.lock().unwrap()[0].clone();
        assert_eq!(parameter(&address, "redirect_uri"), field("redirect_uri"));
        assert_eq!(parameter(&address, "state").as_deref(), Some("s1"));
        assert_eq!(
            parameter(&address, "code_challenge_method").as_deref(),
            method
        );
        let verifier = field("code_verifier");
        assert_eq!(verifier.is_some(), method.is_some());
        if method == Some("plain") {
            assert_eq!(parameter(&address, "code_challenge"), verifier);
        }
        if let Some(verifier) = &verifier {
            assert!(!format!("{report:?}").contains(verifier.as_str()));
        }
        assert!(!format!("{report:?}").contains("the-code"));
    }
}

/// SC-004: a wrong state value never causes a token call.
#[tokio::test]
async fn a_wrong_state_value_makes_no_token_call() {
    let directory = single(CODE);
    for query in ["code=a", "code=a&state=other", "error=denied&state=other"] {
        let (mut bench, _) = with_user([], vec![accept(query)]);
        let report = bench.all(&directory).await;
        assert_eq!(error_keys(&report), ["error.oauth2.state_mismatch"]);
        assert_eq!(bench.identity.count(), 0);
        assert!(bench.identity.tokens().is_empty());
    }
}

/// FR-061: a failed or cancelled sign-in does not open again in the same run.
#[tokio::test]
async fn one_run_asks_one_time_for_a_sign_in() {
    let directory = folder(&[
        ("opencollection.yml", collection_file(CODE)),
        ("a.yml", request("a", 1, "inherit")),
        ("b.yml", request("b", 2, "inherit")),
    ]);
    let cancelled: Script =
        Box::new(|_| Some(Err(apiman_core::auth::AuthError::SignInCancelled.into())));
    let (mut bench, addresses) = with_user([], vec![cancelled, accept("code=a&state=s1")]);
    let report = bench.all(&directory).await;
    assert_eq!(error_keys(&report), ["error.oauth2.sign_in_cancelled"; 2]);
    assert!(report.steps[0].warnings.is_empty());
    assert_eq!(addresses.lock().unwrap().len(), 1);
    // The next run asks again, and its token serves both requests.
    let report = bench.all(&directory).await;
    assert_eq!(error_keys(&report), ["", ""]);
    assert_eq!(
        (addresses.lock().unwrap().len(), bench.identity.count()),
        (2, 1)
    );
}

#[tokio::test]
async fn a_cancel_stops_a_sign_in() {
    let directory = single(CODE);
    let (mut bench, addresses) = with_user([], vec![Box::new(|_| None)]);
    let cancel = bench.control.cancel.clone();
    let stop = async {
        while addresses.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        cancel.cancel();
    };
    let (report, ()) = tokio::join!(bench.all(&directory), stop);
    assert_eq!(report.steps[0].status, StepStatus::Cancelled);
    assert_eq!(bench.identity.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_rejected_refresh_asks_for_a_new_sign_in() {
    let directory = single(CODE);
    let (mut bench, addresses) = with_user(
        [
            short("one", 60, r#","refresh_token":"r1""#),
            reply(400, r#"{"error":"invalid_grant"}"#),
            short("two", 60, ""),
        ],
        vec![accept("code=a&state=s1"), accept("code=b&state=s1")],
    );
    bench.all(&directory).await;
    tokio::time::advance(Duration::from_secs(100)).await;
    let report = bench.all(&directory).await;
    assert_eq!(error_keys(&report), [""]);
    assert_eq!(addresses.lock().unwrap().len(), 2);
    assert_eq!(bench.identity.field(2, "code").as_deref(), Some("b"));
}
