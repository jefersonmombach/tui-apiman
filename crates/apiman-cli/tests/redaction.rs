//! Redaction in the reports and on the terminal: secrets, sensitive headers, and the header
//! option (SC-013).
#![cfg(feature = "http")]

mod support;

use support::mock::{Canned, Recorded, start};
use support::{COLLECTION, apiman, collection, request, text};

const TOKEN: &str = "tok-7f3a9c2e";
const COOKIE_VALUE: &str = "sid-4b1d0e9a";
const PLAIN_VALUE: &str = "visible-9c2";

/// A server that answers with a cookie and a plain header.
fn server(runtime: &tokio::runtime::Runtime) -> support::mock::Mock {
    runtime.block_on(start(|_: &Recorded| Canned {
        status: 200,
        headers: vec![
            ("Set-Cookie".into(), format!("sid={COOKIE_VALUE}; Path=/")),
            ("X-Plain".into(), PLAIN_VALUE.into()),
        ],
        body: b"ok".to_vec(),
    }))
}

fn path_of(directory: &tempfile::TempDir) -> String {
    directory.path().display().to_string()
}

#[test]
fn a_secret_value_is_absent_from_every_reporter_and_stream() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = server(&runtime);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        (
            "a.yml",
            &request("A", 1, &mock.url("/{{APIMAN_CLI_TEST_TOKEN}}")),
        ),
        (
            "environments/ci.yml",
            "name: ci\nvariables:\n  - {name: APIMAN_CLI_TEST_TOKEN, secret: true}\n",
        ),
    ]);
    let root = path_of(&directory);
    for reporter in ["text", "json", "junit"] {
        let output = apiman()
            .env("APIMAN_CLI_TEST_TOKEN", TOKEN)
            .args([
                "run",
                &root,
                "--env",
                "ci",
                "--allow-env",
                "APIMAN_CLI_TEST_TOKEN",
                "--reporter",
                reporter,
            ])
            .output()
            .unwrap();
        let all = format!("{}{}", text(&output.stdout), text(&output.stderr));
        assert!(!all.contains(TOKEN), "{reporter} leaked the secret: {all}");
    }
    // The request really carried the secret, so the test is not vacuous.
    assert!(mock.requests().iter().any(|r| r.target.contains(TOKEN)));
}

#[test]
fn a_sensitive_header_value_is_masked_in_an_assertion() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = server(&runtime);
    let assertion = "    assertions:\n      - {expression: res.headers.set-cookie, operator: eq, value: \"nope\"}\n";
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        (
            "a.yml",
            &format!(
                "{}runtime:\n{assertion}",
                request("A", 1, &mock.url("/cookie"))
            ),
        ),
    ]);
    let output = apiman()
        .args(["run", &path_of(&directory), "--reporter", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "the assertion fails");
    let report = text(&output.stdout);
    assert!(!report.contains(COOKIE_VALUE), "{report}");
    assert!(
        report.contains("res.headers.set-cookie"),
        "the expression stays: {report}"
    );
}

#[test]
fn the_header_option_removes_the_header_values_from_the_json_report() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = server(&runtime);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/plain"))),
    ]);
    let root = path_of(&directory);
    let shown = apiman()
        .args(["run", &root, "--reporter", "json"])
        .output()
        .unwrap();
    assert!(text(&shown.stdout).contains(PLAIN_VALUE));

    let hidden = apiman()
        .args([
            "run",
            &root,
            "--reporter",
            "json",
            "--reporter-skip-all-headers",
        ])
        .output()
        .unwrap();
    let report = text(&hidden.stdout);
    assert!(!report.contains(PLAIN_VALUE), "{report}");
    assert!(!report.contains(COOKIE_VALUE), "{report}");
}

/// The server sends the credentials of the request back, as an echo service does (FR-118).
#[test]
fn the_credentials_of_a_request_are_masked_in_the_response_values() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = runtime.block_on(start(|recorded: &Recorded| {
        let sent = recorded.header("authorization").unwrap_or_default();
        Canned {
            status: 200,
            headers: vec![("X-Echo".into(), sent.to_owned())],
            body: format!(r#"{{"sent": "{sent}", "plain": "{PLAIN_VALUE}"}}"#).into_bytes(),
        }
    }));
    // The base64 text is `ana:pw-5d2c`.
    for (auth, secret) in [
        ("{type: bearer, token: tok-literal-1}", "tok-literal-1"),
        (
            "{type: basic, username: ana, password: pw-5d2c}",
            "YW5hOnB3LTVkMmM=",
        ),
    ] {
        let directory = collection(&[
            ("opencollection.yml", COLLECTION),
            (
                "a.yml",
                &format!(
                    "{}  auth: {auth}\nruntime:\n  assertions:\n    - {{expression: res.body.sent, operator: eq, value: x}}\n    - {{expression: res.body.plain, operator: eq, value: x}}\n",
                    request("A", 1, &mock.url("/echo"))
                ),
            ),
        ]);
        for reporter in ["text", "json", "junit"] {
            let output = apiman()
                .args(["run", &path_of(&directory), "--reporter", reporter])
                .output()
                .unwrap();
            let all = format!("{}{}", text(&output.stdout), text(&output.stderr));
            assert!(!all.contains(secret), "{reporter}: {all}");
            // The JUnit report has no actual values.
            if reporter != "junit" {
                assert!(all.contains("[REDACTED]"), "{reporter}: {all}");
                assert!(all.contains(PLAIN_VALUE), "{reporter}: {all}");
            }
        }
        assert!(mock.requests().iter().any(|request| {
            request
                .header("authorization")
                .is_some_and(|value| value.contains(secret))
        }));
    }
}
