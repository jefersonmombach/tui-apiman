//! Redaction tests (SC-011). Each reachable error gets a request that carries secret values
//! in the query, the headers, the URL credentials, and the authentication section. No part of
//! the error may show one of them: the key, the arguments, `Debug`, or the English message.

mod support;

use std::time::Duration;

use apiman_core::error::CoreError;
use apiman_core::i18n::I18nCatalog;
use apiman_proto_http::HttpExecutor;
use support::{Canned, Recorded, block_on, request, send, start, start_raw};

/// Every secret value that the test requests carry.
const SECRETS: &[&str] = &[
    "s3cret-user-pass",
    "s3cret-query",
    "s3cret-header-name",
    "s3cret-header-value",
    "s3cret-token",
    "s3cret-location",
    "s3cret-auth",
    "s3cret-timeout",
];

/// The text that an error shows: its key, arguments, `Debug` output, and English message.
fn visible_text(error: &CoreError) -> String {
    let arguments: Vec<(String, String)> = error
        .args()
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    let refs: Vec<(&str, &str)> = arguments
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let message = I18nCatalog::english().format(error.key(), &refs);
    format!("{} {:?} {:?} {}", error.key(), arguments, error, message)
}

/// Asserts that the error shows no secret value.
fn assert_hidden(error: &CoreError, case: &str) {
    let text = visible_text(error);
    for secret in SECRETS {
        assert!(!text.contains(secret), "{case}: {secret} shown in {text}");
    }
}

/// Sends the request and returns its error. The request must fail.
async fn failure(text: &str) -> CoreError {
    send(&HttpExecutor::new(), &request(text))
        .await
        .expect_err("the request must fail")
}

#[test]
fn url_credentials_are_refused_without_showing_them() {
    block_on(async {
        let text = "url: \"http://user:s3cret-user-pass@127.0.0.1:9/\"\n";
        let error = failure(text).await;
        assert_eq!(error.key(), "error.http.url_credentials");
        assert_hidden(&error, "url credentials");
    });
}

#[test]
fn a_connect_failure_hides_the_query() {
    block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed = listener.local_addr().unwrap().port();
        drop(listener);
        let text = format!("url: \"http://127.0.0.1:{closed}/?token=s3cret-query\"\n");
        let error = failure(&text).await;
        assert_eq!(error.key(), "error.http.connect");
        assert_hidden(&error, "connect with query");
    });
}

#[test]
fn an_invalid_url_hides_the_query() {
    block_on(async {
        let error = failure("url: \"http://[::1/?token=s3cret-query\"\n").await;
        assert_hidden(&error, "invalid url");
    });
}

#[test]
fn an_invalid_header_name_hides_the_name_and_value() {
    block_on(async {
        let text = "url: \"http://127.0.0.1:9/\"\nheaders:\n  - name: \"bad s3cret-header-name\"\n    value: s3cret-header-value\n";
        let error = failure(text).await;
        assert_eq!(error.key(), "error.http.invalid_header_name");
        assert_hidden(&error, "invalid header name");
    });
}

#[test]
fn an_invalid_header_value_hides_the_value() {
    block_on(async {
        let text = "url: \"http://127.0.0.1:9/\"\nauth:\n  type: bearer\n  token: \"s3cret-token\\nmore\"\n";
        let error = failure(text).await;
        assert_eq!(error.key(), "error.http.invalid_header_value");
        assert_hidden(&error, "invalid header value");
    });
}

#[test]
fn an_invalid_redirect_hides_the_location() {
    block_on(async {
        let mock = start(|_: &Recorded| Canned {
            status: 302,
            headers: vec![(
                "Location".to_owned(),
                "http://[::1/?k=s3cret-location".to_owned(),
            )],
            body: Vec::new(),
        })
        .await;
        let text = format!("url: \"{}/?token=s3cret-query\"\n", mock.url("/start"));
        let error = failure(&text).await;
        assert_eq!(error.key(), "error.http.invalid_redirect");
        assert_hidden(&error, "invalid location");
    });
}

#[test]
fn an_unsupported_redirect_scheme_hides_the_location() {
    block_on(async {
        let mock = start(|_: &Recorded| Canned {
            status: 302,
            headers: vec![(
                "Location".to_owned(),
                "ftp://127.0.0.1/file?k=s3cret-location".to_owned(),
            )],
            body: Vec::new(),
        })
        .await;
        let error = failure(&format!("url: \"{}\"\n", mock.url("/start"))).await;
        assert_eq!(error.key(), "error.http.invalid_scheme");
        assert_hidden(&error, "unsupported scheme");
    });
}

