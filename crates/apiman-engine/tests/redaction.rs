//! No report and no event contains a secret (SC-011).

mod support;

use std::sync::{Arc, Mutex};

use apiman_core::i18n::I18nCatalog;
use apiman_engine::event::RunEvent;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::report::RunReport;
use apiman_engine::runner::RunControl;

use support::{Reply, request, runner, scan, write};

/// The secrets that the engine knows before the first step.
const EARLY: [&str; 6] = [
    "env-secret",
    "override-secret",
    "dotenv secret/1",
    "cookie-value-1",
    "custom-header-value",
    "open sesame",
];
/// A value that only a later step captures.
const LATE: &str = "late-captured";

async fn run(skip_all_headers: bool) -> (RunReport, String) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "environments/test.yml",
        "name: test\nvariables: [{secret: true, name: api}]\nclientCertificates:\n  - {domain: a, type: pkcs12, pkcs12FilePath: a.p12, passphrase: open sesame}\n",
    );
    write(root, ".env", "api=env-secret\nLONG=dotenv secret/1\n");
    let checks = r#"  headers: [{name: a, value: "{{api}}"}]
runtime:
  assertions:
    - {expression: res.headers.authorization, operator: eq, value: "{{token}}"}
    - {expression: res.headers.set-cookie, operator: matches, value: "(cookie-value-1"}
    - {expression: res.body.echo, operator: eq, value: "{{api}} {{token}} {{LONG}}"}
    - {expression: res.body.long, operator: eq, value: x}
"#;
    write(root, "a.yml", &request("Step env-secret", 1, checks));
    write(root, "b.yml", &request("b", 2, ""));
    let capture = r#"runtime:
  actions:
    - {type: set-variable, phase: after-response, selector: {expression: res.body.id, method: jsonq}, variable: {name: id, scope: runtime}}
"#;
    write(root, "c.yml", &request("c", 3, capture));

    // The secret crosses character 256 of `actual`.
    let body = format!(
        r#"{{"echo": "env-secret override-secret dotenv secret/1 open sesame {LATE}",
            "long": "{}env-secret{}"}}"#,
        "p".repeat(250),
        "q".repeat(50),
    );
    let first = Reply::Response {
        status: 200,
        headers: vec![
            ("Authorization".into(), "Bearer unlisted-token".into()),
            ("Set-Cookie".into(), "cookie-value-1".into()),
            ("X-Company".into(), "custom-header-value".into()),
            ("X-Echo".into(), format!("env-secret \u{1b}[2J {LATE}")),
        ],
        body: body.into_bytes(),
    };
    let failure =
        Reply::Fail("http://h/?a=env-secret&b=dotenv%20secret%2F1&c=override-secret".to_owned());
    let third = support::reply(200, &format!(r#"{{"id": "{LATE}"}}"#));
    let (runner, _) = runner([first, failure, third]);

    let events = Arc::new(Mutex::new(String::new()));
    let store = Arc::clone(&events);
    let control = RunControl {
        events: Some(Arc::new(move |event: RunEvent| {
            store.lock().unwrap().push_str(&format!("{event:?}\n"));
        })),
        ..RunControl::default()
    };
    let mut options = RunOptions {
        environment: Some("test".into()),
        sensitive_headers: vec!["x-company".into()],
        skip_all_headers,
        ..RunOptions::default()
    };
    options
        .overrides
        .insert("token".into(), "override-secret".into());
    let report = runner
        .run(&scan(root), RunTarget::Collection, &options, &control)
        .await
        .unwrap();
    let events = events.lock().unwrap().clone();
    (report, events)
}

#[tokio::test]
async fn masks_secrets_in_both_formats_and_all_events() {
    let (report, events) = run(false).await;
    let catalog = I18nCatalog::english();
    let json = report.to_json(&catalog);
    let xml = report.to_junit_xml(&catalog);
    for secret in EARLY.into_iter().chain(["unlisted-token"]) {
        for output in [&json, &xml, &events] {
            assert!(!output.contains(secret), "{secret} in {output}");
        }
    }
    for output in [&json, &xml] {
        assert!(!output.contains(LATE), "{output}");
        assert!(!output.contains("dotenv%20secret"), "{output}");
        assert!(!output.contains('\u{1b}'), "{output}");
    }
    assert!(json.contains("[REDACTED]") && json.contains("X-Echo"));
    let long = report.steps[0].assertions[3].actual.as_deref().unwrap();
    assert!(long.chars().count() <= 256);
    assert!(long.starts_with("ppp") && !long.contains("env"), "{long}");
}

#[tokio::test]
async fn can_omit_all_headers() {
    let (report, events) = run(true).await;
    let json = report.to_json(&I18nCatalog::english());
    assert!(report.steps[0].response.as_ref().unwrap().headers.is_none());
    for output in [&json, &events] {
        assert!(!output.contains("X-Echo"), "{output}");
    }
}

/// The run shortens `actual` two times. The first cut must not keep a part of a secret.
#[tokio::test]
async fn a_cut_value_keeps_no_part_of_a_secret() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let checks =
        "runtime:\n  assertions:\n    - {expression: res.body.v, operator: eq, value: x}\n";
    write(root, "a.yml", &request("a", 1, checks));
    // The second secret crosses character 4,096.
    let first = "a".repeat(4050);
    let second = "b".repeat(100);
    let body = format!(r#"{{"v": "{first}{second}"}}"#);
    let (runner, _) = runner([support::reply(200, &body)]);
    let mut options = RunOptions::default();
    options.overrides.insert("first".into(), first);
    options.overrides.insert("second".into(), second);

    let report = runner
        .run(
            &scan(root),
            RunTarget::Collection,
            &options,
            &RunControl::default(),
        )
        .await
        .unwrap();

    assert_eq!(
        report.steps[0].assertions[0].actual.as_deref(),
        Some("[REDACTED][REDACTED]")
    );
}
