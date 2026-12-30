//! Proxy tests (SC-009). Each test that reads the proxy variables runs in a child process,
//! because the executor reads them when it is created and `set_var` is unsafe.

mod support;

use apiman_core::error::CoreError;
use apiman_proto_http::HttpExecutor;
use support::{
    Canned, Mock, Pki, ProxyMock, Recorded, block_on, is_child, keep_alive, request, run_in_child,
    send, start, start_proxy, start_tls,
};
use tempfile::TempDir;

/// The variable that the parent sets for a child: the base URL of the target.
const TARGET_VAR: &str = "APIMAN_TEST_TARGET";
/// The variable that the parent sets for a child: the CA file of the HTTPS target.
const CA_VAR: &str = "APIMAN_TEST_CA";

fn direct(_: &Recorded) -> Canned {
    Canned::new(200, "direct")
}

fn proxy_url(proxy: &ProxyMock) -> String {
    format!("http://{}", proxy.address)
}

fn env_value(name: &str) -> String {
    std::env::var(name).unwrap()
}

/// Sends one request from a child process. `options` and `headers` are YAML blocks.
fn child_send(url: &str, options: &str, headers: &str) -> Result<u32, CoreError> {
    let text = format!("url: \"{url}\"\n{headers}options:\n{options}");
    let model = request(&text);
    block_on(send(&HttpExecutor::new(), &model)).map(|response| response.status)
}

/// Starts a plain HTTP target that answers directly, on a background runtime.
fn plain_target() -> Mock {
    keep_alive(|| start(direct))
}

/// Starts a recording proxy, optionally with required credentials, on a background runtime.
fn recording_proxy(required: Option<&'static str>) -> ProxyMock {
    keep_alive(move || start_proxy(required))
}

#[test]
fn an_http_target_is_sent_in_absolute_form_to_the_http_proxy() {
    if is_child() {
        let target = env_value(TARGET_VAR);
        let status =
            child_send(&format!("{target}/plain"), "  use_system_proxy: true\n", "").unwrap();
        assert_eq!(status, 200);
        return;
    }
    let proxy = recording_proxy(None);
    let target = plain_target();
    let base = format!("http://127.0.0.1:{}", target.address.port());
    run_in_child(
        "an_http_target_is_sent_in_absolute_form_to_the_http_proxy",
        &[("HTTP_PROXY", &proxy_url(&proxy)), (TARGET_VAR, &base)],
    );
    let heads = proxy.received();
    assert_eq!(heads.len(), 1);
    assert!(
        heads[0].starts_with(&format!("GET {base}/plain HTTP/1.1\r\n")),
        "{}",
        heads[0]
    );
    assert!(
        target.requests().is_empty(),
        "the proxy answered for the target"
    );
}

#[test]
fn an_https_target_is_tunnelled_and_never_sees_proxy_authorization() {
    if is_child() {
        let target = env_value(TARGET_VAR);
        let ca = env_value(CA_VAR);
        let options = format!(
            "  use_system_proxy: true\n  use_default_trust_store: false\n  ca_path: {ca}\n"
        );
        let headers = "headers:\n  - name: Proxy-Authorization\n    value: caller-value\n";
        let status = child_send(&format!("{target}/secure"), &options, headers).unwrap();
        assert_eq!(status, 200);
        return;
    }
    let dir = TempDir::new().unwrap();
    let pki = Pki::new();
    pki.write(dir.path());
    let target = keep_alive(move || async move {
        start_tls(&pki, None, |_: &Recorded| Canned::new(200, "secure")).await
    });
    let proxy = recording_proxy(None);
    let base = format!("https://localhost:{}", target.address.port());
    run_in_child(
        "an_https_target_is_tunnelled_and_never_sees_proxy_authorization",
        &[
            ("HTTPS_PROXY", &proxy_url(&proxy)),
            (TARGET_VAR, &base),
            (CA_VAR, dir.path().join("server.pem").to_str().unwrap()),
        ],
    );
    let heads = proxy.received();
    assert!(heads[0].starts_with(&format!(
        "CONNECT localhost:{} HTTP/1.1\r\n",
        target.address.port()
    )));
    let received = target.requests();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].target, "/secure");
    assert_eq!(received[0].header("proxy-authorization"), None);
}

#[test]
fn all_proxy_and_lowercase_names_are_read() {
    if is_child() {
        let target = env_value(TARGET_VAR);
        let status =
            child_send(&format!("{target}/plain"), "  use_system_proxy: true\n", "").unwrap();
        assert_eq!(status, 200);
        return;
    }
    let proxy = recording_proxy(None);
    let target = plain_target();
    let base = format!("http://127.0.0.1:{}", target.address.port());
    run_in_child(
        "all_proxy_and_lowercase_names_are_read",
        &[("all_proxy", &proxy_url(&proxy)), (TARGET_VAR, &base)],
    );
    assert_eq!(proxy.received().len(), 1);
    assert!(target.requests().is_empty());
}

