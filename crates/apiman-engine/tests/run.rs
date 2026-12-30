//! Runs of a collection with a fake executor (SC-013).

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use std::fs;
use std::path::Path;

use apiman_core::i18n::I18nCatalog;
use apiman_core::protocol::ProtocolKind;
use apiman_core::request::{CallerCertificate, RequestModel};
use apiman_core::variables::VariableScopes;
use apiman_engine::error::EngineError;
use apiman_engine::event::RunEvent;
use apiman_engine::options::{RunOptions, RunTarget, TlsOptions};
use apiman_engine::report::{RunReport, RunStatus, StepStatus};
use apiman_engine::runner::RunControl;

use support::{Reply, reply, request, runner, sample_collection, scan, write};

const LOGIN: &str = r#"{"token": "tk-123456"}"#;

fn options() -> RunOptions {
    RunOptions {
        environment: Some("test".into()),
        ..RunOptions::default()
    }
}

async fn run_all(
    directory: &tempfile::TempDir,
    replies: Vec<Reply>,
    options: &RunOptions,
) -> (Result<RunReport, EngineError>, Vec<RequestModel>) {
    let (runner, sent) = runner(replies);
    let collection = scan(directory.path());
    let report = runner
        .run(
            &collection,
            RunTarget::Collection,
            options,
            &RunControl::default(),
        )
        .await;
    let sent = sent.lock().unwrap().clone();
    (report, sent)
}

fn header<'a>(request: &'a RequestModel, name: &str) -> Vec<&'a str> {
    request
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str())
        .collect()
}

fn text<'a>(request: &'a RequestModel, path: &[&str]) -> Option<&'a str> {
    request.payload.get_path(path)?.as_str()
}

