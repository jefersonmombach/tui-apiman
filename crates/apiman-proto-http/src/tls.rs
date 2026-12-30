//! Trust store, client certificates, and the TLS configuration cache.
//!
//! The provider is `ring`, passed explicitly to each configuration (R3). The root list holds
//! the default store and the custom CA file (R4).

use std::collections::VecDeque;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use apiman_core::error::CoreError;
use apiman_core::request::{CallerCertificate, CertificateFiles, ClientCertificate};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::connect::bare_host;
use crate::error;
use crate::files::FileScope;

/// The ALPN protocol of the executor. It speaks HTTP/1.1 only.
const ALPN_HTTP1: &[u8] = b"http/1.1";

/// The trust options of one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustSettings {
    /// The custom CA file, as written in the request. `None` means no custom CA.
    pub ca_path: Option<String>,
    /// Adds the operating system store to the roots.
    pub use_default_store: bool,
    /// Turns off only the certificate check. The signature check stays active.
    pub allow_insecure: bool,
}

/// Reads the certificate store of the operating system.
///
/// The executor calls this at the first HTTPS request only. Unreadable system certificates
/// are skipped.
pub fn load_system_roots() -> Vec<CertificateDer<'static>> {
    rustls_native_certs::load_native_certs().certs
}

/// Reads the certificates of a CA file. A file without valid certificates is an error.
///
/// `base` is the directory for a relative path. The collection path rule does not apply to
/// the CA file (FR-071).
pub fn read_ca_file(base: &Path, path: &str) -> Result<Vec<CertificateDer<'static>>, CoreError> {
    let not_valid = || error::ca_file(path);
    let bytes = fs::read(base.join(path)).map_err(|_| not_valid())?;
    let certs = CertificateDer::pem_slice_iter(&bytes)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| not_valid())?;
    if certs.is_empty() {
        return Err(not_valid());
    }
    Ok(certs)
}

/// Builds the TLS configuration of a request.
///
/// `system` holds the certificates of the operating system store. Pass an empty list when the
/// default store is off. Without any root, the request needs the insecure toggle.
pub fn client_config(
    settings: &TrustSettings,
    base: &Path,
    system: &[CertificateDer<'static>],
    host: &str,
    identity: Option<&ClientIdentity>,
) -> Result<Arc<ClientConfig>, CoreError> {
    // The deprecation concerns post-quantum key exchange, which this crate does not use. The
    // constructor is the only public way to build the ring provider.
    #[expect(
        deprecated,
        reason = "the ring provider has no post-quantum groups, which this crate does not use"
    )]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = RootCertStore::empty();
    if let Some(path) = &settings.ca_path {
        for certificate in read_ca_file(base, path)? {
            roots.add(certificate).map_err(|_| error::ca_file(path))?;
        }
    }
    if settings.use_default_store {
        for certificate in system {
            // A system certificate that rustls cannot read is skipped.
            let _ = roots.add(certificate.clone());
        }
    }
    if roots.is_empty() && !settings.allow_insecure {
        return Err(error::no_trust_store());
    }
    let builder = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|_| error::tls(host))?;
    let config = if settings.allow_insecure {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(SkipCertificateCheck { provider }))
    } else {
        builder.with_root_certificates(roots)
    };
    let mut config = match identity {
        None => config.with_no_client_auth(),
        Some(identity) => config
            .with_client_auth_cert(identity.chain.clone(), identity.key.clone_key())
            .map_err(|_| error::client_certificate(&identity.path))?,
    };
    config.alpn_protocols = vec![ALPN_HTTP1.to_vec()];
    Ok(Arc::new(config))
}

/// The certificate and key paths of a PEM identity, resolved by the collection rules. A PKCS#12
/// file is an error (FR-079).
pub fn identity_paths(
    certificate: &ClientCertificate,
    scope: &FileScope,
) -> Result<(PathBuf, PathBuf), CoreError> {
    match &certificate.files {
        CertificateFiles::Pem {
            certificate,
            private_key,
        } => Ok((
            scope.open_upload(certificate)?.path,
            scope.open_upload(private_key)?.path,
        )),
        CertificateFiles::Pkcs12 { file } => Err(error::pkcs12(&file.display().to_string())),
    }
}

