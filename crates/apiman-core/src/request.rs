//! Request models and options.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use crate::protocol::ProtocolKind;
use crate::variables::environment::Variable;
use crate::yaml::Node;

/// The default redirect limit.
const DEFAULT_MAX_REDIRECTS: u32 = 5;

/// The certificate files of one client certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertificateFiles {
    Pem {
        certificate: PathBuf,
        private_key: PathBuf,
    },
    Pkcs12 {
        file: PathBuf,
    },
}

/// A client certificate for mutual TLS. The executor compares `domain` with the request host.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientCertificate {
    pub domain: String,
    pub passphrase: Option<String>,
    pub files: CertificateFiles,
}

impl fmt::Debug for ClientCertificate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientCertificate")
            .field("domain", &self.domain)
            .field(
                "passphrase",
                &self.passphrase.as_ref().map(|_| "[REDACTED]"),
            )
            .field("files", &self.files)
            .finish()
    }
}

/// A client certificate that the caller of the engine selects. Both files are PEM files.
///
/// The paths can be outside the collection. The collection path rules do not apply to them.
#[derive(Clone, PartialEq, Eq)]
pub struct CallerCertificate {
    pub certificate: PathBuf,
    pub private_key: PathBuf,
}

impl fmt::Debug for CallerCertificate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallerCertificate")
            .field("certificate", &self.certificate)
            .field("private_key", &self.private_key)
            .finish()
    }
}

/// One request header.
#[derive(Clone, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
    /// The engine does not send a disabled header.
    pub disabled: bool,
}

impl fmt::Debug for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Header")
            .field("name", &self.name)
            .field("value", &"[REDACTED]")
            .field("disabled", &self.disabled)
            .finish()
    }
}

/// One check of a response.
#[derive(Clone, PartialEq, Eq)]
pub struct Assertion {
    pub expression: String,
    /// Unknown text stays here. The engine records a failure for it.
    pub operator: String,
    pub value: Option<String>,
    pub disabled: bool,
}

impl fmt::Debug for Assertion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The value can contain a secret after variable substitution.
        f.debug_struct("Assertion")
            .field("expression", &self.expression)
            .field("operator", &self.operator)
            .field("value", &self.value.as_ref().map(|_| "[REDACTED]"))
            .field("disabled", &self.disabled)
            .finish()
    }
}

/// A variable that the engine sets from a response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub variable: String,
    pub expression: String,
    pub disabled: bool,
}

/// The time, redirect, proxy, cookie, and TLS settings of one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestOptions {
    /// `None` means "not set". The engine sets a value before a run.
    pub timeout: Option<Duration>,
    pub max_redirects: u32,
    pub use_system_proxy: bool,
    pub use_cookie_jar: bool,
    pub ca_path: Option<PathBuf>,
    pub use_default_trust_store: bool,
    pub client_certificates: Vec<ClientCertificate>,
    /// Disables TLS verification. It is off by default.
    pub allow_insecure_tls: bool,
    /// Set only by the caller of the engine. It replaces `client_certificates`.
    pub caller_certificate: Option<CallerCertificate>,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self {
            timeout: None,
            max_redirects: DEFAULT_MAX_REDIRECTS,
            use_system_proxy: true,
            use_cookie_jar: true,
            ca_path: None,
            use_default_trust_store: true,
            client_certificates: Vec::new(),
            allow_insecure_tls: false,
            caller_certificate: None,
        }
    }
}

/// One request.
#[derive(Clone, PartialEq, Eq)]
pub struct RequestModel {
    pub name: String,
    pub protocol: ProtocolKind,
    /// The folder of the request file, relative to the collection root.
    pub folder_path: PathBuf,
    pub headers: Vec<Header>,
    /// The protocol section without the headers.
    pub payload: Node,
    pub tags: Vec<String>,
    pub variables: Vec<Variable>,
    pub assertions: Vec<Assertion>,
    pub captures: Vec<Capture>,
    pub options: RequestOptions,
}

impl RequestModel {
    /// A request with default options and no content.
    pub fn new(name: impl Into<String>, protocol: ProtocolKind) -> Self {
        Self {
            name: name.into(),
            protocol,
            folder_path: PathBuf::new(),
            headers: Vec::new(),
            payload: Node::mapping(),
            tags: Vec::new(),
            variables: Vec::new(),
            assertions: Vec::new(),
            captures: Vec::new(),
            options: RequestOptions::default(),
        }
    }
}

impl fmt::Debug for RequestModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestModel")
            .field("name", &self.name)
            .field("protocol", &self.protocol)
            .field("folder_path", &self.folder_path)
            .field("headers", &self.headers)
            .field("payload", &"[REDACTED]")
            .field("tags", &self.tags)
            .field("variables", &self.variables)
            .field("assertions", &self.assertions)
            .field("captures", &self.captures)
            .field("options", &self.options)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe() {
        let options = RequestOptions::default();
        assert_eq!(options.timeout, None);
        assert_eq!(options.max_redirects, 5);
        assert!(options.use_system_proxy && options.use_cookie_jar);
        assert!(options.use_default_trust_store && !options.allow_insecure_tls);
    }

    #[test]
    fn debug_hides_secrets() {
        let mut request = RequestModel::new("login", ProtocolKind::HTTP);
        request.payload = Node::plain("s3cret-payload");
        request.headers.push(Header {
            name: "Authorization".into(),
            value: "s3cret-header".into(),
            disabled: false,
        });
        request.assertions.push(Assertion {
            expression: "res.status".into(),
            operator: "eq".into(),
            value: Some("s3cret-value".into()),
            disabled: false,
        });
        request.options.client_certificates.push(ClientCertificate {
            domain: "example.com".into(),
            passphrase: Some("s3cret-pass".into()),
            files: CertificateFiles::Pkcs12 {
                file: "c.p12".into(),
            },
        });
        assert!(!format!("{request:?}").contains("s3cret"));
    }
}
