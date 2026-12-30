//! HTTPS tests: trust rules, client certificates, and the TLS connection pool (SC-008).

mod support;

use std::fs;
use std::path::Path;

use apiman_proto_http::HttpExecutor;
use support::{
    Canned, Mock, Pki, Recorded, block_on, is_child, request, run_in_child, send,
    send_in_collection, start, start_tls, start_tls_from_dir, start_tls_ipv6,
};
use tempfile::TempDir;

fn secure(_: &Recorded) -> Canned {
    Canned::new(200, "secure")
}

/// A collection directory with the test certificates, and the certificates themselves.
fn fixture() -> (TempDir, Pki) {
    let dir = TempDir::new().unwrap();
    let pki = Pki::new();
    pki.write(dir.path());
    pki.write_server_key(dir.path());
    (dir, pki)
}

/// Sends one request to `mock` and returns the status, or the error key. `options` is YAML
/// lines indented by two spaces, under the `options` key.
async fn outcome(
    executor: &HttpExecutor,
    mock: &Mock,
    options: &str,
    root: &Path,
) -> Result<u32, String> {
    let text = format!(
        "url: \"https://localhost:{}/secure\"\noptions:\n{options}",
        mock.address.port()
    );
    let model = request(&text);
    send_in_collection(executor, &model, root)
        .await
        .map(|response| response.status)
        .map_err(|error| error.key().to_owned())
}

const TRUST_OFF: &str = "  use_default_trust_store: false\n";

#[test]
fn the_default_rejects_a_server_without_a_trust_root() {
    block_on(async {
        let (dir, _pki) = fixture();
        let mock = start_tls(&_pki, None, secure).await;
        let executor = HttpExecutor::new();
        let result = outcome(&executor, &mock, TRUST_OFF, dir.path()).await;
        assert_eq!(result, Err("error.http.no_trust_store".to_owned()));
        assert_eq!(mock.connections(), 0, "no connection without a trust root");
    });
}

#[test]
fn a_custom_ca_is_trusted() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, None, secure).await;
        let executor = HttpExecutor::new();
        let options = format!("{TRUST_OFF}  ca_path: server.pem\n");
        assert_eq!(
            outcome(&executor, &mock, &options, dir.path()).await,
            Ok(200)
        );
    });
}

#[test]
fn the_insecure_toggle_accepts_any_certificate() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, None, secure).await;
        let executor = HttpExecutor::new();
        let options = format!("{TRUST_OFF}  allow_insecure_tls: true\n");
        assert_eq!(
            outcome(&executor, &mock, &options, dir.path()).await,
            Ok(200)
        );
    });
}

#[test]
fn a_missing_ca_file_is_an_error_with_or_without_the_insecure_toggle() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, None, secure).await;
        let executor = HttpExecutor::new();
        for insecure in ["false", "true"] {
            let options =
                format!("{TRUST_OFF}  ca_path: missing.pem\n  allow_insecure_tls: {insecure}\n");
            assert_eq!(
                outcome(&executor, &mock, &options, dir.path()).await,
                Err("error.http.ca_file".to_owned()),
                "insecure {insecure}"
            );
        }
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn an_invalid_ca_file_is_an_error_with_or_without_the_insecure_toggle() {
    block_on(async {
        let (dir, pki) = fixture();
        fs::write(dir.path().join("bad.pem"), "this is not a certificate\n").unwrap();
        let mock = start_tls(&pki, None, secure).await;
        let executor = HttpExecutor::new();
        for insecure in ["false", "true"] {
            let options =
                format!("{TRUST_OFF}  ca_path: bad.pem\n  allow_insecure_tls: {insecure}\n");
            assert_eq!(
                outcome(&executor, &mock, &options, dir.path()).await,
                Err("error.http.ca_file".to_owned()),
                "insecure {insecure}"
            );
        }
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn no_trust_store_is_an_error_unless_the_insecure_toggle_is_on() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, None, secure).await;
        let executor = HttpExecutor::new();
        assert_eq!(
            outcome(&executor, &mock, TRUST_OFF, dir.path()).await,
            Err("error.http.no_trust_store".to_owned())
        );
        let insecure = format!("{TRUST_OFF}  allow_insecure_tls: true\n");
        assert_eq!(
            outcome(&executor, &mock, &insecure, dir.path()).await,
            Ok(200)
        );
    });
}

#[test]
fn an_invalid_ca_file_has_no_effect_on_an_http_target() {
    block_on(async {
        let (dir, _) = fixture();
        fs::write(dir.path().join("bad.pem"), "not a certificate\n").unwrap();
        let mock = start(|_| Canned::new(200, "plain")).await;
        let executor = HttpExecutor::new();
        let text = format!(
            "url: \"http://127.0.0.1:{}/plain\"\noptions:\n  ca_path: bad.pem\n",
            mock.address.port()
        );
        let model = request(&text);
        let status = send_in_collection(&executor, &model, dir.path())
            .await
            .unwrap()
            .status;
        assert_eq!(status, 200);
    });
}