#[tokio::test]
async fn runs_the_steps_in_order_with_captures_and_inheritance() {
    let directory = sample_collection();
    let (report, sent) = run_all(&directory, vec![reply(200, LOGIN)], &options()).await;
    let report = report.unwrap();
    assert_eq!(report.status, RunStatus::Passed, "{report:?}");
    assert_eq!(report.name, "Sample");
    let paths: Vec<_> = report.steps.iter().map(|step| step.path.as_str()).collect();
    assert_eq!(paths, ["login.yml", "profile.yml", "nested/item.yml"]);
    assert_eq!(report.summary.steps.passed, 3);
    assert_eq!(report.summary.assertions.passed, 1);
    assert_eq!(report.steps[0].captures[0].variable, "token");

    let [login, profile, item] = sent.as_slice() else {
        panic!("three requests");
    };
    assert_eq!(text(login, &["body", "data"]), Some(r#"{"user": "ada"}"#));
    assert_eq!(text(login, &["url"]), Some("http://collection/login"));
    assert_eq!(text(login, &["auth"]), None, "no auth without `inherit`");
    // The captured token and the default `.env` value (FR-117).
    assert_eq!(text(profile, &["auth", "token"]), Some("tk-123456"));
    assert_eq!(text(profile, &["url"]), Some("http://collection/me/4242"));
    assert_eq!(header(profile, "x-level"), ["request"]);
    assert_eq!(header(profile, "x-collection"), ["yes"]);
    assert_eq!(profile.options.max_redirects, 2);
    assert_eq!(profile.options.timeout, Some(Duration::from_secs(7)));
    assert_eq!(header(item, "x-level"), ["folder"]);
    assert_eq!(text(item, &["url"]), Some("http://folder/item"));
    assert_eq!(item.options.max_redirects, 1);
}

#[tokio::test]
async fn runs_a_folder_or_one_request() {
    let directory = sample_collection();
    let collection = scan(directory.path());
    let folder = &collection.items()[2];
    let (runner, _) = runner([]);
    let control = RunControl::default();
    let report = runner
        .run(
            &collection,
            RunTarget::Folder(folder.id),
            &options(),
            &control,
        )
        .await
        .unwrap();
    assert_eq!((report.name.as_str(), report.steps.len()), ("Nested", 1));
    let target = RunTarget::Request(folder.children[0].id);
    let report = runner
        .run(&collection, target, &options(), &control)
        .await
        .unwrap();
    assert_eq!(report.name, "Item");
    let wrong = RunTarget::Folder(folder.children[0].id);
    let error = runner
        .run(&collection, wrong, &options(), &control)
        .await
        .unwrap_err();
    assert_eq!(error.key(), "error.engine.unknown_target");
}

#[tokio::test]
async fn keeps_documents_that_the_caller_opened() {
    let directory = sample_collection();
    let collection = scan(directory.path());
    let id = collection.items()[0].id;
    collection.open(id).unwrap();
    let (runner, _) = runner([reply(200, LOGIN)]);
    runner
        .run(
            &collection,
            RunTarget::Collection,
            &options(),
            &RunControl::default(),
        )
        .await
        .unwrap();
    assert!(collection.is_loaded(id));
    assert!(!collection.is_loaded(collection.items()[1].id));
}

#[tokio::test]
async fn evaluates_all_targets_and_stops_on_failure() {
    let directory = tempfile::tempdir().unwrap();
    let assertions = r#"runtime:
  assertions:
    - {expression: res.status, operator: eq, value: "201"}
    - {expression: res.headers.x-id, operator: eq, value: "7"}
    - {expression: res.responseTime, operator: lt, value: "1000"}
    - {expression: res.body.id, operator: eq, value: "7"}
    - {expression: res.status, operator: like, value: "1"}
    - {expression: res.status, operator: eq, value: "0", disabled: true}
"#;
    write(directory.path(), "a.yml", &request("a", 1, assertions));
    write(directory.path(), "b.yml", &request("b", 2, ""));
    let response = || Reply::Response {
        status: 201,
        headers: vec![("X-Id".into(), "7".into())],
        body: br#"{"id": 7}"#.to_vec(),
    };

    let (report, _) = run_all(&directory, vec![response()], &RunOptions::default()).await;
    let report = report.unwrap();
    let passed: Vec<_> = report.steps[0]
        .assertions
        .iter()
        .map(|a| a.passed)
        .collect();
    assert_eq!(passed, [true, true, true, true, false]);
    let error = report.steps[0].assertions[4].error.as_ref().unwrap();
    assert_eq!(error.key, "error.assertion.unknown_operator");
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(report.steps[1].status, StepStatus::Passed);

    let stop = RunOptions {
        stop_on_failure: true,
        ..RunOptions::default()
    };
    let (report, sent) = run_all(&directory, vec![response()], &stop).await;
    let report = report.unwrap();
    assert_eq!(report.steps[0].status, StepStatus::Failed);
    assert_eq!(report.steps[1].status, StepStatus::Skipped);
    assert_eq!(sent.len(), 1);
}

#[tokio::test]
async fn reports_step_errors_and_continues() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let body_checks = r#"runtime:
  scripts: [{type: tests, code: x}]
  assertions:
    - {expression: res.body.a, operator: isDefined}
    - {expression: res.status, operator: eq, value: "200"}
  actions:
    - {type: set-variable, phase: before-request, selector: {expression: a, method: jsonq}, variable: {name: b, scope: runtime}}
"#;
    write(root, "a.yml", &request("a", 1, body_checks));
    write(
        root,
        "b.yml",
        "info: {name: b, type: graphql, seq: 2}\ngraphql: {url: u}\n",
    );
    write(
        root,
        "c.yml",
        &request("c", 3, "  headers: [{name: a, value: '{{none}}'}]\n"),
    );
    write(
        root,
        "d.yml",
        "info: {name: d, type: http, seq: 4}\nhttp: [\n",
    );
    write(root, "e.yml", &request("e", 5, "  auth: {type: digest}\n"));
    std::fs::create_dir(root.join("empty")).unwrap();
    let options = RunOptions {
        ram_limit: 2,
        ..RunOptions::default()
    };
    let (report, sent) = run_all(&directory, vec![reply(200, r#"{"a":1}"#)], &options).await;
    let report = report.unwrap();

    let first = &report.steps[0];
    assert!(first.response.as_ref().unwrap().body_on_disk);
    assert_eq!(
        first.assertions[0].error.as_ref().unwrap().key,
        "error.expression.body_exceeds_ram_limit"
    );
    assert!(first.assertions[1].passed);
    let warnings: Vec<_> = first.warnings.iter().map(|warning| warning.key).collect();
    assert_eq!(
        warnings,
        ["warning.script_not_run", "warning.action_unsupported"]
    );
    let keys: Vec<_> = report.steps[1..]
        .iter()
        .map(|step| step.error.as_ref().unwrap().key)
        .collect();
    assert_eq!(
        keys,
        [
            "error.engine.unregistered_protocol",
            "error.variable.undefined",
            "error.yaml.syntax",
            "error.fake.unsupported_auth",
        ]
    );
    assert_eq!(report.summary.steps.error, 4);
    assert_eq!(sent.len(), 1);
}

#[tokio::test]
async fn an_empty_folder_passes() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("empty")).unwrap();
    let collection = scan(directory.path());
    let (runner, _) = runner([]);
    let target = RunTarget::Folder(collection.items()[0].id);
    let report = runner
        .run(
            &collection,
            target,
            &RunOptions::default(),
            &RunControl::default(),
        )
        .await
        .unwrap();
    assert_eq!(report.status, RunStatus::Passed);
    assert_eq!(report.summary.steps.total, 0);
}

#[tokio::test]
async fn sends_the_events_in_order() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "a.yml", &request("a", 1, ""));
    write(
        directory.path(),
        "b.yml",
        &request("b", 2, "  headers: [{name: a, value: '{{none}}'}]\n"),
    );
    write(directory.path(), "c.yml", &request("c", 3, ""));
    let events = Arc::new(Mutex::new(Vec::new()));
    let store = Arc::clone(&events);
    let control = RunControl {
        events: Some(Arc::new(move |event| {
            store.lock().unwrap().push(match event {
                RunEvent::RunStarted { total_steps } => format!("run {total_steps}"),
                RunEvent::StepStarted { index, name, .. } => format!("start {index} {name}"),
                RunEvent::StepFinished { index, result } => {
                    format!("end {index} {:?}", result.status)
                }
                RunEvent::RunFinished { status, .. } => format!("done {status:?}"),
            });
        })),
        ..RunControl::default()
    };
    let options = RunOptions {
        stop_on_failure: true,
        ..RunOptions::default()
    };
    let (runner, _) = runner([]);
    runner
        .run(
            &scan(directory.path()),
            RunTarget::Collection,
            &options,
            &control,
        )
        .await
        .unwrap();
    assert_eq!(
        *events.lock().unwrap(),
        [
            "run 3",
            "start 0 a",
            "end 0 Passed",
            "start 1 b",
            "end 1 Error",
            "end 2 Skipped",
            "done Failed",
        ]
    );
}

