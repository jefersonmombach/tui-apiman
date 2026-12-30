//! Network flags: trust, client certificates, the proxy, and cookies (SC-009, SC-013).

#![cfg(feature = "http")]

mod support;

use std::path::Path;

use support::mock::{Canned, Mock, Pki, Recorded, start, start_proxy, start_tls};
use support::{COLLECTION, apiman, collection, request, run, text};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().unwrap()
}

fn secure(_: &Recorded) -> Canned {
    Canned::new(200, "secure")
}

/// A collection with one request to the TLS server, and the PKI files written next to it.
fn tls_collection(mock: &Mock, pki: &Pki) -> tempfile::TempDir {
    let url = format!("https://localhost:{}/secure", mock.address.port());
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("Secure", 1, &url)),
    ]);
    pki.write(directory.path());
    pki.write_server_key(directory.path());
    directory
}

fn path_of(directory: &Path) -> String {
    directory.display().to_string()
}

#[test]
fn an_untrusted_server_fails_until_a_ca_file_or_insecure_is_given() {
    let runtime = runtime();
    let pki = Pki::new();
    let mock = runtime.block_on(start_tls(&pki, None, secure));
    let directory = tls_collection(&mock, &pki);
    let directory = path_of(directory.path());

    let plain = run(&["run", &directory]);
    assert_eq!(plain.status.code(), Some(1));
    assert!(
        text(&plain.stdout).contains("ERROR"),
        "{}",
        text(&plain.stdout)
    );
    assert!(mock.requests().is_empty());

    let trusted = run(&[
        "run",
        &directory,
        "--cacert",
        &format!("{directory}/server.pem"),
    ]);
    assert_eq!(trusted.status.code(), Some(0), "{}", text(&trusted.stderr));

    let insecure = run(&["run", &directory, "--insecure"]);
    assert_eq!(insecure.status.code(), Some(0));
    assert!(
        text(&insecure.stderr).contains("warning:"),
        "{}",
        text(&insecure.stderr)
    );

    let quiet = run(&["run", &directory, "--insecure", "--quiet"]);
    assert!(
        text(&quiet.stderr).contains("warning:"),
        "the warning stays with --quiet"
    );
}

#[test]
fn the_default_store_can_be_ignored_for_a_ca_file_only() {
    let runtime = runtime();
    let pki = Pki::new();
    let mock = runtime.block_on(start_tls(&pki, None, secure));
    let directory = tls_collection(&mock, &pki);
    let directory = path_of(directory.path());
    let ca = format!("{directory}/server.pem");

    let missing_ca = run(&["run", &directory, "--ignore-default-trust-store"]);
    assert_eq!(missing_ca.status.code(), Some(2));

    // The test CA is in the default store through SSL_CERT_FILE.
    let system = apiman()
        .env("SSL_CERT_FILE", &ca)
        .args(["run", &directory])
        .output()
        .unwrap();
    assert_eq!(system.status.code(), Some(0), "{}", text(&system.stderr));

    let other = directory.clone() + "/client.pem";
    let ignored = apiman()
        .env("SSL_CERT_FILE", &ca)
        .args([
            "run",
            &directory,
            "--ignore-default-trust-store",
            "--cacert",
            &other,
        ])
        .output()
        .unwrap();
    assert_eq!(ignored.status.code(), Some(1));
}

#[test]
fn client_certificate_flags_authenticate_and_missing_files_stop_the_run() {
    let runtime = runtime();
    let pki = Pki::new();
    let mock = runtime.block_on(start_tls(&pki, Some(vec![pki.client_root()]), secure));
    let directory = tls_collection(&mock, &pki);
    let directory = path_of(directory.path());
    let cert = format!("{directory}/client.pem");
    let key = format!("{directory}/client.key");
    let ca = format!("{directory}/server.pem");

    let ok = run(&[
        "run",
        &directory,
        "--cacert",
        &ca,
        "--client-cert",
        &cert,
        "--client-key",
        &key,
    ]);
    assert_eq!(ok.status.code(), Some(0), "{}", text(&ok.stderr));

    let before = mock.requests().len();
    let missing = run(&[
        "run",
        &directory,
        "--cacert",
        &ca,
        "--client-cert",
        &format!("{directory}/none.pem"),
        "--client-key",
        &key,
    ]);
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(
        mock.requests().len(),
        before,
        "no request for a missing file"
    );
}

#[test]
fn the_proxy_is_used_until_no_proxy_is_given() {
    let runtime = runtime();
    let proxy = runtime.block_on(start_proxy(None));
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        (
            "a.yml",
            &request("Via proxy", 1, "http://example.test/proxied"),
        ),
    ]);
    let directory = path_of(directory.path());
    let proxy_url = format!("http://127.0.0.1:{}", proxy.address.port());
    let through = apiman()
        .env("HTTP_PROXY", &proxy_url)
        .args(["run", &directory])
        .output()
        .unwrap();
    assert_eq!(through.status.code(), Some(0), "{}", text(&through.stderr));
    assert!(!proxy.received().is_empty());

    let before = proxy.received().len();
    let bypass = apiman()
        .env("HTTP_PROXY", &proxy_url)
        .args(["run", &directory, "--no-proxy"])
        .output()
        .unwrap();
    assert_eq!(
        bypass.status.code(),
        Some(1),
        "example.test does not resolve without the proxy"
    );
    assert_eq!(proxy.received().len(), before);
}

#[test]
fn disable_cookies_stops_the_cookie_jar() {
    let runtime = runtime();
    let mock = runtime.block_on(start(|_: &Recorded| Canned {
        status: 200,
        headers: vec![("Set-Cookie".into(), "sid=1; Path=/".into())],
        body: b"ok".to_vec(),
    }));
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("First", 1, &mock.url("/first"))),
        ("b.yml", &request("Second", 2, &mock.url("/second"))),
    ]);
    let directory = path_of(directory.path());
    let output = run(&["run", &directory]);
    assert_eq!(output.status.code(), Some(0));
    assert!(mock.requests()[1].header("cookie").is_some());

    let before = mock.requests().len();
    let output = run(&["run", &directory, "--disable-cookies"]);
    assert_eq!(output.status.code(), Some(0));
    let second = &mock.requests()[before + 1];
    assert!(second.header("cookie").is_none());
}