/// Performs the TLS handshake over `stream`. A rejected certificate has its own key, and any
/// other failure uses the generic TLS key (FR-043).
pub async fn handshake(
    config: Arc<ClientConfig>,
    host: &str,
    stream: TcpStream,
) -> Result<TlsStream<TcpStream>, CoreError> {
    // The brackets of an IPv6 literal are not part of the name that the certificate checks.
    let name = ServerName::try_from(bare_host(host).to_owned()).map_err(|_| error::tls(host))?;
    TlsConnector::from(config)
        .connect(name, stream)
        .await
        .map_err(|error| {
            let rejected = error
                .get_ref()
                .and_then(|source| source.downcast_ref::<rustls::Error>())
                .is_some_and(|source| matches!(source, rustls::Error::InvalidCertificate(_)));
            if rejected {
                error::certificate_rejected(host)
            } else {
                error::tls(host)
            }
        })
}

/// The most TLS configurations that one executor keeps.
pub const MAX_CONFIGS: usize = 8;

/// The identity of one file for the cache. A changed size or time gives a new key.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    path: PathBuf,
    length: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    fn of(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_path_buf(),
            length: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// The values that decide whether two requests share a TLS configuration (FR-052).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsKey {
    ca: Option<FileStamp>,
    default_store: bool,
    insecure: bool,
    certificate: Option<FileStamp>,
    key: Option<FileStamp>,
}

impl SettingsKey {
    /// The key of a request. `identity_files` holds the resolved certificate and key paths.
    pub fn new(
        settings: &TrustSettings,
        base: &Path,
        identity_files: Option<(&Path, &Path)>,
    ) -> Self {
        Self {
            ca: settings
                .ca_path
                .as_deref()
                .and_then(|path| FileStamp::of(&base.join(path))),
            default_store: settings.use_default_store,
            insecure: settings.allow_insecure,
            certificate: identity_files.and_then(|(certificate, _)| FileStamp::of(certificate)),
            key: identity_files.and_then(|(_, key)| FileStamp::of(key)),
        }
    }
}

/// The TLS configurations of one executor. It keeps at most `MAX_CONFIGS` entries.
#[derive(Default)]
pub struct ConfigCache {
    entries: VecDeque<(SettingsKey, Arc<ClientConfig>)>,
}

impl ConfigCache {
    /// The configuration of a key, if it is cached.
    pub fn get(&self, key: &SettingsKey) -> Option<Arc<ClientConfig>> {
        self.entries
            .iter()
            .find(|(cached, _)| cached == key)
            .map(|(_, config)| Arc::clone(config))
    }

    /// Stores a configuration. The oldest entry goes when the cache is full.
    pub fn insert(&mut self, key: SettingsKey, config: Arc<ClientConfig>) {
        if self.entries.len() >= MAX_CONFIGS {
            self.entries.pop_front();
        }
        self.entries.push_back((key, config));
    }
}

/// A client certificate and its private key, read from files.
pub struct ClientIdentity {
    /// The certificate chain of the PEM file.
    pub chain: Vec<CertificateDer<'static>>,
    pub key: PrivateKeyDer<'static>,
    /// The certificate path as written in the request. It appears in errors.
    pub path: String,
}

impl fmt::Debug for ClientIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The private key must never appear in a log or an error.
        f.debug_struct("ClientIdentity")
            .field("path", &self.path)
            .field("key", &"[REDACTED]")
            .finish()
    }
}

/// True when a certificate `domain` matches a host name (FR-078).
///
/// The comparison ignores case and the port. A leading `*.` matches exactly one label.
pub fn domain_matches(domain: &str, host: &str) -> bool {
    let domain = domain.to_ascii_lowercase();
    let host = host.to_ascii_lowercase();
    match domain.strip_prefix("*.") {
        None => domain == host,
        Some(parent) => host
            .strip_suffix(parent)
            .and_then(|label| label.strip_suffix('.'))
            .is_some_and(|label| !label.is_empty() && !label.contains('.')),
    }
}

/// The first certificate whose domain matches the host (FR-078).
pub fn select_certificate<'a>(
    certificates: &'a [ClientCertificate],
    host: &str,
) -> Option<&'a ClientCertificate> {
    certificates
        .iter()
        .find(|certificate| domain_matches(&certificate.domain, host))
}

