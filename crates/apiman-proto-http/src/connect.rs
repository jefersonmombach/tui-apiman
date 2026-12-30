//! DNS, TCP, proxy, and TLS connection steps.
//!
//! This module holds the DNS and TCP steps. The resolver is a trait, so a test can replace it.

use std::net::SocketAddr;

use apiman_core::error::CoreError;
use apiman_core::protocol::BoxFuture;
use hyper::Uri;
use hyper_util::client::proxy::matcher::Matcher;
use tokio::net::TcpStream;

use crate::error;

/// A failed name lookup. It carries no text, so the caller uses only the error key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookupError;

/// Finds the addresses of a host name.
pub trait Resolver: Send + Sync {
    /// The addresses of `host` on `port`. An empty result is a failure.
    fn lookup<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, Result<Vec<SocketAddr>, LookupError>>;
}

/// Uses the operating system resolver.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn lookup<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, Result<Vec<SocketAddr>, LookupError>> {
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
                .await
                .map_err(|_| LookupError)?
                .collect();
            if addresses.is_empty() {
                Err(LookupError)
            } else {
                Ok(addresses)
            }
        })
    }
}

/// The proxy variables of the process, read once when the executor is created.
///
/// The matcher of `hyper-util` ignores an invalid value silently. This type checks each raw
/// value first, so that an invalid variable gives an error (FR-096).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the proxy step of T028 uses this")
)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProxyEnvironment {
    pub all: String,
    pub http: String,
    pub https: String,
    pub no: String,
    /// True in a CGI process. A CGI process ignores `HTTP_PROXY`, because a client can set it.
    pub cgi: bool,
}

impl ProxyEnvironment {
    /// Reads the uppercase and lowercase names, as curl does. Uppercase names come first.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the proxy step of T028 uses this")
    )]
    pub fn from_env() -> Self {
        Self {
            all: first_env(&["ALL_PROXY", "all_proxy"]),
            http: first_env(&["HTTP_PROXY", "http_proxy"]),
            https: first_env(&["HTTPS_PROXY", "https_proxy"]),
            no: first_env(&["NO_PROXY", "no_proxy"]),
            cgi: std::env::var_os("REQUEST_METHOD").is_some(),
        }
    }

    /// Checks every value and builds the matcher. An empty value means unset.
    ///
    /// The check runs for every request that uses the system proxy, also when the target
    /// does not need a proxy.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the proxy step of T028 uses this")
    )]
    pub fn matcher(&self) -> Result<Matcher, CoreError> {
        for value in [&self.all, &self.http, &self.https] {
            if !value.is_empty() {
                proxy_uri(value)?;
            }
        }
        let mut builder = Matcher::builder().no(self.no.as_str());
        if !self.all.is_empty() {
            builder = builder.all(self.all.as_str());
        }
        if !self.cgi && !self.http.is_empty() {
            builder = builder.http(self.http.as_str());
        }
        if !self.https.is_empty() {
            builder = builder.https(self.https.as_str());
        }
        builder.build_strict().map_err(|_| error::proxy_config())
    }
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the proxy step of T028 uses this")
)]
/// The first variable of the names that is set.
fn first_env(names: &[&str]) -> String {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .unwrap_or_default()
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the proxy step of T028 uses this")
)]
/// Parses one proxy value. A value without a scheme means `http`. Only `http` is supported.
fn proxy_uri(value: &str) -> Result<Uri, CoreError> {
    let text = if value.contains("://") {
        value.to_owned()
    } else {
        format!("http://{value}")
    };
    let uri: Uri = text.parse().map_err(|_| error::proxy_config())?;
    let scheme = uri.scheme_str().ok_or_else(error::proxy_config)?;
    if uri.authority().is_none() {
        return Err(error::proxy_config());
    }
    if scheme != "http" {
        return Err(error::unsupported_proxy(scheme));
    }
    Ok(uri)
}

/// Removes the brackets of an IPv6 literal. The resolver needs the bare address.
pub fn bare_host(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host)
}