#[tokio::test]
async fn selects_the_dotenv_file() {
    let directory = sample_collection();
    let root = directory.path();
    std::fs::remove_file(root.join(".env")).unwrap();
    // Without the file, the run starts and the variable is undefined (FR-117).
    let (report, _) = run_all(&directory, vec![reply(200, LOGIN)], &options()).await;
    let error = report.unwrap().steps[1].error.clone().unwrap();
    assert_eq!(error.key, "error.variable.undefined");

    write(root, "env/other.env", "DOTENV_ID=9\n");
    let environment =
        "name: test\nvariables: [{name: user, value: ada}]\ndotEnvFilePath: env/other.env\n";
    write(root, "environments/test.yml", environment);
    let (_, sent) = run_all(&directory, vec![reply(200, LOGIN)], &options()).await;
    assert_eq!(text(&sent[1], &["url"]), Some("http://collection/me/9"));

    // FR-118: a missing target stops the run.
    std::fs::remove_file(root.join("env/other.env")).unwrap();
    let (report, sent) = run_all(&directory, vec![], &options()).await;
    assert_eq!(report.unwrap_err().key(), "error.file.not_found");
    assert!(sent.is_empty());
}

#[tokio::test]
async fn gives_the_network_settings_to_the_executor() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "opencollection.yml",
        "config:\n  proxy: {disabled: true}\n  clientCertificates:\n    - {domain: b, type: pem, certificateFilePath: c.pem, privateKeyFilePath: k.pem}\n",
    );
    write(
        root,
        "environments/test.yml",
        "name: test\nclientCertificates:\n  - {domain: a, type: pkcs12, pkcs12FilePath: a.p12, passphrase: '{{pass}}'}\n",
    );
    write(root, "a.yml", &request("a", 1, ""));
    let mut options = options();
    options
        .overrides
        .insert("pass".into(), "open sesame".into());
    options.tls.ca_path = Some("ca.pem".into());
    options.tls.use_default_trust_store = false;
    options.tls.allow_insecure_tls = true;
    options.use_cookie_jar = false;
    let (_, sent) = run_all(&directory, vec![], &options).await;
    let sent = &sent[0].options;
    assert_eq!(sent.ca_path, options.tls.ca_path);
    assert!(!sent.use_default_trust_store && sent.allow_insecure_tls);
    assert!(!sent.use_cookie_jar && !sent.use_system_proxy);
    let domains: Vec<_> = sent
        .client_certificates
        .iter()
        .map(|certificate| certificate.domain.as_str())
        .collect();
    assert_eq!(domains, ["a", "b"]);
    assert_eq!(
        sent.client_certificates[0].passphrase.as_deref(),
        Some("open sesame")
    );
}

