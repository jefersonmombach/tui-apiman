//! URL checks, path parameters, and query parameters.
//!
//! The steps follow the URL sequence of `contracts/http-payload.md`.

use apiman_core::error::CoreError;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use url::Url;

use crate::error;

/// Keeps the unreserved characters of RFC 3986. The encoder changes all others.
const PATH_VALUE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// A name and a value of a parameter or a header.
pub type Pair = (String, String);

/// Builds the checked URL of a request from its raw text and its enabled parameters.
///
/// `path` holds the enabled path parameters and `query` the enabled query parameters.
pub fn build_url(raw: &str, path: &[Pair], query: &[Pair]) -> Result<Url, CoreError> {
    if !raw.contains("://") {
        return Err(error::missing_scheme());
    }
    let substituted = replace_path_parameters(raw, path)?;
    check_scheme_text(&substituted)?;
    let mut url = Url::parse(&substituted).map_err(|_| error::invalid_url())?;
    check_scheme(url.scheme())?;
    url.set_fragment(None);
    if !url.username().is_empty() || url.password().is_some() {
        return Err(error::url_credentials());
    }
    add_missing_query_pairs(&mut url, query);
    Ok(url)
}

/// Replaces each path segment `:name` that has an enabled parameter.
///
/// The replacement uses a full segment only. The authority part is never changed.
fn replace_path_parameters(raw: &str, path: &[Pair]) -> Result<String, CoreError> {
    let Some(after_scheme) = raw.find("://").map(|index| index + 3) else {
        return Ok(raw.to_owned());
    };
    // The authority ends at the first '/', '?' or '#'. Only a '/' there starts a path.
    let Some(path_start) = raw[after_scheme..]
        .find(['/', '?', '#'])
        .map(|index| after_scheme + index)
    else {
        return Ok(raw.to_owned());
    };
    if !raw[path_start..].starts_with('/') {
        return Ok(raw.to_owned());
    }
    let path_end = raw[path_start..]
        .find(['?', '#'])
        .map_or(raw.len(), |index| path_start + index);
    let mut output = String::with_capacity(raw.len());
    output.push_str(&raw[..path_start]);
    for (position, segment) in raw[path_start..path_end].split('/').enumerate() {
        if position > 0 {
            output.push('/');
        }
        output.push_str(&replace_segment(segment, path)?);
    }
    output.push_str(&raw[path_end..]);
    Ok(output)
}

fn replace_segment(segment: &str, path: &[Pair]) -> Result<String, CoreError> {
    let Some(name) = segment.strip_prefix(':') else {
        return Ok(segment.to_owned());
    };
    let Some((_, value)) = path.iter().find(|(key, _)| key == name) else {
        return Ok(segment.to_owned());
    };
    if value == "." || value == ".." {
        return Err(error::path_parameter(name));
    }
    Ok(utf8_percent_encode(value, PATH_VALUE).to_string())
}

/// Checks that the scheme text has only the allowed characters.
fn check_scheme_text(raw: &str) -> Result<(), CoreError> {
    let Some(index) = raw.find("://") else {
        return Err(error::missing_scheme());
    };
    let scheme = &raw[..index];
    let valid = !scheme.is_empty()
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'));
    if valid {
        Ok(())
    } else {
        Err(error::invalid_url())
    }
}

/// Checks that the scheme of a parsed URL is `http` or `https`.
pub fn check_scheme(scheme: &str) -> Result<(), CoreError> {
    match scheme {
        "http" | "https" => Ok(()),
        other => Err(error::invalid_scheme(other)),
    }
}

/// Appends one query pair, as step 7 of the URL sequence does.
pub fn push_query(url: &mut Url, name: &str, value: &str) {
    url.query_pairs_mut().append_pair(name, value);
}

/// Adds each query pair that has no equal pair in the URL yet.
///
/// Each pair of the URL matches at most one entry. The added entries keep their order.
fn add_missing_query_pairs(url: &mut Url, query: &[Pair]) {
    let mut existing: Vec<Pair> = url
        .query_pairs()
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    let missing: Vec<&Pair> = query
        .iter()
        .filter(
            |entry| match existing.iter().position(|pair| pair == *entry) {
                Some(index) => {
                    existing.remove(index);
                    false
                }
                None => true,
            },
        )
        .collect();
    if missing.is_empty() {
        return;
    }
    let mut writer = url.query_pairs_mut();
    for (name, value) in missing {
        writer.append_pair(name, value);
    }
}