#[test]
fn a_redirect_limit_hides_the_query() {
    block_on(async {
        let mock = start(|_: &Recorded| Canned {
            status: 302,
            headers: vec![("Location".to_owned(), "/again".to_owned())],
            body: Vec::new(),
        })
        .await;
        let text = format!(
            "url: \"{}?token=s3cret-query\"\noptions:\n  max_redirects: 1\n",
            mock.url("/start")
        );
        let error = failure(&text).await;
        assert_eq!(error.key(), "error.http.redirect_limit");
        assert_hidden(&error, "redirect limit");
    });
}

#[test]
fn a_timeout_hides_the_query_and_the_authorization() {
    block_on(async {
        let mock = start_raw(|stream| async move {
            // The response never comes, so the deadline ends the request. The stream stays open.
            let _open = stream;
            tokio::time::sleep(Duration::from_secs(3600)).await;
        })
        .await;
        let text = format!(
            "url: \"{}?token=s3cret-timeout\"\nheaders:\n  - name: Authorization\n    value: Basic s3cret-auth\noptions:\n  timeout_ms: 50\n",
            mock.url("/slow")
        );
        let error = failure(&text).await;
        assert_eq!(error.key(), "error.http.timeout");
        assert_hidden(&error, "timeout");
    });
}

#[test]
fn a_transport_failure_hides_the_query() {
    block_on(async {
        let mock = start_raw(|stream| async move {
            // The server closes the connection before it answers.
            drop(stream);
        })
        .await;
        let error = failure(&format!(
            "url: \"{}?token=s3cret-query\"\n",
            mock.url("/closed")
        ))
        .await;
        assert_eq!(error.key(), "error.http.transport");
        assert_hidden(&error, "transport");
    });
}

/// Runs a collection with a Client Credentials configuration, and returns all its output.
async fn run_oauth2(url: &str, token_url: &str, placement: &str) -> (Option<&'static str>, String) {
    use apiman_core::collection::{Collection, PathAccess};
    use apiman_engine::options::{RunOptions, RunTarget};
    use apiman_engine::registry::ExecutorRegistry;
    use apiman_engine::runner::{CollectionRunner, RunControl};
    use std::sync::Arc;

    let directory = tempfile::tempdir().unwrap();
    let text = format!(
        "info: {{name: a, type: http}}\nhttp:\n  url: \"{url}\"\n  auth:\n    type: oauth2\n    \
         flow: client_credentials\n    accessTokenUrl: \"{token_url}\"\n    \
         credentials: {{clientId: app, clientSecret: s3cret-client}}\n    \
         tokenConfig: {{placement: {placement}}}\n"
    );
    std::fs::write(directory.path().join("a.yml"), text).unwrap();
    let mut registry = ExecutorRegistry::new();
    registry.register(Arc::new(HttpExecutor::new())).unwrap();
    let options = RunOptions {
        use_system_proxy: false,
        ..RunOptions::default()
    };
    let report = CollectionRunner::new(Arc::new(registry))
        .run(
            &Collection::scan(directory.path(), &PathAccess::default()).unwrap(),
            RunTarget::Collection,
            &options,
            &RunControl::default(),
        )
        .await
        .unwrap();
    let key = report.steps[0].error.as_ref().map(|error| error.key);
    let catalog = I18nCatalog::english();
    let output = format!("{report:?}\n{}", report.to_json(&catalog));
    (key, output)
}

/// The identity provider sends the credentials back, and a token that the engine never read.
#[test]
fn an_identity_provider_error_hides_the_credentials() {
    block_on(async {
        let mock = start(|recorded: &Recorded| {
            let sent = recorded.header("authorization").unwrap_or_default();
            let body = format!(
                r#"{{"error":"invalid_client","error_description":"{sent} s3cret-client access_token=s3cret-unknown"}}"#
            );
            Canned::new(401, body)
        })
        .await;
        let url = mock.url("/token");
        let (key, output) = run_oauth2(&mock.url("/api"), &url, "{header: Authorization}").await;
        assert_eq!(key, Some("error.oauth2.provider"));
        assert!(output.contains("invalid_client"), "{output}");
        // The base64 text is `app:s3cret-client`.
        for secret in ["s3cret", "YXBwOnMzY3JldC1jbGllbnQ="] {
            assert!(!output.contains(secret), "{secret} in {output}");
        }
        assert_eq!(mock.requests().len(), 1);
    });
}

/// The error of a request shows its address, and the address contains the token.
#[test]
fn an_error_with_an_address_hides_a_query_token() {
    block_on(async {
        let mock =
            start(|_: &Recorded| Canned::new(200, r#"{"access_token":"s3cret-access"}"#)).await;
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = closed.local_addr().unwrap();
        drop(closed);
        let url = format!("http://{address}/api");
        let (key, output) = run_oauth2(&url, &mock.url("/token"), "{query: tk}").await;
        assert_eq!(key, Some("error.http.connect"));
        assert!(!output.contains("s3cret"), "{output}");
    });
}