#[tokio::test]
async fn selects_the_timeout() {
    for (request_value, run_value, expected) in [
        (Some(5), None, 5),
        (None, Some(9), 9),
        (Some(5), Some(9), 5),
        (Some(9), Some(5), 5),
        (Some(0), None, 30_000),
        (None, None, 30_000),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let settings = request_value.map_or(String::new(), |ms: u64| {
            format!("settings: {{timeout: {ms}}}\n")
        });
        write(directory.path(), "a.yml", &request("a", 1, &settings));
        let options = RunOptions {
            timeout: run_value.map(Duration::from_millis),
            ..RunOptions::default()
        };
        let (_, sent) = run_all(&directory, vec![], &options).await;
        let expected = Some(Duration::from_millis(expected));
        assert_eq!(sent[0].options.timeout, expected);
    }
}

#[tokio::test]
async fn a_damaged_shared_file_has_its_effect() {
    for file in ["opencollection.yml", "environments/test.yml"] {
        let directory = sample_collection();
        write(directory.path(), file, "a: [\n");
        let (report, sent) = run_all(&directory, vec![], &options()).await;
        assert_eq!(report.unwrap_err().key(), "error.yaml.syntax", "{file}");
        assert!(sent.is_empty());
    }
    let directory = sample_collection();
    write(
        directory.path(),
        "nested/folder.yml",
        "info: {name: Nested, seq: 3}\nrequest: [\n",
    );
    let (report, _) = run_all(&directory, vec![reply(200, LOGIN)], &options()).await;
    let report = report.unwrap();
    assert_eq!(report.steps[1].status, StepStatus::Passed);
    assert_eq!(report.steps[2].status, StepStatus::Error);

    // The full file is valid YAML, but the scan rejects its `info`.
    let directory = sample_collection();
    write(
        directory.path(),
        "nested/folder.yml",
        "info: {name: Nested, seq: x}\n",
    );
    let (report, _) = run_all(&directory, vec![reply(200, LOGIN)], &options()).await;
    let step = &report.unwrap().steps[2];
    assert_eq!(step.status, StepStatus::Error);
    assert_eq!(step.error.as_ref().unwrap().key, "error.yaml.invalid_field");
}