/// True when two URLs have the same scheme, host, and port.
#[cfg_attr(not(test), expect(dead_code, reason = "used by the redirect rules"))]
pub fn same_origin(first: &Url, second: &Url) -> bool {
    first.origin() == second.origin()
}

/// The host name of a URL, without the user name, the password, or the path.
pub fn host_of(url: &Url) -> &str {
    url.host_str().unwrap_or_default()
}

/// The port of a URL, including the default port of its scheme.
pub fn port_of(url: &Url) -> u16 {
    url.port_or_known_default().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(name: &str, value: &str) -> Pair {
        (name.to_owned(), value.to_owned())
    }

    fn key(error: &CoreError) -> &'static str {
        error.key()
    }

    #[test]
    fn missing_scheme_is_rejected() {
        let error = build_url("localhost:3000", &[], &[]).unwrap_err();
        assert_eq!(key(&error), "error.http.missing_scheme");
    }

    #[test]
    fn other_schemes_are_rejected() {
        let error = build_url("ftp://example.test/", &[], &[]).unwrap_err();
        assert_eq!(key(&error), "error.http.invalid_scheme");
        assert_eq!(error.args(), vec![("scheme", "ftp".to_owned())]);
    }

    #[test]
    fn invalid_scheme_characters_are_invalid_urls() {
        let error = build_url("ht_tp://example.test/", &[], &[]).unwrap_err();
        assert_eq!(key(&error), "error.http.invalid_url");
    }

    #[test]
    fn credentials_are_rejected() {
        let error = build_url("http://user:pw@example.test/", &[], &[]).unwrap_err();
        assert_eq!(key(&error), "error.http.url_credentials");
        let error = build_url("http://user@example.test/", &[], &[]).unwrap_err();
        assert_eq!(key(&error), "error.http.url_credentials");
    }

    #[test]
    fn fragment_is_removed() {
        let url = build_url("http://example.test/a#frag", &[], &[]).unwrap();
        assert_eq!(url.as_str(), "http://example.test/a");
    }

    #[test]
    fn path_parameters_replace_whole_segments_only() {
        let path = [pair("id", "a b/c")];
        let url = build_url("http://example.test/users/:id", &path, &[]).unwrap();
        assert_eq!(url.as_str(), "http://example.test/users/a%20b%2Fc");
        let url = build_url("http://example.test/users/x:id", &path, &[]).unwrap();
        assert_eq!(url.as_str(), "http://example.test/users/x:id");
    }

    #[test]
    fn a_colon_name_in_the_query_is_not_a_path_parameter() {
        let path = [pair("id", "7")];
        let url = build_url("https://api.test?next=/:id", &path, &[]).unwrap();
        assert_eq!(url.as_str(), "https://api.test/?next=/:id");
    }

    #[test]
    fn dot_path_parameters_are_rejected() {
        for value in [".", ".."] {
            let path = [pair("id", value)];
            let error = build_url("http://example.test/users/:id", &path, &[]).unwrap_err();
            assert_eq!(key(&error), "error.http.path_parameter");
            assert_eq!(error.args(), vec![("name", "id".to_owned())]);
        }
    }

    #[test]
    fn query_pairs_match_one_entry_each() {
        let query = [pair("a", "1"), pair("a", "1"), pair("b", "2")];
        let url = build_url("http://example.test/?a=1", &[], &query).unwrap();
        let pairs: Vec<Pair> = url
            .query_pairs()
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect();
        assert_eq!(pairs, [pair("a", "1"), pair("a", "1"), pair("b", "2")]);
    }

    #[test]
    fn origins_compare_scheme_host_and_port() {
        let first = Url::parse("http://example.test/a").unwrap();
        assert!(same_origin(
            &first,
            &Url::parse("http://example.test:80/b").unwrap()
        ));
        assert!(!same_origin(
            &first,
            &Url::parse("https://example.test/a").unwrap()
        ));
        assert!(!same_origin(
            &first,
            &Url::parse("http://other.test/a").unwrap()
        ));
        assert!(!same_origin(
            &first,
            &Url::parse("http://example.test:8080/a").unwrap()
        ));
    }

    #[test]
    fn controls_are_encoded_in_path_values() {
        let path = [pair("id", "a\nb")];
        let url = build_url("http://example.test/:id", &path, &[]).unwrap();
        assert_eq!(url.path(), "/a%0Ab");
    }
}
