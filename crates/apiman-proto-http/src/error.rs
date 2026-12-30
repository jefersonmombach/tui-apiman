//! Error constructors that use the HTTP error keys.
//!
//! No function accepts a library error, a full URL, or a header value (FR-053 to FR-056).

#![cfg_attr(
    not(test),
    expect(dead_code, reason = "later tasks use each constructor")
)]

use apiman_core::error::{CoreError, MessageArgs};

/// Every key that the executor can return in `CoreError::Protocol`.
pub const HTTP_ERROR_KEYS: &[&str] = &[
    "error.http.unsupported_protocol",
    "error.http.invalid_field",
    "error.http.invalid_method",
    "error.http.missing_scheme",
    "error.http.invalid_scheme",
    "error.http.invalid_url",
    "error.http.url_credentials",
    "error.http.path_parameter",
    "error.http.invalid_header_name",
    "error.http.invalid_header_value",
    "error.http.unsupported_auth",
    "error.http.auth_field_missing",
    "error.http.unsupported_body",
    "error.http.not_a_file",
    "error.http.no_trust_store",
    "error.http.ca_file",
    "error.http.client_certificate",
    "error.http.encrypted_key",
    "error.http.pkcs12",
    "error.http.proxy_config",
    "error.http.unsupported_proxy",
    "error.http.dns",
    "error.http.connect",
    "error.http.proxy",
    "error.http.certificate_rejected",
    "error.http.tls",
    "error.http.transport",
    "error.http.upload_changed",
    "error.http.timeout",
    "error.http.redirect_limit",
    "error.http.invalid_redirect",
];

/// Builds the protocol error with the given key and arguments.
fn protocol(key: &'static str, args: &[(&'static str, &str)]) -> CoreError {
    let args: MessageArgs = args
        .iter()
        .map(|(name, value)| (*name, (*value).to_owned()))
        .collect();
    CoreError::Protocol { key, args }
}

/// The protocol of the request is not HTTP.
pub fn unsupported_protocol(protocol_name: &str) -> CoreError {
    protocol(
        "error.http.unsupported_protocol",
        &[("protocol", protocol_name)],
    )
}

/// A payload field is missing or has an incorrect type.
pub fn invalid_field(field: &str) -> CoreError {
    protocol("error.http.invalid_field", &[("field", field)])
}

/// The method is not an HTTP token.
pub fn invalid_method() -> CoreError {
    protocol("error.http.invalid_method", &[])
}

/// The URL does not contain `://`.
pub fn missing_scheme() -> CoreError {
    protocol("error.http.missing_scheme", &[])
}

/// The scheme is not `http` or `https`.
pub fn invalid_scheme(scheme: &str) -> CoreError {
    protocol("error.http.invalid_scheme", &[("scheme", scheme)])
}

/// The URL parser rejects the URL.
pub fn invalid_url() -> CoreError {
    protocol("error.http.invalid_url", &[])
}

/// The URL contains a user name or a password.
pub fn url_credentials() -> CoreError {
    protocol("error.http.url_credentials", &[])
}

/// A path parameter has the value `.` or `..`.
pub fn path_parameter(name: &str) -> CoreError {
    protocol("error.http.path_parameter", &[("name", name)])
}

/// A header name is not valid. `position` starts at 1.
pub fn invalid_header_name(position: usize) -> CoreError {
    protocol(
        "error.http.invalid_header_name",
        &[("position", &position.to_string())],
    )
}

/// A header value is not valid.
pub fn invalid_header_value(name: &str) -> CoreError {
    protocol("error.http.invalid_header_value", &[("name", name)])
}

/// The authentication type is not supported.
pub fn unsupported_auth(auth_type: &str) -> CoreError {
    protocol("error.http.unsupported_auth", &[("auth_type", auth_type)])
}

/// A required authentication field is empty.
pub fn auth_field_missing(field: &str) -> CoreError {
    protocol("error.http.auth_field_missing", &[("field", field)])
}

/// The body type is not supported.
pub fn unsupported_body(body_type: &str) -> CoreError {
    protocol("error.http.unsupported_body", &[("body_type", body_type)])
}

/// The upload path is not a regular file.
pub fn not_a_file(path: &str) -> CoreError {
    protocol("error.http.not_a_file", &[("path", path)])
}

/// The root list is empty and the insecure TLS toggle is off.
pub fn no_trust_store() -> CoreError {
    protocol("error.http.no_trust_store", &[])
}

