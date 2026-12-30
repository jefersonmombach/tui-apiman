//! Converts the payload node and headers of a request into a checked request.
//!
//! The steps follow "Header rules" and "Request fields" of `contracts/http-payload.md`.

#![cfg_attr(not(test), expect(dead_code, reason = "later tasks use each item"))]

use std::fmt;
use std::time::Duration;

use apiman_core::error::CoreError;
use apiman_core::request::{Header, RequestModel};
use apiman_core::yaml::Node;
use hyper::Method;
use hyper::header::{self, HeaderName, HeaderValue};
use url::Url;

use crate::auth::{self, Authentication};
use crate::body::BodyPlan;
use crate::error;
use crate::files::FileScope;
use crate::target::{self, Pair};

/// The timeout of a request without a timeout option (FR-082).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Headers that a caller cannot set. The executor computes them (contract step 2).
const REMOVED_HEADERS: &[HeaderName] = &[
    header::CONTENT_LENGTH,
    header::TRANSFER_ENCODING,
    header::PROXY_AUTHORIZATION,
];

/// Headers that go only to the first origin of a redirect chain (FR-051, FR-088).
const FIRST_ORIGIN_HEADERS: &[&str] = &["authorization", "cookie", "x-api-key", "api-key", "host"];

/// Where a header may be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderOrigin {
    /// The header goes to every origin of the redirect chain.
    AllOrigins,
    /// The header goes only to the first origin.
    FirstOriginOnly,
}

/// One header of a request, with its origin rule.
#[derive(Clone, PartialEq, Eq)]
pub struct RequestHeader {
    pub name: HeaderName,
    pub value: HeaderValue,
    pub origin: HeaderOrigin,
}

impl fmt::Debug for RequestHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestHeader")
            .field("name", &self.name)
            .field("value", &"[REDACTED]")
            .field("origin", &self.origin)
            .finish()
    }
}

/// One request after all checks. The executor creates it before it opens a socket.
#[derive(Clone)]
pub struct HttpRequest {
    pub method: Method,
    pub url: Url,
    pub headers: Vec<RequestHeader>,
    pub body: BodyPlan,
    pub timeout: Duration,
}

impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The URL, the header values, and the body can hold secrets.
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &"[REDACTED]")
            .field("headers", &self.headers.len())
            .field("body", &self.body)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl HttpRequest {
    /// Checks the request and builds its plan. No socket is opened.
    pub fn build(request: &RequestModel, scope: &FileScope) -> Result<Self, CoreError> {
        let payload = &request.payload;
        let method = method(payload.get("method"))?;
        let auth = auth::from_section(payload.get("auth"))?;
        let caller = caller_headers(&request.headers)?;
        let boundary = caller_boundary(&caller);
        let body = BodyPlan::from_node(payload.get("body"), scope, boundary.as_deref())?;
        let (path, query) = parameters(payload.get("params"))?;
        let raw_url = payload
            .get("url")
            .and_then(Node::as_str)
            .ok_or_else(|| error::invalid_field("url"))?;
        let mut url = target::build_url(raw_url, &path, &query)?;
        if let Some(Authentication::Query { name, value }) = &auth {
            target::push_query(&mut url, name, value);
        }
        let headers = final_headers(caller, auth, &body)?;
        let timeout = request.options.timeout.unwrap_or(DEFAULT_TIMEOUT);
        Ok(Self {
            method,
            url,
            headers,
            body,
            timeout,
        })
    }
}

/// The method of the payload. A missing method means `GET`.
fn method(node: Option<&Node>) -> Result<Method, CoreError> {
    let text = match node {
        None => "GET",
        Some(node) if node.is_null() => "GET",
        Some(node) => node
            .as_str()
            .ok_or_else(|| error::invalid_field("method"))?,
    };
    Method::from_bytes(text.as_bytes()).map_err(|_| error::invalid_method())
}