/// Resolves `host` and opens a TCP connection to the first address that accepts it.
pub async fn tcp_connect(
    resolver: &dyn Resolver,
    host: &str,
    port: u16,
) -> Result<TcpStream, CoreError> {
    let addresses = resolver
        .lookup(bare_host(host), port)
        .await
        .map_err(|_| error::dns(host))?;
    for address in addresses {
        if let Ok(stream) = TcpStream::connect(address).await {
            // Requests are small and latency matters more than packet batching.
            let _ = stream.set_nodelay(true);
            return Ok(stream);
        }
    }
    Err(error::connect(host, port))
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use tokio::net::TcpListener;

    use super::*;

    /// A resolver that returns a fixed answer.
    struct Fixed(Result<Vec<SocketAddr>, LookupError>);

    impl Resolver for Fixed {
        fn lookup<'a>(
            &'a self,
            _host: &'a str,
            _port: u16,
        ) -> BoxFuture<'a, Result<Vec<SocketAddr>, LookupError>> {
            let answer = self.0.clone();
            Box::pin(async move { answer })
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[test]
    fn a_failed_lookup_gives_the_dns_key_with_the_host() {
        let resolver = Fixed(Err(LookupError));
        let error = run(tcp_connect(&resolver, "missing.test", 80))
            .err()
            .unwrap();
        assert_eq!(error.key(), "error.http.dns");
        assert_eq!(error.args(), vec![("host", "missing.test".to_owned())]);
    }

    #[test]
    fn a_closed_port_gives_the_connect_key_with_host_and_port() {
        // Bind and drop a listener, so that the port is closed.
        let port = run(async {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            listener.local_addr().unwrap().port()
        });
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let resolver = Fixed(Ok(vec![address]));
        let error = run(tcp_connect(&resolver, "localhost", port))
            .err()
            .unwrap();
        assert_eq!(error.key(), "error.http.connect");
        assert_eq!(
            error.args(),
            vec![("host", "localhost".to_owned()), ("port", port.to_string()),]
        );
    }

    #[test]
    fn an_open_port_connects() {
        run(async {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let address = listener.local_addr().unwrap();
            let stream = tcp_connect(&Fixed(Ok(vec![address])), "127.0.0.1", address.port())
                .await
                .unwrap();
            assert_eq!(stream.peer_addr().unwrap(), address);
            drop(listener);
        });
    }

    #[test]
    fn the_system_resolver_reads_literal_addresses() {
        let addresses = run(SystemResolver.lookup("127.0.0.1", 8080)).unwrap();
        assert_eq!(addresses, [SocketAddr::from((Ipv4Addr::LOCALHOST, 8080))]);
    }

    fn environment(all: &str, http: &str, https: &str, no: &str, cgi: bool) -> ProxyEnvironment {
        ProxyEnvironment {
            all: all.to_owned(),
            http: http.to_owned(),
            https: https.to_owned(),
            no: no.to_owned(),
            cgi,
        }
    }

    fn target(text: &str) -> Uri {
        text.parse().unwrap()
    }

    #[test]
    fn the_process_environment_is_read() {
        // The values depend on the machine, so the test checks only the CGI flag.
        let read = ProxyEnvironment::from_env();
        assert_eq!(read.cgi, std::env::var_os("REQUEST_METHOD").is_some());
    }

    #[test]
    fn an_http_proxy_intercepts_plain_targets() {
        let matcher = environment("", "http://proxy.test:3128", "", "", false)
            .matcher()
            .unwrap();
        let intercept = matcher.intercept(&target("http://example.test/a")).unwrap();
        assert_eq!(intercept.uri().host(), Some("proxy.test"));
        assert_eq!(intercept.uri().port_u16(), Some(3128));
    }

    #[test]
    fn no_proxy_lists_skip_the_proxy() {
        let matcher = environment("", "http://proxy.test:3128", "", "example.test", false)
            .matcher()
            .unwrap();
        assert!(
            matcher
                .intercept(&target("http://example.test/a"))
                .is_none()
        );
    }

    #[test]
    fn a_cgi_process_ignores_the_http_proxy() {
        let matcher = environment("", "http://proxy.test:3128", "", "", true)
            .matcher()
            .unwrap();
        assert!(matcher.intercept(&target("http://example.test/")).is_none());
    }

    #[test]
    fn socks_and_https_proxies_are_unsupported() {
        for (value, scheme) in [
            ("socks5://proxy.test:1080", "socks5"),
            ("https://proxy.test:443", "https"),
        ] {
            let error = environment(value, "", "", "", false).matcher().unwrap_err();
            assert_eq!(error.key(), "error.http.unsupported_proxy", "{value}");
            assert_eq!(error.args(), vec![("scheme", scheme.to_owned())]);
        }
    }

    #[test]
    fn an_invalid_value_is_an_error_even_for_an_unused_variable() {
        let error = environment("", "http://[::1", "", "example.test", false)
            .matcher()
            .unwrap_err();
        assert_eq!(error.key(), "error.http.proxy_config");
        let error = environment("", "", "http://", "", false)
            .matcher()
            .unwrap_err();
        assert_eq!(error.key(), "error.http.proxy_config");
    }

    #[test]
    fn a_value_without_a_scheme_is_http() {
        let matcher = environment("", "proxy.test:8080", "", "", false)
            .matcher()
            .unwrap();
        let intercept = matcher.intercept(&target("http://example.test/")).unwrap();
        assert_eq!(intercept.uri().scheme_str(), Some("http"));
    }

    #[test]
    fn ipv6_brackets_are_removed_for_the_lookup() {
        assert_eq!(bare_host("[::1]"), "::1");
        assert_eq!(bare_host("example.test"), "example.test");
    }
}
