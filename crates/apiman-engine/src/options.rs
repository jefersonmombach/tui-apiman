//! Run options and targets.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use apiman_core::collection::ItemId;
use apiman_core::request::CallerCertificate;
use apiman_core::response::DEFAULT_RAM_LIMIT;

/// The part of a collection that a run executes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunTarget {
    Collection,
    Folder(ItemId),
    Request(ItemId),
}

/// The TLS settings of a run. No collection file can contain them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsOptions {
    pub ca_path: Option<PathBuf>,
    pub use_default_trust_store: bool,
    /// Disables TLS verification. It is off by default.
    pub allow_insecure_tls: bool,
    /// The client certificate of the caller. It replaces the certificates of the collection.
    pub client_certificate: Option<CallerCertificate>,
}

impl Default for TlsOptions {
    fn default() -> Self {
        Self {
            ca_path: None,
            use_default_trust_store: true,
            allow_insecure_tls: false,
            client_certificate: None,
        }
    }
}

/// The settings of one run.
#[derive(Clone, PartialEq, Eq)]
pub struct RunOptions {
    /// The name of the active environment.
    pub environment: Option<String>,
    pub overrides: BTreeMap<String, String>,
    /// The process variables that the caller permits.
    pub process_variables: Vec<String>,
    pub stop_on_failure: bool,
    /// The timeout of each request. The lower of this value and the request value applies.
    pub timeout: Option<Duration>,
    pub ram_limit: u64,
    pub strict_variables: bool,
    /// Omits all headers from the report.
    pub skip_all_headers: bool,
    pub sensitive_headers: Vec<String>,
    /// `None` selects the system temporary directory.
    pub temp_dir: Option<PathBuf>,
    pub tls: TlsOptions,
    pub use_cookie_jar: bool,
    /// An environment file that the caller selects. It replaces `environment`.
    pub environment_file: Option<PathBuf>,
    /// A `.env` file that the caller selects. It loads after the other `.env` file.
    pub dotenv_file: Option<PathBuf>,
    /// The redirect limit of the caller. The lower of this value and the file value applies.
    pub max_redirects: Option<u32>,
    /// The value `false` turns off the system proxy for every request.
    pub use_system_proxy: bool,
    /// Gets missing tokens also when a configuration turns the automatic fetch off. Only the
    /// run command sets it (FR-057 of feature 006).
    pub always_fetch_tokens: bool,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            environment: None,
            overrides: BTreeMap::new(),
            process_variables: Vec::new(),
            stop_on_failure: false,
            timeout: None,
            ram_limit: DEFAULT_RAM_LIMIT,
            strict_variables: true,
            skip_all_headers: false,
            sensitive_headers: Vec::new(),
            temp_dir: None,
            tls: TlsOptions::default(),
            use_cookie_jar: true,
            environment_file: None,
            dotenv_file: None,
            max_redirects: None,
            use_system_proxy: true,
            always_fetch_tokens: false,
        }
    }
}

impl fmt::Debug for RunOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunOptions")
            .field("environment", &self.environment)
            .field("overrides", &self.overrides.keys())
            .field("process_variables", &self.process_variables)
            .field("stop_on_failure", &self.stop_on_failure)
            .field("timeout", &self.timeout)
            .field("ram_limit", &self.ram_limit)
            .field("strict_variables", &self.strict_variables)
            .field("skip_all_headers", &self.skip_all_headers)
            .field("sensitive_headers", &self.sensitive_headers)
            .field("temp_dir", &self.temp_dir)
            .field("tls", &self.tls)
            .field("use_cookie_jar", &self.use_cookie_jar)
            .field("environment_file", &self.environment_file)
            .field("dotenv_file", &self.dotenv_file)
            .field("max_redirects", &self.max_redirects)
            .field("use_system_proxy", &self.use_system_proxy)
            .field("always_fetch_tokens", &self.always_fetch_tokens)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_override_values() {
        let mut options = RunOptions::default();
        options.overrides.insert("token".into(), "s3cret".into());
        assert!(!format!("{options:?}").contains("s3cret"));
        assert!(options.strict_variables && !options.tls.allow_insecure_tls);
    }
}
