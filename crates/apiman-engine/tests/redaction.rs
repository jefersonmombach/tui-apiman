//! No report and no event contains a secret (SC-011).

mod support;

use std::sync::{Arc, Mutex};

use apiman_core::i18n::I18nCatalog;
use apiman_engine::event::RunEvent;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::report::RunReport;
use apiman_engine::runner::{CollectionRunner, RunControl};

use support::{Reply, identity, request, runner, scan, write};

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

/// The secrets of an OAuth 2.0 configuration and of its token call (FR-064 to FR-066 of feature
/// 006), and the encoded forms of the client credentials and the user password.
const OAUTH2: [&str; 11] = [
    "client s3cret+1",
    "client%20s3cret%2B1",
    "client+s3cret%2B1",
    "YXBwOmNsaWVudCtzM2NyZXQlMkIx",
    "owner-pw-1",
    "assertion-1",
    "tenant-from-secret",
    "access-tk-1",
    "refresh-tk-1",
    "unknown-tk-2",
    "late-tk-3",
];

async fn run_oauth2(answers: Vec<Reply>, api: Vec<Reply>, placement: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "environments/test.yml",
        "name: test\nvariables:\n  - {name: tenant, value: tenant-from-secret, secret: true}\n",
    );
    write(
        root,
        "opencollection.yml",
        &format!(
            r#"opencollection: 1.0.0
info: {{name: c}}
request:
  auth:
    type: oauth2
    flow: resource_owner_password_credentials
    accessTokenUrl: https://id.example/token
    credentials: {{clientId: app, clientSecret: "client s3cret+1"}}
    resourceOwner: {{username: ana, password: owner-pw-1}}
    tokenConfig: {{placement: {placement}}}
    additionalParameters:
      accessTokenRequest:
        - {{name: client_assertion, value: assertion-1, placement: body}}
        - {{name: realm, value: "{{{{tenant}}}}", placement: query}}
"#
        ),
    );
    let checks = r#"  auth: inherit
runtime:
  assertions:
    - {expression: res.body.echo, operator: eq, value: x}
    - {expression: res.headers.x-api, operator: eq, value: x}
  actions:
    - {type: set-variable, phase: after-response, selector: {expression: res.body.echo, method: jsonq}, variable: {name: echo, scope: runtime}}
"#;
    write(root, "a.yml", &request("a", 1, checks));
    write(root, "b.yml", &request("b", 2, checks));
    let (registry, identity) = identity(answers, api);
    let runner = CollectionRunner::new(registry);
    let events = Arc::new(Mutex::new(String::new()));
    let store = Arc::clone(&events);
    let control = RunControl {
        events: Some(Arc::new(move |event: RunEvent| {
            store.lock().unwrap().push_str(&format!("{event:?}\n"));
        })),
        ..RunControl::default()
    };
    let options = RunOptions {
        environment: Some("test".into()),
        ..RunOptions::default()
    };
    let report = runner
        .run(&scan(root), RunTarget::Collection, &options, &control)
        .await
        .unwrap();
    assert!(identity.count() > 0);
    let catalog = I18nCatalog::english();
    format!(
        "{}\n{}\n{report:?}\n{}",
        report.to_json(&catalog),
        report.to_junit_xml(&catalog),
        events.lock().unwrap()
    )
}

/// The server sends the credentials and the token back.
#[tokio::test]
async fn masks_the_secrets_of_a_token_call() {
    let token = r#"{"access_token":"access-tk-1","refresh_token":"refresh-tk-1"}"#;
    let echo = || Reply::Response {
        status: 200,
        headers: vec![
            ("X-Api".into(), "Bearer access-tk-1".into()),
            ("X-Echo".into(), OAUTH2[..9].join(" ")),
        ],
        body: format!(r#"{{"echo": "{}"}}"#, OAUTH2[..9].join(" ")).into_bytes(),
    };
    for placement in ["{header: X-Api}", "{query: tk}"] {
        let output = run_oauth2(
            vec![support::reply(200, token)],
            vec![
                echo(),
                Reply::Fail("https://api.example/b?tk=access-tk-1".into()),
            ],
            placement,
        )
        .await;
        for secret in &OAUTH2[..9] {
            assert!(
                !output.contains(secret),
                "{placement}: {secret} in {output}"
            );
        }
        assert!(output.contains("X-Echo") && output.contains("[REDACTED]"));
    }
}

/// An error of the identity provider can contain each value, also a token that no one knows.
#[tokio::test]
async fn masks_the_error_of_an_identity_provider() {
    let text = format!(
        "bad \u{1b}[2J {} access_token=unknown-tk-2 {{\\\"refresh_token\\\":\\\"late-tk-3\\\"}}",
        OAUTH2[..7].join(" ")
    );
    let body = format!(r#"{{"error":"invalid_client","error_description":"{text}"}}"#)
        .replace('\u{1b}', "\\u001b");
    let output = run_oauth2(
        vec![support::reply(400, &body)],
        Vec::new(),
        "{header: X-Api}",
    )
    .await;
    assert!(output.contains("invalid_client"), "{output}");
    for secret in OAUTH2 {
        assert!(!output.contains(secret), "{secret} in {output}");
    }
    assert!(!output.contains('\u{1b}'));

    let failure = "https://id.example/token?realm=tenant-from-secret".to_owned();
    let output = run_oauth2(vec![Reply::Fail(failure)], Vec::new(), "{query: tk}").await;
    assert!(output.contains("https://id.example/token"), "{output}");
    assert!(!output.contains("tenant-from-secret"), "{output}");
}