#[test]
fn custom_ca_only_with_the_system_store_in_a_child_process() {
    // SSL_CERT_FILE is read by the operating system store at its first use. The child process
    // starts with the server certificate in that file, so the default store trusts it.
    if !is_child() {
        let (dir, _) = fixture();
        let cert = dir.path().join("server.pem");
        run_in_child(
            "custom_ca_only_with_the_system_store_in_a_child_process",
            &[
                ("SSL_CERT_FILE", cert.to_str().unwrap()),
                ("APIMAN_TEST_DIR", dir.path().to_str().unwrap()),
            ],
        );
        return;
    }
    let dir = std::path::PathBuf::from(std::env::var("APIMAN_TEST_DIR").unwrap());
    block_on(async {
        let mock = start_tls_from_dir(&dir, secure).await;
        let text = format!(
            "url: \"https://localhost:{}/secure\"\n",
            mock.address.port()
        );
        let model = request(&text);
        let executor = HttpExecutor::new();
        let status = send(&executor, &model).await.unwrap().status;
        assert_eq!(status, 200);
    });
}

fn client_pem(domain: &str) -> String {
    format!(
        "  client_certificates:\n    - domain: {domain}\n      certificate: client.pem\n      private_key: client.key\n"
    )
}

#[test]
fn mtls_succeeds_with_a_certificate_for_the_host() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: server.pem\n{}",
            client_pem("localhost")
        );
        assert_eq!(
            outcome(&executor, &mock, &options, dir.path()).await,
            Ok(200)
        );
    });
}

#[test]
fn mtls_without_a_certificate_for_the_host_never_reaches_the_server() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: server.pem\n{}",
            client_pem("other.test")
        );
        assert!(
            outcome(&executor, &mock, &options, dir.path())
                .await
                .is_err()
        );
        assert!(mock.requests().is_empty());
    });
}

#[test]
fn a_wildcard_domain_matches_one_label_only() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: server.pem\n{}",
            client_pem("\"*.example.test\"")
        );
        assert!(
            outcome(&executor, &mock, &options, dir.path())
                .await
                .is_err()
        );
        assert!(mock.requests().is_empty());
    });
}

#[test]
fn the_first_matching_certificate_is_the_one_sent() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: server.pem\n  client_certificates:\n    - domain: other.test\n      pkcs12: missing.p12\n    - domain: localhost\n      certificate: client.pem\n      private_key: client.key\n"
        );
        assert_eq!(
            outcome(&executor, &mock, &options, dir.path()).await,
            Ok(200)
        );
    });
}

#[test]
fn a_pkcs12_file_is_refused_for_the_matching_host_without_a_connection() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: server.pem\n  client_certificates:\n    - domain: localhost\n      pkcs12: client.p12\n"
        );
        assert_eq!(
            outcome(&executor, &mock, &options, dir.path()).await,
            Err("error.http.pkcs12".to_owned())
        );
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn a_pkcs12_file_for_another_host_has_no_effect() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: server.pem\n  client_certificates:\n    - domain: other.test\n      pkcs12: client.p12\n      passphrase: secret\n    - domain: localhost\n      certificate: client.pem\n      private_key: client.key\n"
        );
        assert_eq!(
            outcome(&executor, &mock, &options, dir.path()).await,
            Ok(200)
        );
    });
}