/// The enabled path and query parameters of the payload. Disabled entries are ignored.
fn parameters(node: Option<&Node>) -> Result<(Vec<Pair>, Vec<Pair>), CoreError> {
    let mut path = Vec::new();
    let mut query = Vec::new();
    let entries = match node {
        None => &[][..],
        Some(node) if node.is_null() => &[][..],
        Some(node) => node
            .as_sequence()
            .ok_or_else(|| error::invalid_field("params"))?,
    };
    for entry in entries {
        let text = |field: &str| -> Result<String, CoreError> {
            entry
                .get(field)
                .and_then(Node::as_str)
                .map(str::to_owned)
                .ok_or_else(|| error::invalid_field(&format!("params.{field}")))
        };
        let name = text("name")?;
        let value = text("value")?;
        let kind = text("type")?;
        if entry.get("disabled").and_then(Node::as_bool) == Some(true) {
            continue;
        }
        match kind.as_str() {
            "path" => path.push((name, value)),
            "query" => query.push((name, value)),
            _ => return Err(error::invalid_field("params.type")),
        }
    }
    Ok((path, query))
}

/// The enabled caller headers, with steps 1 and 2 applied. Repeated names stay.
fn caller_headers(headers: &[Header]) -> Result<Vec<(HeaderName, HeaderValue)>, CoreError> {
    let mut kept = Vec::new();
    for (index, header) in headers.iter().enumerate() {
        if header.disabled {
            continue;
        }
        let name = HeaderName::from_bytes(header.name.as_bytes())
            .map_err(|_| error::invalid_header_name(index + 1))?;
        if REMOVED_HEADERS.contains(&name) {
            continue;
        }
        let value = HeaderValue::from_str(&header.value)
            .map_err(|_| error::invalid_header_value(&header.name))?;
        kept.push((name, value));
    }
    Ok(kept)
}

/// The boundary of a caller `multipart/form-data` header, if it has one.
fn caller_boundary(headers: &[(HeaderName, HeaderValue)]) -> Option<String> {
    let (_, value) = headers
        .iter()
        .find(|(name, _)| *name == header::CONTENT_TYPE)?;
    let text = value.to_str().ok()?;
    let mut parts = text.split(';').map(str::trim);
    if !parts.next()?.eq_ignore_ascii_case("multipart/form-data") {
        return None;
    }
    parts.find_map(|part| {
        let (key, value) = part.split_once('=')?;
        if key.trim().eq_ignore_ascii_case("boundary") {
            Some(value.trim().trim_matches('"').to_owned())
        } else {
            None
        }
    })
}

/// Steps 3 to 5 of the header rules, and the origin of each header.
fn final_headers(
    mut caller: Vec<(HeaderName, HeaderValue)>,
    auth: Option<Authentication>,
    body: &BodyPlan,
) -> Result<Vec<RequestHeader>, CoreError> {
    if let Some(Authentication::Header { name, value }) = &auth {
        caller.retain(|(caller_name, _)| caller_name != name);
        caller.push((name.clone(), value.clone()));
    }
    let content_type = body.content_type();
    let has_content_type = caller.iter().any(|(name, _)| *name == header::CONTENT_TYPE);
    if let Some(content_type) = content_type {
        if !has_content_type {
            caller.push((header::CONTENT_TYPE, header_value(&content_type)?));
        } else if matches!(body, BodyPlan::Multipart { .. }) {
            // A multipart header without a boundary gets the boundary of the body (R10).
            if caller_boundary(&caller).is_none() {
                caller.retain(|(name, _)| *name != header::CONTENT_TYPE);
                caller.push((header::CONTENT_TYPE, header_value(&content_type)?));
            }
        }
    }
    if !caller.iter().any(|(name, _)| *name == header::USER_AGENT) {
        let agent = format!("tui-apiman/{}", env!("CARGO_PKG_VERSION"));
        caller.push((header::USER_AGENT, header_value(&agent)?));
    }
    Ok(caller
        .into_iter()
        .map(|(name, value)| {
            let origin = origin_of(&name, auth.as_ref());
            RequestHeader {
                name,
                value,
                origin,
            }
        })
        .collect())
}

fn header_value(text: &str) -> Result<HeaderValue, CoreError> {
    HeaderValue::from_str(text).map_err(|_| error::invalid_header_value("Content-Type"))
}

