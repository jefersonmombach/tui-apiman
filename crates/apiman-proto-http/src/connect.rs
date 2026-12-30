//! DNS, TCP, proxy, and TLS connection steps.
//!
//! This module holds the DNS and TCP steps. The resolver is a trait, so a test can replace it.

#![cfg_attr(not(test), expect(dead_code, reason = "later tasks use each item"))]

use std::net::SocketAddr;

use apiman_core::error::CoreError;
use apiman_core::protocol::BoxFuture;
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

    #[test]
    fn ipv6_brackets_are_removed_for_the_lookup() {
        assert_eq!(bare_host("[::1]"), "::1");
        assert_eq!(bare_host("example.test"), "example.test");
    }
}