#[tokio::test]
async fn runs_one_model_with_the_variables_of_the_caller() {
    let (runner, sent) = runner([reply(200, "{}")]);
    let mut model = RequestModel::new("single", ProtocolKind::HTTP);
    model
        .payload
        .insert_ordered("url", apiman_core::yaml::Node::string("{{host}}"), &[]);
    let mut scopes = VariableScopes::default();
    scopes.overrides.insert("host".into(), "h".into());
    let result = runner
        .run_request(
            &model,
            scopes,
            &RunOptions::default(),
            &RunControl::default(),
        )
        .await
        .unwrap();
    assert_eq!(result.report.status, RunStatus::Passed);
    assert_eq!(result.response.unwrap().status, 200);
    assert_eq!(text(&sent.lock().unwrap()[0], &["url"]), Some("h"));
}

#[test]
fn the_run_futures_can_move_between_threads() {
    fn check<T: Send>(_: T) {}
    let directory = sample_collection();
    let collection = scan(directory.path());
    let (runner, _) = runner([]);
    let options = RunOptions::default();
    let control = RunControl::default();
    check(runner.run(&collection, RunTarget::Collection, &options, &control));
    let model = RequestModel::new("single", ProtocolKind::HTTP);
    let scopes = VariableScopes::default();
    check(runner.run_request(&model, scopes, &options, &control));
}

#[tokio::test]
async fn reports_a_folder_that_the_scan_cannot_read() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "a.yml", &request("a", 1, ""));
    // The folders below the depth limit of 64 levels are not read.
    let deep = "d/".repeat(70);
    write(
        directory.path(),
        &format!("{deep}b.yml"),
        &request("b", 1, ""),
    );
    let (report, sent) = run_all(&directory, vec![], &RunOptions::default()).await;
    let report = report.unwrap();
    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(report.summary.steps.error, 1);
    let step = &report.steps[1];
    assert_eq!(
        step.error.as_ref().unwrap().key,
        "error.limit.directory_depth"
    );
    assert!(step.path.starts_with("d/d/"), "{}", step.path);
    assert_eq!(sent.len(), 1);
}

#[tokio::test]
async fn reports_only_the_warnings_of_the_run() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "environments/a.yml", "name: a\nbogus: 1\n");
    write(root, "environments/b.yml", "name: b\n");
    write(root, "f/folder.yml", "bogus: 1\n");
    write(root, "f/a.yml", &request("a", 1, ""));
    write(root, "c.yml", &request("c", 2, ""));
    let collection = scan(root);
    let (runner, _) = runner([]);
    let run = async |environment: &str, target| {
        let options = RunOptions {
            environment: Some(environment.into()),
            ..RunOptions::default()
        };
        let control = RunControl::default();
        let report = runner.run(&collection, target, &options, &control).await;
        report.unwrap().warnings.len()
    };
    assert_eq!(run("a", RunTarget::Collection).await, 2);
    assert_eq!(run("b", RunTarget::Collection).await, 1);
    let outside = RunTarget::Request(collection.items()[0].id);
    assert_eq!(run("b", outside).await, 0);
}

