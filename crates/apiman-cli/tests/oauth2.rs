//! Headless runs of OAuth 2.0 collections (feature 006, FR-057 to FR-063).
#![cfg(feature = "http")]

mod support;

use std::time::{Duration, Instant};

use support::mock::{Canned, Pki, Recorded, start, start_proxy, start_tls};
use support::{apiman, collection, identity, inheriting, oauth2_collection, run, text};

const CLIENT: &str = "    flow: client_credentials\n    \
     credentials: {clientId: app, clientSecret: \"{{client_secret}}\"}\n";

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().unwrap()
}

fn token_calls(requests: &[Recorded]) -> usize {
    let calls = requests.iter().filter(|r| r.target.starts_with("/token"));
    calls.count()
}

/// The run gets the token without a prompt, also when the automatic fetch is off.
#[test]
fn one_token_call_serves_all_requests_of_a_run() {
    let runtime = runtime();
    let owner = "    flow: resource_owner_password_credentials\n    \
         credentials: {clientId: app}\n    resourceOwner: {username: ana, password: pw}\n";
    for (flow, grant) in [(CLIENT, "client_credentials"), (owner, "password")] {
        for settings in ["", "    settings: {autoFetchToken: false}\n"] {
            let mock = runtime.block_on(start(identity));
            let directory = collection(&[
                (
                    "opencollection.yml",
                    &oauth2_collection(&mock.url("/token"), &format!("{flow}{settings}")),
                ),
                ("a.yml", &inheriting("A", 1, &mock.url("/a"))),
                ("b.yml", &inheriting("B", 2, &mock.url("/b"))),
                ("f/c.yml", &inheriting("C", 3, &mock.url("/c"))),
            ]);
            let root = support::path_text(directory.path());
            let output = run(&["run", &root, "--var", "client_secret=pw"]);
            assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
            let requests = mock.requests();
            assert_eq!((token_calls(&requests), requests.len()), (1, 4), "{grant}");
            let body = text(&requests[0].body);
            assert!(body.starts_with(&format!("grant_type={grant}")), "{body}");
            for request in &requests[1..] {
                assert_eq!(
                    request.header("authorization"),
                    Some(format!("Bearer {}", support::ACCESS_TOKEN).as_str())
                );
            }
        }
    }
}

#[test]
fn a_token_call_uses_the_certificates_and_the_proxy_of_the_run() {
    let runtime = runtime();
    let pki = Pki::new();
    let mock = runtime.block_on(start_tls(&pki, None, identity));
    let proxy = runtime.block_on(start_proxy(None));
    let base = format!("https://localhost:{}", mock.address.port());
    let directory = collection(&[
        (
            "opencollection.yml",
            &oauth2_collection(&format!("{base}/token"), CLIENT),
        ),
        ("a.yml", &inheriting("A", 1, &format!("{base}/a"))),
    ]);
    pki.write(directory.path());
    let root = support::path_text(directory.path());
    let arguments = ["run", &root, "--var", "client_secret=pw"];

    let output = run(&arguments);
    assert_eq!(output.status.code(), Some(1));
    assert!(mock.requests().is_empty());
    let refused = mock.connections();

    let output = apiman()
        .env("HTTPS_PROXY", format!("http://{}", proxy.address))
        .args(arguments)
        .args(["--cacert", &format!("{root}/server.pem")])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
    assert_eq!(mock.requests().len(), 2);
    let heads = proxy.received();
    // The two requests can share one connection, and each connection goes through the proxy.
    assert_eq!(heads.len(), mock.connections() - refused, "{heads:?}");
    assert!(heads.iter().all(|head| head.starts_with("CONNECT ")));
}

/// A failed token call fails each affected request with the same error, and it is not repeated.
#[test]
fn a_failed_token_call_fails_each_affected_request() {
    let runtime = runtime();
    let answer = |recorded: &Recorded| {
        if recorded.target == "/token" {
            return Canned::new(400, r#"{"error":"invalid_client"}"#);
        }
        identity(recorded)
    };
    let mock = runtime.block_on(start(answer));
    let plain = support::request("C", 3, &mock.url("/c"));
    let directory = collection(&[
        (
            "opencollection.yml",
            &oauth2_collection(&mock.url("/token"), CLIENT),
        ),
        ("a.yml", &inheriting("A", 1, &mock.url("/a"))),
        ("b.yml", &inheriting("B", 2, &mock.url("/b"))),
        ("c.yml", &plain),
    ]);
    let root = support::path_text(directory.path());
    let arguments = [
        "run",
        &root,
        "--var",
        "client_secret=pw",
        "--reporter",
        "json",
    ];
    let output = run(&arguments);
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let steps = report["steps"].as_array().unwrap();
    for step in &steps[..2] {
        let step = step.to_string();
        assert!(step.contains("error.oauth2.provider"), "{step}");
        assert!(step.contains("invalid_client"), "{step}");
    }
    assert!(!steps[2].to_string().contains("error.oauth2"));
    let targets: Vec<String> = mock.requests().into_iter().map(|r| r.target).collect();
    assert_eq!(targets, ["/token", "/c"]);

    let output = apiman()
        .args(arguments)
        .arg("--stop-on-failure")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(mock.requests().len(), 3, "one more token call");
}

/// The run never opens a browser or a port, and it never waits for a user.
#[test]
fn a_request_that_needs_a_sign_in_fails_immediately() {
    let runtime = runtime();
    let mock = runtime.block_on(start(identity));
    let code = format!(
        "    flow: authorization_code\n    authorizationUrl: \"{}\"\n    \
         credentials: {{clientId: app}}\n",
        mock.url("/authorize")
    );
    let directory = collection(&[
        (
            "opencollection.yml",
            &oauth2_collection(&mock.url("/token"), &code),
        ),
        ("a.yml", &inheriting("A", 1, &mock.url("/a"))),
    ]);
    let root = support::path_text(directory.path());
    let started = Instant::now();
    for (locale, word) in [("en", "sign-in"), ("pt-BR", "login"), ("es", "sesión")] {
        let output = run(&["run", &root, "--locale", locale]);
        assert_eq!(output.status.code(), Some(1));
        let shown = text(&output.stdout);
        assert!(shown.contains("authorization_code"), "{shown}");
        assert!(shown.to_lowercase().contains(word), "{locale}: {shown}");
    }
    assert!(started.elapsed() < Duration::from_secs(30));
    assert!(mock.requests().is_empty());
}