/// Reads the client certificate and key of a selected certificate (FR-042, FR-079).
///
/// Both files pass the collection path rule through `scope`. A PKCS#12 file or an encrypted
/// key gives an error. Call this only for the selected certificate.
pub fn load_identity(
    certificate: &ClientCertificate,
    scope: &FileScope,
) -> Result<ClientIdentity, CoreError> {
    let (certificate_path, key_path) = match &certificate.files {
        CertificateFiles::Pkcs12 { file } => {
            return Err(error::pkcs12(&file.display().to_string()));
        }
        CertificateFiles::Pem {
            certificate,
            private_key,
        } => (certificate.clone(), private_key.clone()),
    };
    let certificate_text = certificate_path.display().to_string();
    let key_text = key_path.display().to_string();
    let cert_file = scope.open_upload(&certificate_path)?;
    let chain_bytes =
        fs::read(&cert_file.path).map_err(|_| error::client_certificate(&certificate_text))?;
    let key_file = scope.open_upload(&key_path)?;
    let key_bytes = fs::read(&key_file.path).map_err(|_| error::client_certificate(&key_text))?;
    parse_identity(&chain_bytes, &key_bytes, &certificate_text, &key_text)
}

/// Reads the caller certificate. Its files are outside the collection. The collection path
/// rule does not apply to them, and they grant no permission for uploads (FR-082, FR-084).
pub fn load_caller_identity(caller: &CallerCertificate) -> Result<ClientIdentity, CoreError> {
    let certificate_text = caller.certificate.display().to_string();
    let key_text = caller.private_key.display().to_string();
    let chain_bytes = read_regular_file(&caller.certificate)?;
    let key_bytes = read_regular_file(&caller.private_key)?;
    parse_identity(&chain_bytes, &key_bytes, &certificate_text, &key_text)
}

/// Reads a file that must be a regular file. A pipe or a device could block the read.
fn read_regular_file(path: &Path) -> Result<Vec<u8>, CoreError> {
    let text = path.display().to_string();
    let metadata = fs::metadata(path).map_err(|error| CoreError::io(path, &error))?;
    if !metadata.is_file() {
        return Err(error::not_a_file(&text));
    }
    fs::read(path).map_err(|_| error::client_certificate(&text))
}

/// Parses a PEM chain and a PEM key. The shared steps of both loaders.
fn parse_identity(
    chain_bytes: &[u8],
    key_bytes: &[u8],
    certificate_text: &str,
    key_text: &str,
) -> Result<ClientIdentity, CoreError> {
    let not_valid = || error::client_certificate(certificate_text);
    let chain = CertificateDer::pem_slice_iter(chain_bytes)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| not_valid())?;
    if chain.is_empty() {
        return Err(not_valid());
    }
    if key_bytes
        .windows(b"ENCRYPTED PRIVATE KEY".len())
        .any(|window| window == b"ENCRYPTED PRIVATE KEY")
        || key_bytes
            .windows(b"Proc-Type".len())
            .any(|window| window == b"Proc-Type")
    {
        return Err(error::encrypted_key(key_text));
    }
    let key = PrivateKeyDer::from_pem_slice(key_bytes)
        .map_err(|_| error::client_certificate(key_text))?;
    Ok(ClientIdentity {
        chain,
        key,
        path: certificate_text.to_owned(),
    })
}

/// Accepts any server certificate, but still checks the handshake signatures.
#[derive(Debug)]
struct SkipCertificateCheck {
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for SkipCertificateCheck {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn settings(ca: Option<&str>, default_store: bool, insecure: bool) -> TrustSettings {
        TrustSettings {
            ca_path: ca.map(str::to_owned),
            use_default_store: default_store,
            allow_insecure: insecure,
        }
    }

    fn key_of(result: Result<Arc<ClientConfig>, CoreError>) -> &'static str {
        result.expect_err("an error").key()
    }

    /// Writes a self-signed certificate in PEM form and returns its file name.
    fn ca_file(dir: &Path) -> String {
        let key = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
        fs::write(dir.join("ca.pem"), key.cert.pem()).unwrap();
        "ca.pem".to_owned()
    }

    #[test]
    fn no_root_gives_the_trust_error() {
        let base = PathBuf::from(".");
        let result = client_config(
            &settings(None, false, false),
            &base,
            &[],
            "example.test",
            None,
        );
        assert_eq!(key_of(result), "error.http.no_trust_store");
    }

    #[test]
    fn no_root_is_allowed_with_the_insecure_toggle() {
        let base = PathBuf::from(".");
        let result = client_config(
            &settings(None, false, true),
            &base,
            &[],
            "example.test",
            None,
        );
        assert!(result.is_ok());
    }

    #[test]
    fn a_missing_ca_file_is_an_error_even_when_insecure() {
        let base = PathBuf::from(".");
        for insecure in [false, true] {
            let result = client_config(
                &settings(Some("missing.pem"), false, insecure),
                &base,
                &[],
                "example.test",
                None,
            );
            assert_eq!(key_of(result), "error.http.ca_file", "{insecure}");
        }
    }

