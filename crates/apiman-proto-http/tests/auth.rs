//! SC-015: the three authentication types reach the server, and the others send nothing.

mod support;

use apiman_proto_http::HttpExecutor;
use support::{Canned, block_on, request, send, start};

/// Sends a request with an authentication section and returns the recorded request.
fn authenticated(auth: &str, extra: &str) -> support::Recorded {
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let text = format!(
            "method: GET\nurl: \"{}\"\n{extra}auth:\n{auth}",
            mock.url("/secure")
        );
        let response = send(&HttpExecutor::new(), &request(&text)).await.unwrap();
        assert_eq!(response.status, 200);
        mock.requests().remove(0)
    })
}

#[test]
fn basic_authentication_sends_the_encoded_pair() {
    let recorded = authenticated("  type: basic\n  username: alice\n  password: s3cret\n", "");
    assert_eq!(
        recorded.header("authorization"),
        Some("Basic YWxpY2U6czNjcmV0")
    );
}

#[test]
fn basic_authentication_treats_missing_fields_as_empty() {
    let recorded = authenticated("  type: basic\n", "");
    assert_eq!(recorded.header("authorization"), Some("Basic Og=="));
}

#[test]
fn bearer_authentication_sends_the_token() {
    let recorded = authenticated("  type: bearer\n  token: tok-123\n", "");
    assert_eq!(recorded.header("authorization"), Some("Bearer tok-123"));
}

#[test]
fn the_authentication_value_replaces_a_caller_header_with_the_same_name() {
    let recorded = authenticated(
        "  type: bearer\n  token: new\n",
        "headers:\n  - name: Authorization\n    value: Basic old\n",
    );
    let values: Vec<&str> = recorded
        .headers
        .iter()
        .filter(|(name, _)| name == "authorization")
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(values, ["Bearer new"]);
}

#[test]
fn an_api_key_defaults_to_a_header() {
    let recorded = authenticated("  type: apikey\n  key: X-Api-Key\n  value: k1\n", "");
    assert_eq!(recorded.header("x-api-key"), Some("k1"));
    assert_eq!(recorded.target, "/secure");
}

#[test]
fn an_api_key_in_the_header_location_is_sent_as_a_header() {
    let recorded = authenticated(
        "  type: apikey\n  key: X-Key\n  value: k2\n  placement: header\n",
        "",
    );
    assert_eq!(recorded.header("x-key"), Some("k2"));
}

#[test]
fn an_api_key_in_the_query_location_is_added_to_the_url() {
    let recorded = authenticated(
        "  type: apikey\n  key: api_key\n  value: k3\n  placement: query\n",
        "",
    );
    assert_eq!(recorded.target, "/secure?api_key=k3");
    assert_eq!(recorded.header("api_key"), None);
}

#[test]
fn an_invalid_placement_sends_no_request() {
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let text = format!(
            "method: GET\nurl: \"{}\"\nauth:\n  type: apikey\n  key: k\n  value: v\n  placement: cookie\n",
            mock.url("/")
        );
        let error = send(&HttpExecutor::new(), &request(&text))
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_field");
        assert!(mock.requests().is_empty());
    });
}

#[test]
fn an_empty_token_sends_no_request() {
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let text = format!(
            "method: GET\nurl: \"{}\"\nauth:\n  type: bearer\n  token: ''\n",
            mock.url("/")
        );
        let error = send(&HttpExecutor::new(), &request(&text))
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.http.auth_field_missing");
        assert!(mock.requests().is_empty());
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn an_unsupported_type_sends_no_request() {
    for auth_type in ["digest", "inherit", "oauth2"] {
        block_on(async {
            let mock = start(|_| Canned::new(200, "ok")).await;
            let text = format!(
                "method: GET\nurl: \"{}\"\nauth:\n  type: {auth_type}\n",
                mock.url("/")
            );
            let error = send(&HttpExecutor::new(), &request(&text))
                .await
                .unwrap_err();
            assert_eq!(error.key(), "error.http.unsupported_auth", "{auth_type}");
            assert_eq!(error.args(), vec![("auth_type", auth_type.to_owned())]);
            assert!(mock.requests().is_empty(), "{auth_type}");
        });
    }
}
