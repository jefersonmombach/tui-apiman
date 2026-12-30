//! The redirect rules (R7): which statuses are followed, the method and the body of the next
//! step, the new location, and the headers that a cross-origin step removes.

use apiman_core::error::CoreError;
use hyper::Method;
use url::Url;

use crate::error;
use crate::payload::HeaderOrigin;

/// True for the statuses that a step follows when they have a `Location` header.
pub fn is_followed(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// The method of the next step and whether it keeps the body. A step that drops the body
/// also drops the `Content-Type` header.
#[derive(Debug, PartialEq, Eq)]
pub struct NextStep {
    pub method: Method,
    pub keep_body: bool,
}

/// The rules of the redirect table. Use it only for a status that `is_followed` accepts.
pub fn next_step(status: u16, method: &Method) -> NextStep {
    match status {
        301 | 302 if *method == Method::POST => NextStep {
            method: Method::GET,
            keep_body: false,
        },
        303 if *method == Method::HEAD => NextStep {
            method: Method::HEAD,
            keep_body: false,
        },
        303 => NextStep {
            method: Method::GET,
            keep_body: false,
        },
        _ => NextStep {
            method: method.clone(),
            keep_body: true,
        },
    }
}

/// The URL of the next step. It is the `Location` value resolved against the current URL.
/// Only `http` and `https` are followed. A credential in the location is removed (FR-092).
pub fn location(base: &Url, value: &str) -> Result<Url, CoreError> {
    let mut next = base.join(value).map_err(|_| error::invalid_redirect())?;
    match next.scheme() {
        "http" | "https" => {}
        other => return Err(error::invalid_scheme(other)),
    }
    // Setting an empty user name or no password on an http or https URL cannot fail.
    let _ = next.set_username("");
    let _ = next.set_password(None);
    // A fragment is never sent to the server, and an absolute-form request line cannot hold one.
    next.set_fragment(None);
    Ok(next)
}

/// True when the next URL has another scheme, host, or port (FR-075).
pub fn is_cross_origin(from: &Url, to: &Url) -> bool {
    from.origin() != to.origin()
}

/// True when a header of the first origin goes with the next step. A cross-origin step drops
/// those headers (FR-051, FR-076, FR-088).
pub fn keeps_header(origin: HeaderOrigin, cross_origin: bool) -> bool {
    !(cross_origin && origin == HeaderOrigin::FirstOriginOnly)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn the_method_and_body_follow_the_table() {
        let get = Method::GET;
        let post = Method::POST;
        let head = Method::HEAD;
        let put = Method::PUT;
        let cases = [
            (301, &post, Method::GET, false),
            (302, &post, Method::GET, false),
            (301, &put, Method::PUT, true),
            (302, &get, Method::GET, true),
            (303, &head, Method::HEAD, false),
            (303, &post, Method::GET, false),
            (303, &get, Method::GET, false),
            (307, &post, Method::POST, true),
            (308, &put, Method::PUT, true),
        ];
        for (status, method, expected_method, keep_body) in cases {
            assert_eq!(
                next_step(status, method),
                NextStep {
                    method: expected_method,
                    keep_body,
                },
                "{status} {method}"
            );
        }
    }

    #[test]
    fn only_the_five_statuses_are_followed() {
        for status in [301, 302, 303, 307, 308] {
            assert!(is_followed(status), "{status}");
        }
        for status in [200, 300, 304, 305, 306, 309] {
            assert!(!is_followed(status), "{status}");
        }
    }

    #[test]
    fn a_relative_location_is_resolved() {
        let next = location(&url("http://example.test/a/b"), "../c?x=1").unwrap();
        assert_eq!(next.as_str(), "http://example.test/c?x=1");
    }

    #[test]
    fn a_credential_in_the_location_is_removed() {
        let next = location(
            &url("http://example.test/"),
            "http://user:pass@other.test/x",
        )
        .unwrap();
        assert_eq!(next.as_str(), "http://other.test/x");
    }

    #[test]
    fn a_fragment_in_the_location_is_removed() {
        let next = location(&url("http://example.test/a"), "/next#top").unwrap();
        assert_eq!(next.as_str(), "http://example.test/next");
    }

    #[test]
    fn an_unsupported_scheme_is_an_error() {
        let error = location(&url("http://example.test/"), "ftp://example.test/file").unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_scheme");
    }

    #[test]
    fn an_invalid_location_is_an_error() {
        let error = location(&url("http://example.test/"), "http://[::1").unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_redirect");
    }

    #[test]
    fn a_change_of_host_port_or_scheme_is_cross_origin() {
        let base = url("http://example.test/");
        assert!(!is_cross_origin(&base, &url("http://example.test/other")));
        assert!(is_cross_origin(&base, &url("http://other.test/")));
        assert!(is_cross_origin(&base, &url("http://example.test:8080/")));
        assert!(is_cross_origin(&base, &url("https://example.test/")));
    }

    #[test]
    fn a_cross_origin_step_drops_only_the_first_origin_headers() {
        assert!(keeps_header(HeaderOrigin::AllOrigins, true));
        assert!(keeps_header(HeaderOrigin::FirstOriginOnly, false));
        assert!(!keeps_header(HeaderOrigin::FirstOriginOnly, true));
    }
}