/// The origin rule of a header: the listed names and the authentication header.
fn origin_of(name: &HeaderName, auth: Option<&Authentication>) -> HeaderOrigin {
    let is_auth_header =
        matches!(auth, Some(Authentication::Header { name: auth_name, .. }) if auth_name == name);
    if is_auth_header || FIRST_ORIGIN_HEADERS.contains(&name.as_str()) {
        HeaderOrigin::FirstOriginOnly
    } else {
        HeaderOrigin::AllOrigins
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use apiman_core::protocol::ProtocolKind;
    use apiman_core::yaml::parse::parse;

    use super::*;

    fn request(payload: &str, headers: &[(&str, &str, bool)]) -> RequestModel {
        let mut request = RequestModel::new("test", ProtocolKind::HTTP);
        request.payload = parse(payload, Path::new("request.yml")).unwrap().node;
        request.headers = headers
            .iter()
            .map(|(name, value, disabled)| Header {
                name: (*name).to_owned(),
                value: (*value).to_owned(),
                disabled: *disabled,
            })
            .collect();
        request
    }

    fn build(payload: &str, headers: &[(&str, &str, bool)]) -> Result<HttpRequest, CoreError> {
        let scope = FileScope::new(None, &[]);
        HttpRequest::build(&request(payload, headers), &scope)
    }

    fn header_values(request: &HttpRequest, name: &str) -> Vec<String> {
        request
            .headers
            .iter()
            .filter(|header| header.name.as_str() == name)
            .map(|header| header.value.to_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn method_defaults_to_get_and_keeps_its_case() {
        let plain = build("url: http://example.test/\n", &[]).unwrap();
        assert_eq!(plain.method, Method::GET);
        let custom = build("method: patch\nurl: http://example.test/\n", &[]).unwrap();
        assert_eq!(custom.method.as_str(), "patch");
    }

    #[test]
    fn invalid_method_is_rejected() {
        let error = build("method: 'GE T'\nurl: http://example.test/\n", &[]).unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_method");
    }

    #[test]
    fn default_user_agent_is_added_and_a_caller_value_wins() {
        let plain = build("url: http://example.test/\n", &[]).unwrap();
        assert_eq!(
            header_values(&plain, "user-agent"),
            [format!("tui-apiman/{}", env!("CARGO_PKG_VERSION"))]
        );
        let caller = build(
            "url: http://example.test/\n",
            &[("User-Agent", "mine", false)],
        )
        .unwrap();
        assert_eq!(header_values(&caller, "user-agent"), ["mine"]);
    }

    #[test]
    fn computed_and_proxy_headers_from_the_caller_are_removed() {
        let built = build(
            "url: http://example.test/\n",
            &[
                ("Content-Length", "999", false),
                ("Transfer-Encoding", "chunked", false),
                ("Proxy-Authorization", "secret", false),
                ("X-Keep", "1", false),
                ("X-Keep", "2", false),
            ],
        )
        .unwrap();
        assert!(header_values(&built, "content-length").is_empty());
        assert!(header_values(&built, "transfer-encoding").is_empty());
        assert!(header_values(&built, "proxy-authorization").is_empty());
        assert_eq!(header_values(&built, "x-keep"), ["1", "2"]);
    }

    #[test]
    fn disabled_headers_are_ignored_even_when_invalid() {
        let built = build(
            "url: http://example.test/\n",
            &[("bad name", "x", true), ("X-On", "1", false)],
        )
        .unwrap();
        assert_eq!(header_values(&built, "x-on"), ["1"]);
    }

    #[test]
    fn invalid_header_name_reports_only_its_position() {
        let error = build(
            "url: http://example.test/\n",
            &[("X-Ok", "1", false), ("bad name", "x", false)],
        )
        .unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_header_name");
        assert_eq!(error.args(), vec![("position", "2".to_owned())]);
    }

    #[test]
    fn json_body_sets_its_content_type_unless_the_caller_has_one() {
        let body = "url: http://example.test/\nbody:\n  type: json\n  data: '{}'\n";
        let plain = build(body, &[]).unwrap();
        assert_eq!(header_values(&plain, "content-type"), ["application/json"]);
        let caller = build(body, &[("Content-Type", "text/x", false)]).unwrap();
        assert_eq!(header_values(&caller, "content-type"), ["text/x"]);
    }

    #[test]
    fn multipart_header_without_boundary_gets_the_body_boundary() {
        let body = "url: http://example.test/\nbody:\n  type: multipart-form\n  data:\n    - name: a\n      type: text\n      value: b\n";
        let built = build(body, &[("Content-Type", "multipart/form-data", false)]).unwrap();
        let value = header_values(&built, "content-type");
        assert_eq!(value.len(), 1);
        assert!(
            value[0].starts_with("multipart/form-data; boundary="),
            "{value:?}"
        );
    }

    #[test]
    fn multipart_header_with_boundary_keeps_it() {
        let body = "url: http://example.test/\nbody:\n  type: multipart-form\n  data:\n    - name: a\n      type: text\n      value: b\n";
        let built = build(
            body,
            &[("Content-Type", "multipart/form-data; boundary=keep", false)],
        )
        .unwrap();
        assert_eq!(
            header_values(&built, "content-type"),
            ["multipart/form-data; boundary=keep"]
        );
        assert_eq!(
            built.body.content_type().as_deref(),
            Some("multipart/form-data; boundary=keep")
        );
    }

    #[test]
    fn bearer_replaces_the_caller_authorization_header() {
        let built = build(
            "url: http://example.test/\nauth:\n  type: bearer\n  token: tok\n",
            &[("Authorization", "Basic old", false)],
        )
        .unwrap();
        let values = header_values(&built, "authorization");
        assert_eq!(values.len(), 1);
        assert_eq!(values[0], "Bearer tok");
        let auth = built
            .headers
            .iter()
            .find(|header| header.name == header::AUTHORIZATION)
            .unwrap();
        assert_eq!(auth.origin, HeaderOrigin::FirstOriginOnly);
    }

    #[test]
    fn apikey_query_placement_adds_the_pair_to_the_url() {
        let built = build(
            "url: http://example.test/path?a=1\nauth:\n  type: apikey\n  key: api_key\n  value: s3cret\n  placement: query\n",
            &[],
        )
        .unwrap();
        assert_eq!(
            built.url.as_str(),
            "http://example.test/path?a=1&api_key=s3cret"
        );
    }

    #[test]
    fn origin_rules_follow_the_header_names() {
        let built = build(
            "url: http://example.test/\n",
            &[("Cookie", "a=1", false), ("X-Other", "1", false)],
        )
        .unwrap();
        let origin = |name: &str| {
            built
                .headers
                .iter()
                .find(|header| header.name.as_str() == name)
                .unwrap()
                .origin
        };
        assert_eq!(origin("cookie"), HeaderOrigin::FirstOriginOnly);
        assert_eq!(origin("x-other"), HeaderOrigin::AllOrigins);
    }

    #[test]
    fn path_and_query_parameters_are_applied() {
        let built = build(
            "url: http://example.test/users/:id\nparams:\n  - name: id\n    value: 42\n    type: path\n  - name: q\n    value: x\n    type: query\n  - name: off\n    value: y\n    type: query\n    disabled: true\n",
            &[],
        )
        .unwrap();
        assert_eq!(built.url.as_str(), "http://example.test/users/42?q=x");
    }

    #[test]
    fn invalid_parameter_type_is_rejected() {
        let error = build(
            "url: http://example.test/\nparams:\n  - name: a\n    value: b\n    type: header\n",
            &[],
        )
        .unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_field");
    }

    #[test]
    fn missing_url_is_an_invalid_field() {
        let error = build("method: GET\n", &[]).unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_field");
    }

    #[test]
    fn timeout_defaults_to_thirty_seconds() {
        let built = build("url: http://example.test/\n", &[]).unwrap();
        assert_eq!(built.timeout, DEFAULT_TIMEOUT);
    }

    #[test]
    fn debug_output_hides_url_headers_and_body() {
        let built = build(
            "url: http://example.test/s3cret-path\nbody:\n  type: text\n  data: s3cret-body\n",
            &[("X-Token", "s3cret-header", false)],
        )
        .unwrap();
        let text = format!("{built:?}");
        assert!(!text.contains("s3cret"), "{text}");
    }
}
