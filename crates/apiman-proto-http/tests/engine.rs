//! End-to-end tests through `apiman-engine` (SC-012). The engine runs a collection of HTTP
//! requests with this executor. The reports are validated, and no report shows the token.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::i18n::I18nCatalog;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::{RunReport, RunStatus, StepStatus};
use apiman_engine::runner::{CollectionRunner, RunControl};
use apiman_proto_http::{HttpExecutor, HttpUiDescriptor};
use serde_json::Value;
use support::{Canned, Mock, Recorded, block_on, start, start_raw};
use tempfile::TempDir;

/// The token of the login response.
const TOKEN: &str = "abc123";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/login")
}

/// A server with the login and the profile routes. The profile needs the token.
async fn login_server() -> Mock {
    start(|recorded: &Recorded| match recorded.target.as_str() {
        "/login" => Canned {
            status: 200,
            headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
            body: format!("{{\"token\": \"{TOKEN}\"}}").into_bytes(),
        },
        "/profile" if recorded.header("authorization") == Some("Bearer abc123") => Canned {
            status: 200,
            headers: vec![("X-Trace".to_owned(), "t-1".to_owned())],
            body: b"profile for ci".to_vec(),
        },
        _ => Canned::new(401, "denied"),
    })
    .await
}

/// A runner with the HTTP executor and its descriptor, as the application registers them.
fn runner() -> CollectionRunner {
    let mut registry = ExecutorRegistry::new();
    registry
        .register_with_descriptor(
            Arc::new(HttpExecutor::new()),
            Arc::new(HttpUiDescriptor::default()),
        )
        .unwrap();
    CollectionRunner::new(Arc::new(registry))
}

/// Run options that point the variable `host` at the server.
fn options(overrides: &[(&str, &str)]) -> RunOptions {
    RunOptions {
        overrides: overrides
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect::<BTreeMap<_, _>>(),
        ..RunOptions::default()
    }
}

/// Checks the JSON report against the schema and parses the JUnit XML. Returns both texts.
fn formats(report: &RunReport) -> String {
    let json = report.to_json(&I18nCatalog::english());
    let value: Value = serde_json::from_str(&json).unwrap();
    let schema_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../specs/001-core-engine-foundation/contracts/run-report.schema.json"
    );
    let schema: Value = serde_json::from_slice(&fs::read(schema_path).unwrap()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(&value)
        .map(|error| error.to_string())
        .collect();
    assert!(
        errors.is_empty(),
        "the JSON report breaks the schema: {errors:?}"
    );
    let xml = report.to_junit_xml(&I18nCatalog::english());
    roxmltree::Document::parse(&xml).expect("the JUnit XML parses");
    format!("{json}\n{xml}")
}

#[test]
fn step_two_sends_the_token_and_the_run_passes() {
    block_on(async {
        let server = login_server().await;
        let collection = Collection::scan(&fixture(), &PathAccess::default()).unwrap();
        let url = format!("http://127.0.0.1:{}", server.address.port());
        let report = runner()
            .run(
                &collection,
                RunTarget::Collection,
                &options(&[("host", &url)]),
                &RunControl::default(),
            )
            .await
            .unwrap();

        assert_eq!(report.status, RunStatus::Passed);
        assert_eq!(report.steps.len(), 2);
        assert!(
            report
                .steps
                .iter()
                .all(|step| step.status == StepStatus::Passed)
        );
        let seen = server.requests();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].header("authorization"), Some("Bearer abc123"));

        let text = formats(&report);
        assert!(!text.contains(TOKEN), "no report may show the token");
    });
}

#[test]
fn a_failed_assertion_fails_the_step_and_the_report_still_validates() {
    block_on(async {
        let server = login_server().await;
        let directory = TempDir::new().unwrap();
        fs::write(
            directory.path().join("opencollection.yml"),
            "opencollection: 1.0.0\n\ninfo:\n  name: Failing\n",
        )
        .unwrap();
        fs::write(
            directory.path().join("01-wrong-status.yml"),
            "info:\n  name: Wrong status\n  type: http\n  seq: 1\n\nhttp:\n  method: GET\n  url: \"{{host}}/profile\"\n\nruntime:\n  assertions:\n    - expression: res.status\n      operator: eq\n      value: \"201\"\n",
        )
        .unwrap();
        let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
        let url = format!("http://127.0.0.1:{}", server.address.port());
        let report = runner()
            .run(
                &collection,
                RunTarget::Collection,
                &options(&[("host", &url)]),
                &RunControl::default(),
            )
            .await
            .unwrap();

        assert_eq!(report.status, RunStatus::Failed);
        assert_eq!(report.steps[0].status, StepStatus::Failed);
        formats(&report);
    });
}

#[test]
fn a_cancelled_run_reports_the_cancellation() {
    block_on(async {
        let server = login_server().await;
        // A server that never answers keeps the second step open until the run is cancelled.
        let silent = start_raw(|stream| async move {
            let _open = stream;
            tokio::time::sleep(Duration::from_secs(3600)).await;
        })
        .await;
        let directory = TempDir::new().unwrap();
        fs::write(
            directory.path().join("opencollection.yml"),
            "opencollection: 1.0.0\n\ninfo:\n  name: Cancelled\n",
        )
        .unwrap();
        fs::write(
            directory.path().join("01-first.yml"),
            "info:\n  name: First\n  type: http\n  seq: 1\n\nhttp:\n  method: GET\n  url: \"{{host}}/profile\"\n",
        )
        .unwrap();
        fs::write(
            directory.path().join("02-silent.yml"),
            "info:\n  name: Silent\n  type: http\n  seq: 2\n\nhttp:\n  method: GET\n  url: \"{{silent}}/hang\"\n",
        )
        .unwrap();
        let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
        let url = format!("http://127.0.0.1:{}", server.address.port());
        let silent_url = format!("http://127.0.0.1:{}", silent.address.port());
        let control = RunControl::default();
        let cancel = control.cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            cancel.cancel();
        });
        let report = runner()
            .run(
                &collection,
                RunTarget::Collection,
                &options(&[("host", &url), ("silent", &silent_url)]),
                &control,
            )
            .await
            .unwrap();

        assert_eq!(report.status, RunStatus::Cancelled);
        formats(&report);
    });
}
