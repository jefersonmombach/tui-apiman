//! Basic, bearer, and API key authentication.
//!
//! The rules follow the "Authentication" table of `contracts/http-payload.md`.

use std::fmt;

use apiman_core::error::CoreError;
use apiman_core::yaml::Node;
use base64::prelude::{BASE64_STANDARD, Engine as _};
use hyper::header::{HeaderName, HeaderValue};

use crate::error;

/// Header names that the executor never copies from the payload (contract step 2).
const REMOVED_HEADERS: &[&str] = &["content-length", "transfer-encoding", "proxy-authorization"];

/// The credential that one request carries.
#[derive(Clone, PartialEq, Eq)]
pub enum Authentication {
    /// A header. Its value is marked sensitive for `hyper`.
    Header {
        name: HeaderName,
        value: HeaderValue,
    },
    /// A query pair that the URL receives.
    Query { name: String, value: String },
}

impl fmt::Debug for Authentication {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The value holds a secret, so only the location appears here.
        match self {
            Self::Header { name, .. } => f
                .debug_struct("Header")
                .field("name", name)
                .field("value", &"[REDACTED]")
                .finish(),
            Self::Query { .. } => f
                .debug_struct("Query")
                .field("value", &"[REDACTED]")
                .finish(),
        }
    }
}

/// Reads the authentication section of a payload. A missing section means no authentication.
pub fn from_section(section: Option<&Node>) -> Result<Option<Authentication>, CoreError> {
    let Some(section) = section else {
        return Ok(None);
    };
    let auth_type = section
        .get("type")
        .and_then(Node::as_str)
        .ok_or_else(|| error::invalid_field("auth.type"))?;
    match auth_type {
        "basic" => basic(section).map(Some),
        "bearer" => bearer(section).map(Some),
        "apikey" => api_key(section),
        other => Err(error::unsupported_auth(other)),
    }
}

/// The encoded user name and password of basic authentication. Anyone can decode this text, so
/// it is as secret as the password. Without a password, there is no secret.
pub fn encoded_credentials(section: Option<&Node>) -> Option<String> {
    let section = section?;
    if section.get("type").and_then(Node::as_str) != Some("basic") {
        return None;
    }
    let username = text(section, "username").ok()?;
    let password = text(section, "password").ok()?;
    (!password.is_empty()).then(|| encode(&username, &password))
}

fn encode(username: &str, password: &str) -> String {
    BASE64_STANDARD.encode(format!("{username}:{password}"))
}

/// `Authorization: Basic`. A missing user name or password counts as empty text.
fn basic(section: &Node) -> Result<Authentication, CoreError> {
    let username = text(section, "username")?;
    let password = text(section, "password")?;
    let encoded = encode(&username, &password);
    authorization(&format!("Basic {encoded}"))
}

/// `Authorization: Bearer`. The token must not be empty.
fn bearer(section: &Node) -> Result<Authentication, CoreError> {
    let token = text(section, "token")?;
    if token.is_empty() {
        return Err(error::auth_field_missing("token"));
    }
    authorization(&format!("Bearer {token}"))
}

/// A key in a header or in the query. The default location is the header.
fn api_key(section: &Node) -> Result<Option<Authentication>, CoreError> {
    let key = text(section, "key")?;
    if key.is_empty() {
        return Err(error::auth_field_missing("key"));
    }
    let value = text(section, "value")?;
    match text_or(section, "placement", "header")?.as_str() {
        "header" => {
            let lowercase = key.to_ascii_lowercase();
            if REMOVED_HEADERS.contains(&lowercase.as_str()) {
                return Err(error::invalid_field("auth.key"));
            }
            let name = HeaderName::from_bytes(key.as_bytes())
                .map_err(|_| error::invalid_field("auth.key"))?;
            let value = sensitive_value(&key, &value)?;
            Ok(Some(Authentication::Header { name, value }))
        }
        "query" => Ok(Some(Authentication::Query { name: key, value })),
        _ => Err(error::invalid_field("auth.placement")),
    }
}

/// The `Authorization` header with a sensitive value.
fn authorization(value: &str) -> Result<Authentication, CoreError> {
    Ok(Authentication::Header {
        name: hyper::header::AUTHORIZATION,
        value: sensitive_value("Authorization", value)?,
    })
}

/// Builds a header value and marks it sensitive, so that `hyper` never logs it.
fn sensitive_value(name: &str, value: &str) -> Result<HeaderValue, CoreError> {
    let mut value = HeaderValue::from_str(value).map_err(|_| error::invalid_header_value(name))?;
    value.set_sensitive(true);
    Ok(value)
}

/// The text of a field. A missing or empty field counts as empty text.
fn text(section: &Node, field: &str) -> Result<String, CoreError> {
    text_or(section, field, "")
}