#[tokio::test]
async fn an_invalid_default_setting_names_its_file() {
    for settings in [
        "{http: {timeout: soon}}",
        "{http: 5}",
        "{graphql: {maxRedirects: x}}",
    ] {
        let text = format!("request:\n  settings: {settings}\n");

        let directory = tempfile::tempdir().unwrap();
        write(directory.path(), "f/folder.yml", &text);
        write(directory.path(), "f/a.yml", &request("a", 1, ""));
        let (report, _) = run_all(&directory, vec![], &RunOptions::default()).await;
        let error = report.unwrap().steps[0].error.clone().unwrap();
        assert_eq!(error.key, "error.yaml.invalid_field", "{settings}");
        assert!(error.args[0].1.ends_with("folder.yml"), "{error:?}");

        write(directory.path(), "opencollection.yml", &text);
        let (report, _) = run_all(&directory, vec![], &RunOptions::default()).await;
        let error = report.unwrap_err();
        assert!(
            error.args()[0].1.ends_with("opencollection.yml"),
            "{settings}"
        );
    }
}

#[tokio::test]
async fn applies_the_lower_redirect_limit() {
    let directory = sample_collection();
    let low = RunOptions {
        max_redirects: Some(1),
        ..options()
    };
    let (report, sent) = run_all(&directory, vec![reply(200, LOGIN)], &low).await;
    report.unwrap();
    assert_eq!(
        sent[1].options.max_redirects, 1,
        "the caller value is lower"
    );
    assert_eq!(
        sent[2].options.max_redirects, 1,
        "the folder value is lower"
    );

    let high = RunOptions {
        max_redirects: Some(10),
        ..options()
    };
    let (report, sent) = run_all(&directory, vec![reply(200, LOGIN)], &high).await;
    report.unwrap();
    assert_eq!(sent[1].options.max_redirects, 2, "the file value is lower");
    assert_eq!(
        sent[2].options.max_redirects, 1,
        "the folder value is lower"
    );

    let bare = tempfile::tempdir().unwrap();
    write(bare.path(), "a.yml", &request("a", 1, ""));
    write(
        bare.path(),
        "b.yml",
        &request("b", 2, "settings:\n  followRedirects: false\n"),
    );
    let caller = RunOptions {
        max_redirects: Some(7),
        ..RunOptions::default()
    };
    let (report, sent) = run_all(&bare, vec![], &caller).await;
    report.unwrap();
    assert_eq!(sent[0].options.max_redirects, 7, "no file value");
    assert_eq!(sent[1].options.max_redirects, 0, "followRedirects false");
}

#[tokio::test]
async fn limits_one_model_with_the_caller_value() {
    let (runner, sent) = runner([reply(200, "{}")]);
    let mut model = RequestModel::new("single", ProtocolKind::HTTP);
    model.options.max_redirects = 9;
    let options = RunOptions {
        max_redirects: Some(3),
        ..RunOptions::default()
    };
    runner
        .run_request(
            &model,
            VariableScopes::default(),
            &options,
            &RunControl::default(),
        )
        .await
        .unwrap();
    assert_eq!(sent.lock().unwrap()[0].options.max_redirects, 3);
}

#[tokio::test]
async fn turns_off_the_proxy_only_when_the_caller_asks() {
    let directory = sample_collection();
    let (_, sent) = run_all(&directory, vec![reply(200, LOGIN)], &options()).await;
    assert!(sent.iter().all(|request| request.options.use_system_proxy));
    let off = RunOptions {
        use_system_proxy: false,
        ..options()
    };
    let (_, sent) = run_all(&directory, vec![reply(200, LOGIN)], &off).await;
    assert!(sent.iter().all(|request| !request.options.use_system_proxy));
}