    #[test]
    fn an_invalid_ca_file_is_an_error_even_when_insecure() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("bad.pem"), "not a certificate").unwrap();
        let result = client_config(
            &settings(Some("bad.pem"), false, true),
            dir.path(),
            &[],
            "example.test",
            None,
        );
        assert_eq!(key_of(result), "error.http.ca_file");
    }

    #[test]
    fn a_valid_ca_file_gives_a_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let ca = ca_file(dir.path());
        let result = client_config(
            &settings(Some(&ca), false, false),
            dir.path(),
            &[],
            "h",
            None,
        );
        assert!(result.is_ok());
    }

    #[test]
    fn system_roots_are_used_when_the_default_store_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let ca = ca_file(dir.path());
        let system = read_ca_file(dir.path(), &ca).unwrap();
        let result = client_config(&settings(None, true, false), dir.path(), &system, "h", None);
        assert!(result.is_ok());
        let off = client_config(
            &settings(None, false, false),
            dir.path(),
            &system,
            "h",
            None,
        );
        assert_eq!(key_of(off), "error.http.no_trust_store");
    }

    #[test]
    fn the_system_store_can_be_read() {
        // The result depends on the machine, so the test checks only that the call succeeds.
        let _roots = load_system_roots();
    }

    fn client_certificate(dir: &Path, domain: &str) -> ClientCertificate {
        let key = rcgen::generate_simple_self_signed(vec![domain.to_owned()]).unwrap();
        fs::write(dir.join("client.pem"), key.cert.pem()).unwrap();
        fs::write(dir.join("client.key"), key.signing_key.serialize_pem()).unwrap();
        ClientCertificate {
            domain: domain.to_owned(),
            passphrase: None,
            files: CertificateFiles::Pem {
                certificate: "client.pem".into(),
                private_key: "client.key".into(),
            },
        }
    }

    #[test]
    fn domains_match_by_exact_name_or_one_label_wildcard() {
        assert!(domain_matches("api.example.com", "API.example.com"));
        assert!(!domain_matches("api.example.com", "other.example.com"));
        assert!(domain_matches("*.example.com", "api.example.com"));
        assert!(!domain_matches("*.example.com", "example.com"));
        assert!(!domain_matches("*.example.com", "a.b.example.com"));
        assert!(!domain_matches("*.example.com", "evilexample.com"));
    }

    #[test]
    fn the_first_matching_certificate_is_selected() {
        let dir = tempfile::tempdir().unwrap();
        let first = client_certificate(dir.path(), "*.example.com");
        let second = client_certificate(dir.path(), "api.example.com");
        let list = [first.clone(), second];
        assert_eq!(select_certificate(&list, "api.example.com"), Some(&list[0]));
        assert_eq!(select_certificate(&list, "other.test"), None);
    }

    #[test]
    fn a_pem_identity_loads_inside_the_collection() {
        let dir = tempfile::tempdir().unwrap();
        let certificate = client_certificate(dir.path(), "localhost");
        let scope = FileScope::new(Some(dir.path()), &[]);
        let identity = load_identity(&certificate, &scope).unwrap();
        assert_eq!(identity.chain.len(), 1);
        let ca = settings(None, false, true);
        let config = client_config(&ca, dir.path(), &[], "localhost", Some(&identity));
        assert!(config.is_ok());
    }

    #[test]
    fn pkcs12_and_encrypted_keys_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let pkcs12 = ClientCertificate {
            domain: "localhost".to_owned(),
            passphrase: None,
            files: CertificateFiles::Pkcs12 {
                file: "client.p12".into(),
            },
        };
        let scope = FileScope::new(Some(dir.path()), &[]);
        assert_eq!(
            load_identity(&pkcs12, &scope).unwrap_err().key(),
            "error.http.pkcs12"
        );

        let mut certificate = client_certificate(dir.path(), "localhost");
        fs::write(
            dir.path().join("client.key"),
            "-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n",
        )
        .unwrap();
        certificate.passphrase = Some("secret".to_owned());
        assert_eq!(
            load_identity(&certificate, &scope).unwrap_err().key(),
            "error.http.encrypted_key"
        );
    }

    #[test]
    fn a_certificate_outside_the_collection_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let collection = dir.path().join("collection");
        fs::create_dir(&collection).unwrap();
        let certificate = client_certificate(dir.path(), "localhost");
        let mut outside = certificate;
        outside.files = CertificateFiles::Pem {
            certificate: dir.path().join("client.pem"),
            private_key: dir.path().join("client.key"),
        };
        let scope = FileScope::new(Some(&collection), &[]);
        assert_eq!(
            load_identity(&outside, &scope).unwrap_err().key(),
            "error.file.outside_collection"
        );
    }

    #[test]
    fn equal_settings_share_a_key_and_a_changed_file_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let ca = ca_file(dir.path());
        let trust = settings(Some(&ca), false, false);
        let first = SettingsKey::new(&trust, dir.path(), None);
        assert_eq!(first, SettingsKey::new(&trust, dir.path(), None));
        assert_ne!(
            first,
            SettingsKey::new(&settings(Some(&ca), true, false), dir.path(), None)
        );
        assert_ne!(
            first,
            SettingsKey::new(&settings(Some(&ca), false, true), dir.path(), None)
        );
        fs::write(dir.path().join(&ca), b"changed content with another length").unwrap();
        assert_ne!(first, SettingsKey::new(&trust, dir.path(), None));
    }

    #[test]
    fn the_cache_keeps_at_most_eight_configurations() {
        let dir = tempfile::tempdir().unwrap();
        let ca = ca_file(dir.path());
        let config = client_config(
            &settings(Some(&ca), false, false),
            dir.path(),
            &[],
            "h",
            None,
        )
        .unwrap();
        let mut cache = ConfigCache::default();
        assert!(cache.entries.is_empty());
        let keys: Vec<SettingsKey> = (0..=MAX_CONFIGS)
            .map(|index| {
                // Each key names its own file, so that no two keys are equal.
                let name = format!("ca{index}.pem");
                fs::write(dir.path().join(&name), vec![b'x'; index + 1]).unwrap();
                SettingsKey::new(&settings(Some(&name), false, false), dir.path(), None)
            })
            .collect();
        for key in &keys {
            cache.insert(key.clone(), Arc::clone(&config));
        }
        assert_eq!(cache.entries.len(), MAX_CONFIGS);
        assert!(cache.get(&keys[0]).is_none(), "the oldest entry is gone");
        assert!(cache.get(&keys[MAX_CONFIGS]).is_some());
    }

    #[test]
    fn the_configuration_speaks_http_one_only() {
        let dir = tempfile::tempdir().unwrap();
        let ca = ca_file(dir.path());
        let config = client_config(
            &settings(Some(&ca), false, false),
            dir.path(),
            &[],
            "h",
            None,
        )
        .unwrap();
        assert_eq!(config.alpn_protocols, [ALPN_HTTP1.to_vec()]);
    }

    /// A TLS server for `localhost` that answers one handshake, using the certificate of `key`.
    async fn serve_once(
        listener: tokio::net::TcpListener,
        key: &rcgen::CertifiedKey<rcgen::KeyPair>,
    ) {
        use rustls::pki_types::PrivatePkcs8KeyDer;
        let certificate = key.cert.der().clone();
        let private = PrivatePkcs8KeyDer::from(key.signing_key.serialize_der());
        // The deprecation concerns post-quantum key exchange, which this test server does not use.
        #[expect(
            deprecated,
            reason = "the ring provider has no post-quantum groups, which this test does not use"
        )]
        let config = rustls::ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], private.into())
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let (stream, _) = listener.accept().await.unwrap();
        // The client may refuse the certificate, so this result is not checked.
        let _ = acceptor.accept(stream).await;
    }

    #[test]
    fn a_handshake_succeeds_with_a_trusted_root_and_is_rejected_otherwise() {
        let dir = tempfile::tempdir().unwrap();
        let server = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
        let trusted = ca_file(dir.path());
        fs::write(dir.path().join(&trusted), server.cert.pem()).unwrap();
        let other = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
        fs::write(dir.path().join("other.pem"), other.cert.pem()).unwrap();

        let trusted_config = client_config(
            &settings(Some(&trusted), false, false),
            dir.path(),
            &[],
            "localhost",
            None,
        )
        .unwrap();
        let other_config = client_config(
            &settings(Some("other.pem"), false, false),
            dir.path(),
            &[],
            "localhost",
            None,
        )
        .unwrap();

        crate::testing::block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            let (_, result) = crate::testing::join2(
                serve_once(listener, &server),
                handshake(trusted_config, "localhost", stream),
            )
            .await;
            assert!(result.is_ok());

            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            let (_, result) = crate::testing::join2(
                serve_once(listener, &server),
                handshake(other_config, "localhost", stream),
            )
            .await;
            assert_eq!(
                result.err().unwrap().key(),
                "error.http.certificate_rejected"
            );
        });
    }
}