/// The text of a field, or the default when the field is missing or null.
fn text_or(section: &Node, field: &str, default: &str) -> Result<String, CoreError> {
    match section.get(field) {
        None => Ok(default.to_owned()),
        Some(node) if node.is_null() => Ok(default.to_owned()),
        Some(node) => node
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| error::invalid_field(&format!("auth.{field}"))),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use apiman_core::yaml::parse::parse;

    use super::*;

    fn section(text: &str) -> Node {
        parse(text, Path::new("auth.yml")).unwrap().node
    }

    fn outcome(text: &str) -> Result<Option<Authentication>, CoreError> {
        from_section(Some(&section(text)))
    }

    fn key_of(result: Result<Option<Authentication>, CoreError>) -> &'static str {
        result.unwrap_err().key()
    }

    #[test]
    fn missing_section_means_no_authentication() {
        assert!(from_section(None).unwrap().is_none());
    }

    #[test]
    fn basic_sends_the_encoded_pair_as_sensitive_header() {
        let auth = outcome("type: basic\nusername: alice\npassword: s3cret\n")
            .unwrap()
            .unwrap();
        let Authentication::Header { name, value } = auth else {
            panic!("expected a header");
        };
        assert_eq!(name, hyper::header::AUTHORIZATION);
        assert_eq!(value.to_str().unwrap(), "Basic YWxpY2U6czNjcmV0");
        assert!(value.is_sensitive());
    }

    #[test]
    fn only_a_basic_password_gives_encoded_credentials() {
        let encoded = |text: &str| encoded_credentials(Some(&section(text)));
        assert_eq!(
            encoded("type: basic\nusername: alice\npassword: s3cret\n").as_deref(),
            Some("YWxpY2U6czNjcmV0")
        );
        assert_eq!(encoded("type: basic\nusername: alice\n"), None);
        assert_eq!(encoded("type: bearer\ntoken: t\n"), None);
        assert_eq!(encoded_credentials(None), None);
    }

    #[test]
    fn basic_treats_missing_fields_as_empty() {
        let auth = outcome("type: basic\n").unwrap().unwrap();
        let Authentication::Header { value, .. } = auth else {
            panic!("expected a header");
        };
        assert_eq!(value.to_str().unwrap(), "Basic Og==");
    }

    #[test]
    fn bearer_needs_a_token() {
        let auth = outcome("type: bearer\ntoken: abc\n").unwrap().unwrap();
        let Authentication::Header { value, .. } = auth else {
            panic!("expected a header");
        };
        assert_eq!(value.to_str().unwrap(), "Bearer abc");
        assert_eq!(
            key_of(outcome("type: bearer\n")),
            "error.http.auth_field_missing"
        );
        assert_eq!(
            key_of(outcome("type: bearer\ntoken: ''\n")),
            "error.http.auth_field_missing"
        );
    }

    #[test]
    fn apikey_defaults_to_a_header() {
        let auth = outcome("type: apikey\nkey: X-Key\nvalue: v1\n")
            .unwrap()
            .unwrap();
        let Authentication::Header { name, value } = auth else {
            panic!("expected a header");
        };
        assert_eq!(name.as_str(), "x-key");
        assert_eq!(value.to_str().unwrap(), "v1");
    }

    #[test]
    fn apikey_query_placement_gives_a_pair() {
        let auth = outcome("type: apikey\nkey: api_key\nvalue: v1\nplacement: query\n")
            .unwrap()
            .unwrap();
        assert_eq!(
            auth,
            Authentication::Query {
                name: "api_key".to_owned(),
                value: "v1".to_owned(),
            }
        );
    }

    #[test]
    fn apikey_rejects_an_invalid_placement_and_removed_headers() {
        assert_eq!(
            key_of(outcome("type: apikey\nkey: k\nplacement: cookie\n")),
            "error.http.invalid_field"
        );
        assert_eq!(
            key_of(outcome("type: apikey\nkey: Content-Length\n")),
            "error.http.invalid_field"
        );
        assert_eq!(
            key_of(outcome("type: apikey\n")),
            "error.http.auth_field_missing"
        );
    }

    #[test]
    fn other_types_are_unsupported() {
        assert_eq!(
            key_of(outcome("type: digest\n")),
            "error.http.unsupported_auth"
        );
        assert_eq!(
            key_of(outcome("type: inherit\n")),
            "error.http.unsupported_auth"
        );
        assert_eq!(key_of(outcome("username: x\n")), "error.http.invalid_field");
    }

    #[test]
    fn debug_output_hides_values() {
        let auth = outcome("type: bearer\ntoken: s3cret-token\n")
            .unwrap()
            .unwrap();
        assert!(!format!("{auth:?}").contains("s3cret"));
    }
}