#[test]
fn no_proxy_sends_the_request_directly() {
    if is_child() {
        let target = env_value(TARGET_VAR);
        let status =
            child_send(&format!("{target}/plain"), "  use_system_proxy: true\n", "").unwrap();
        assert_eq!(status, 200);
        return;
    }
    let proxy = recording_proxy(None);
    let target = plain_target();
    let base = format!("http://127.0.0.1:{}", target.address.port());
    run_in_child(
        "no_proxy_sends_the_request_directly",
        &[
            ("HTTP_PROXY", &proxy_url(&proxy)),
            ("NO_PROXY", "127.0.0.1"),
            (TARGET_VAR, &base),
        ],
    );
    assert!(proxy.received().is_empty());
    assert_eq!(target.requests().len(), 1);
}

#[test]
fn proxy_use_off_sends_the_request_directly() {
    if is_child() {
        let target = env_value(TARGET_VAR);
        // The option is off, so the proxy variable has no effect.
        let status = child_send(
            &format!("{target}/plain"),
            "  use_system_proxy: false\n",
            "",
        )
        .unwrap();
        assert_eq!(status, 200);
        return;
    }
    let proxy = recording_proxy(None);
    let target = plain_target();
    let base = format!("http://127.0.0.1:{}", target.address.port());
    run_in_child(
        "proxy_use_off_sends_the_request_directly",
        &[("HTTP_PROXY", &proxy_url(&proxy)), (TARGET_VAR, &base)],
    );
    assert!(proxy.received().is_empty());
    assert_eq!(target.requests().len(), 1);
}

#[test]
fn proxy_credentials_are_sent_only_to_the_proxy() {
    // user:pass in Base64 is dXNlcjpwYXNz.
    if is_child() {
        let target = env_value(TARGET_VAR);
        let headers = "headers:\n  - name: Proxy-Authorization\n    value: caller-value\n";
        let status = child_send(
            &format!("{target}/plain"),
            "  use_system_proxy: true\n",
            headers,
        )
        .unwrap();
        assert_eq!(status, 200);
        return;
    }
    let proxy = recording_proxy(Some("Basic dXNlcjpwYXNz"));
    let target = plain_target();
    let base = format!("http://127.0.0.1:{}", target.address.port());
    let proxy_with_user = format!("http://user:pass@127.0.0.1:{}", proxy.address.port());
    run_in_child(
        "proxy_credentials_are_sent_only_to_the_proxy",
        &[("HTTP_PROXY", &proxy_with_user), (TARGET_VAR, &base)],
    );
    let heads = proxy.received();
    assert_eq!(heads.len(), 1);
    // hyper writes header names in lowercase.
    assert!(heads[0].contains("proxy-authorization: Basic dXNlcjpwYXNz\r\n"));
    assert!(
        !heads[0].contains("caller-value"),
        "the caller header is removed"
    );
    assert!(target.requests().is_empty());
}

/// Runs a request whose proxy variable is invalid, unsupported, or not allowed. The request
/// must fail with `expected` and must open no connection, neither to the proxy nor to the target.
fn proxy_error_case(test: &str, variable: &str, value: &str, expected: &str) {
    if is_child() {
        let target = env_value(TARGET_VAR);
        let error = child_send(&format!("{target}/plain"), "  use_system_proxy: true\n", "")
            .expect_err("the request must fail");
        assert_eq!(error.key(), expected);
        assert!(
            !format!("{error:?}").contains("s3cret"),
            "an error text must not contain a password"
        );
        return;
    }
    let proxy = recording_proxy(None);
    let target = plain_target();
    let base = format!("http://127.0.0.1:{}", target.address.port());
    run_in_child(test, &[(variable, value), (TARGET_VAR, &base)]);
    assert!(proxy.received().is_empty(), "no connection to the proxy");
    assert_eq!(target.connections(), 0, "no direct connection");
}

#[test]
fn an_invalid_proxy_variable_is_an_error_without_a_direct_connection() {
    proxy_error_case(
        "an_invalid_proxy_variable_is_an_error_without_a_direct_connection",
        "HTTP_PROXY",
        "http://[::1",
        "error.http.proxy_config",
    );
}

#[test]
fn a_socks_proxy_is_an_error_and_its_password_is_not_shown() {
    proxy_error_case(
        "a_socks_proxy_is_an_error_and_its_password_is_not_shown",
        "ALL_PROXY",
        "socks5://user:s3cret-pw@127.0.0.1:1080",
        "error.http.unsupported_proxy",
    );
}

#[test]
fn an_https_proxy_is_an_error() {
    proxy_error_case(
        "an_https_proxy_is_an_error",
        "HTTPS_PROXY",
        "https://127.0.0.1:8443",
        "error.http.unsupported_proxy",
    );
}