/// The CA file contains no valid certificate.
pub fn ca_file(path: &str) -> CoreError {
    protocol("error.http.ca_file", &[("path", path)])
}

/// The client certificate or its key is not valid.
pub fn client_certificate(path: &str) -> CoreError {
    protocol("error.http.client_certificate", &[("path", path)])
}

/// The private key is encrypted.
pub fn encrypted_key(path: &str) -> CoreError {
    protocol("error.http.encrypted_key", &[("path", path)])
}

/// The client certificate uses the PKCS#12 format.
pub fn pkcs12(path: &str) -> CoreError {
    protocol("error.http.pkcs12", &[("path", path)])
}

/// A proxy variable is not valid.
pub fn proxy_config() -> CoreError {
    protocol("error.http.proxy_config", &[])
}

/// The proxy scheme is not `http`.
pub fn unsupported_proxy(scheme: &str) -> CoreError {
    protocol("error.http.unsupported_proxy", &[("scheme", scheme)])
}

/// The host name has no address.
pub fn dns(host: &str) -> CoreError {
    protocol("error.http.dns", &[("host", host)])
}

/// The TCP connection failed.
pub fn connect(host: &str, port: u16) -> CoreError {
    protocol(
        "error.http.connect",
        &[("host", host), ("port", &port.to_string())],
    )
}

/// The proxy failed or refused the tunnel. `host` and `port` belong to the proxy.
pub fn proxy(host: &str, port: u16) -> CoreError {
    protocol(
        "error.http.proxy",
        &[("host", host), ("port", &port.to_string())],
    )
}

/// The server certificate is not trusted.
pub fn certificate_rejected(host: &str) -> CoreError {
    protocol("error.http.certificate_rejected", &[("host", host)])
}

/// The TLS handshake failed for another reason.
pub fn tls(host: &str) -> CoreError {
    protocol("error.http.tls", &[("host", host)])
}

/// The connection failed during the transfer.
pub fn transport(host: &str) -> CoreError {
    protocol("error.http.transport", &[("host", host)])
}

/// The upload file changed during the transfer.
pub fn upload_changed(path: &str) -> CoreError {
    protocol("error.http.upload_changed", &[("path", path)])
}

/// The deadline passed.
pub fn timeout(timeout_ms: u128) -> CoreError {
    protocol(
        "error.http.timeout",
        &[("timeout_ms", &timeout_ms.to_string())],
    )
}

/// The server sent too many redirects.
pub fn redirect_limit(limit: u32) -> CoreError {
    protocol(
        "error.http.redirect_limit",
        &[("limit", &limit.to_string())],
    )
}

/// The `Location` value is not a valid URL.
pub fn invalid_redirect() -> CoreError {
    protocol("error.http.invalid_redirect", &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_of(error: &CoreError) -> &'static str {
        error.key()
    }

    #[test]
    fn every_constructor_uses_a_listed_key() {
        let errors = [
            unsupported_protocol("grpc"),
            invalid_field("url"),
            invalid_method(),
            missing_scheme(),
            invalid_scheme("ftp"),
            invalid_url(),
            url_credentials(),
            path_parameter("id"),
            invalid_header_name(2),
            invalid_header_value("X-Test"),
            unsupported_auth("oauth"),
            auth_field_missing("token"),
            unsupported_body("yaml"),
            not_a_file("/tmp"),
            no_trust_store(),
            ca_file("ca.pem"),
            client_certificate("client.pem"),
            encrypted_key("key.pem"),
            pkcs12("client.p12"),
            proxy_config(),
            unsupported_proxy("socks5"),
            dns("example.test"),
            connect("example.test", 80),
            proxy("proxy.test", 3128),
            certificate_rejected("example.test"),
            tls("example.test"),
            transport("example.test"),
            upload_changed("upload.bin"),
            timeout(30_000),
            redirect_limit(5),
            invalid_redirect(),
        ];
        assert_eq!(errors.len(), HTTP_ERROR_KEYS.len());
        for error in &errors {
            assert!(
                HTTP_ERROR_KEYS.contains(&key_of(error)),
                "{}",
                key_of(error)
            );
        }
    }

    #[test]
    fn arguments_hold_only_the_contract_values() {
        let error = connect("example.test", 8080);
        assert_eq!(
            error.args(),
            vec![
                ("host", "example.test".to_owned()),
                ("port", "8080".to_owned()),
            ]
        );
        let error = invalid_header_name(3);
        assert_eq!(error.args(), vec![("position", "3".to_owned())]);
    }
}