#[tokio::test]
async fn reads_caller_environment_and_dotenv_files_outside_the_collection() {
    let directory = sample_collection();
    let outside = tempfile::tempdir().unwrap();
    let environment_file = outside.path().join("ci.yml");
    fs::write(
        &environment_file,
        "name: ci\nvariables:\n  - {name: user, value: grace}\n",
    )
    .unwrap();
    let dotenv_file = outside.path().join("ci.env");
    fs::write(&dotenv_file, "DOTENV_ID=9999\n").unwrap();
    let caller = RunOptions {
        // The caller file replaces the environment name.
        environment: Some("test".into()),
        environment_file: Some(environment_file),
        dotenv_file: Some(dotenv_file),
        ..RunOptions::default()
    };
    let (report, sent) = run_all(&directory, vec![reply(200, LOGIN)], &caller).await;
    let report = report.unwrap();
    assert_eq!(report.status, RunStatus::Passed, "{report:?}");
    assert_eq!(
        text(&sent[0], &["body", "data"]),
        Some(r#"{"user": "grace"}"#)
    );
    // The caller `.env` file replaces the equal name of the collection `.env` file.
    assert_eq!(text(&sent[1], &["url"]), Some("http://collection/me/9999"));
    let json = report.to_json(&I18nCatalog::english());
    assert!(!json.contains("9999") && !json.contains("4242"), "{json}");

    let missing = RunOptions {
        environment_file: Some(outside.path().join("none.yml")),
        ..RunOptions::default()
    };
    let (report, sent) = run_all(&directory, vec![], &missing).await;
    assert_eq!(report.unwrap_err().key(), "error.file.not_found");
    assert!(sent.is_empty());

    let bad = outside.path().join("bad.env");
    fs::write(&bad, "not valid\n").unwrap();
    let invalid = RunOptions {
        dotenv_file: Some(bad),
        ..RunOptions::default()
    };
    let (report, sent) = run_all(&directory, vec![], &invalid).await;
    assert_eq!(report.unwrap_err().key(), "error.dotenv.syntax");
    assert!(sent.is_empty());
}

#[tokio::test]
async fn caller_certificate_replaces_the_collection_certificates() {
    let directory = sample_collection();
    // The unused certificate has an undefined variable. It causes no error.
    write(
        directory.path(),
        "environments/test.yml",
        "name: test\nvariables:\n  - {name: user, value: ada}\nclientCertificates:\n  - {domain: h, type: pkcs12, pkcs12FilePath: missing.p12, passphrase: \"{{undefined_value}}\"}\n",
    );
    let caller = RunOptions {
        environment: Some("test".into()),
        tls: TlsOptions {
            client_certificate: Some(CallerCertificate {
                certificate: "/keys/client.pem".into(),
                private_key: "/keys/client.key".into(),
            }),
            ..TlsOptions::default()
        },
        ..RunOptions::default()
    };
    let (report, sent) = run_all(&directory, vec![reply(200, LOGIN)], &caller).await;
    let report = report.unwrap();
    assert_eq!(report.status, RunStatus::Passed, "{report:?}");
    for request in &sent {
        assert!(request.options.client_certificates.is_empty());
        let caller = request.options.caller_certificate.as_ref().unwrap();
        assert_eq!(caller.certificate, Path::new("/keys/client.pem"));
    }
}

#[tokio::test]
async fn skip_all_headers_hides_the_values_of_header_assertions() {
    let directory = tempfile::tempdir().unwrap();
    let assertion = "runtime:\n  assertions:\n    - {expression: res.headers.x-id, operator: eq, value: \"s3cret-7\"}\n";
    write(directory.path(), "a.yml", &request("a", 1, assertion));
    let response = Reply::Response {
        status: 200,
        headers: vec![("X-Id".into(), "other-9".into())],
        body: Vec::new(),
    };
    let options = RunOptions {
        skip_all_headers: true,
        ..RunOptions::default()
    };
    let (report, _) = run_all(&directory, vec![response], &options).await;
    let report = report.unwrap();
    let result = &report.steps[0].assertions[0];
    assert_eq!(result.expression, "res.headers.x-id");
    assert!(!result.passed);
    let catalog = I18nCatalog::english();
    for text in [report.to_json(&catalog), report.to_junit_xml(&catalog)] {
        assert!(!text.contains("s3cret-7"), "{text}");
        assert!(!text.contains("other-9"), "{text}");
        assert!(text.contains("res.headers.x-id"), "{text}");
    }
}