#[test]
fn an_encrypted_key_is_refused_without_a_connection() {
    block_on(async {
        let (dir, pki) = fixture();
        fs::write(
            dir.path().join("encrypted.key"),
            "-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n",
        )
        .unwrap();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: server.pem\n  client_certificates:\n    - domain: localhost\n      certificate: client.pem\n      private_key: encrypted.key\n      passphrase: secret\n"
        );
        assert_eq!(
            outcome(&executor, &mock, &options, dir.path()).await,
            Err("error.http.encrypted_key".to_owned())
        );
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn a_certificate_outside_the_collection_is_refused() {
    block_on(async {
        let (dir, pki) = fixture();
        let collection = dir.path().join("collection");
        fs::create_dir(&collection).unwrap();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let outside = dir.path().join("client.pem");
        let options = format!(
            "{TRUST_OFF}  ca_path: {}\n  client_certificates:\n    - domain: localhost\n      certificate: {}\n      private_key: {}\n",
            dir.path().join("server.pem").display(),
            outside.display(),
            dir.path().join("client.key").display(),
        );
        assert_eq!(
            outcome(&executor, &mock, &options, &collection).await,
            Err("error.file.outside_collection".to_owned())
        );
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn equal_settings_reuse_a_connection_and_different_settings_open_another() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, None, secure).await;
        let executor = HttpExecutor::new();
        let custom = format!("{TRUST_OFF}  ca_path: server.pem\n");
        assert_eq!(
            outcome(&executor, &mock, &custom, dir.path()).await,
            Ok(200)
        );
        assert_eq!(
            outcome(&executor, &mock, &custom, dir.path()).await,
            Ok(200)
        );
        assert_eq!(mock.connections(), 1, "equal settings share a connection");

        let insecure = format!("{TRUST_OFF}  allow_insecure_tls: true\n");
        assert_eq!(
            outcome(&executor, &mock, &insecure, dir.path()).await,
            Ok(200)
        );
        assert_eq!(mock.connections(), 2, "other settings open a connection");
    });
}

#[test]
fn an_https_request_to_an_ipv6_literal_verifies_the_certificate() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls_ipv6(&pki, secure).await;
        let executor = HttpExecutor::new();
        let text = format!(
            "url: \"https://[::1]:{}/secure\"\noptions:\n{TRUST_OFF}  ca_path: server.pem\n",
            mock.address.port()
        );
        let model = request(&text);
        let status = send_in_collection(&executor, &model, dir.path())
            .await
            .map(|response| response.status)
            .map_err(|error| error.key().to_owned());
        assert_eq!(status, Ok(200));
    });
}

/// Sends one request with a caller certificate that is set by the caller of the engine.
async fn outcome_with_caller(
    executor: &HttpExecutor,
    mock: &Mock,
    options: &str,
    root: &Path,
    caller: apiman_core::request::CallerCertificate,
) -> Result<u32, String> {
    let text = format!(
        "url: \"https://localhost:{}/secure\"\noptions:\n{options}",
        mock.address.port()
    );
    let mut model = request(&text);
    model.options.caller_certificate = Some(caller);
    send_in_collection(executor, &model, root)
        .await
        .map(|response| response.status)
        .map_err(|error| error.key().to_owned())
}

fn caller(certificate: &Path, key: &Path) -> apiman_core::request::CallerCertificate {
    apiman_core::request::CallerCertificate {
        certificate: certificate.to_path_buf(),
        private_key: key.to_path_buf(),
    }
}

#[test]
fn a_caller_certificate_outside_the_collection_authenticates_without_a_domain_rule() {
    block_on(async {
        let (dir, pki) = fixture();
        let collection = dir.path().join("collection");
        fs::create_dir(&collection).unwrap();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: {}\n",
            dir.path().join("server.pem").display()
        );
        let result = outcome_with_caller(
            &executor,
            &mock,
            &options,
            &collection,
            caller(
                &dir.path().join("client.pem"),
                &dir.path().join("client.key"),
            ),
        )
        .await;
        assert_eq!(result, Ok(200));
    });
}

#[test]
fn a_missing_caller_file_is_an_error_without_a_connection() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: {}\n",
            dir.path().join("server.pem").display()
        );
        let result = outcome_with_caller(
            &executor,
            &mock,
            &options,
            dir.path(),
            caller(&dir.path().join("none.pem"), &dir.path().join("client.key")),
        )
        .await;
        assert_eq!(result, Err("error.file.not_found".to_owned()));
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn an_invalid_or_encrypted_caller_file_has_the_existing_error_keys() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: {}\n",
            dir.path().join("server.pem").display()
        );
        let invalid = dir.path().join("invalid.pem");
        fs::write(&invalid, "not a certificate\n").unwrap();
        let result = outcome_with_caller(
            &executor,
            &mock,
            &options,
            dir.path(),
            caller(&invalid, &dir.path().join("client.key")),
        )
        .await;
        assert_eq!(result, Err("error.http.client_certificate".to_owned()));

        let encrypted = dir.path().join("encrypted.key");
        fs::write(&encrypted, "-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n").unwrap();
        let result = outcome_with_caller(
            &executor,
            &mock,
            &options,
            dir.path(),
            caller(&dir.path().join("client.pem"), &encrypted),
        )
        .await;
        assert_eq!(result, Err("error.http.encrypted_key".to_owned()));
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn a_caller_directory_is_not_a_certificate_file() {
    block_on(async {
        let (dir, pki) = fixture();
        let mock = start_tls(&pki, Some(vec![pki.client_root()]), secure).await;
        let executor = HttpExecutor::new();
        let options = format!(
            "{TRUST_OFF}  ca_path: {}\n",
            dir.path().join("server.pem").display()
        );
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let result = outcome_with_caller(
            &executor,
            &mock,
            &options,
            dir.path(),
            caller(&folder, &dir.path().join("client.key")),
        )
        .await;
        assert_eq!(result, Err("error.http.not_a_file".to_owned()));
    });
}
