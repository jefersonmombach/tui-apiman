//! Query parameters of an address.

/// The percent-encoded form of a text. Only the unreserved characters of RFC 3986 stay, so the
/// result is correct in a query and in form data.
pub fn encode(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            result.push(char::from(byte));
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}

/// The parts of an address: before the query, the query, and the fragment with its sign.
fn split(address: &str) -> (&str, Option<&str>, &str) {
    let (rest, fragment) = address.split_at(address.find('#').unwrap_or(address.len()));
    match rest.split_once('?') {
        Some((base, query)) => (base, Some(query), fragment),
        None => (rest, None, fragment),
    }
}

/// Adds query parameters to an address. The existing parameters and the fragment stay.
pub fn add_query(address: &str, pairs: &[(&str, &str)]) -> String {
    let (base, query, fragment) = split(address);
    let existing = query.into_iter().flat_map(|query| query.split('&'));
    let parts: Vec<String> = existing
        .filter(|pair| !pair.is_empty())
        .map(str::to_owned)
        .chain(
            pairs
                .iter()
                .map(|(name, value)| format!("{}={}", encode(name), encode(value))),
        )
        .collect();
    join(base, &parts, fragment)
}

fn join(base: &str, parts: &[String], fragment: &str) -> String {
    if parts.is_empty() {
        format!("{base}{fragment}")
    } else {
        format!("{base}?{}{fragment}", parts.join("&"))
    }
}

/// The decoded pairs of a query. A sign `+` is a space. A pair without `=` has an empty value.
pub fn query_pairs(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(name), decode(value))
        })
        .collect()
}

/// Removes each query parameter with this name. The comparison uses the decoded names.
pub fn remove_query(address: &str, name: &str) -> String {
    let (base, query, fragment) = split(address);
    let Some(query) = query else {
        return address.to_owned();
    };
    let named = |pair: &&str| decode(pair.split_once('=').map_or(*pair, |(name, _)| name)) == name;
    if !query.split('&').any(|pair| named(&pair)) {
        return address.to_owned();
    }
    let parts: Vec<String> = query
        .split('&')
        .filter(|pair| !named(pair))
        .map(str::to_owned)
        .collect();
    join(base, &parts, fragment)
}

/// The host of an address without encryption on a different computer (FR-023). An encrypted
/// address and an address of this computer give `None`.
pub fn insecure_host(address: &str) -> Option<&str> {
    let (scheme, rest) = address.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = &rest[..rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len())];
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = match host.strip_prefix('[').and_then(|host| host.split_once(']')) {
        Some((host, _)) => host,
        None => host.split(':').next().unwrap_or_default(),
    };
    let local = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    (!local).then_some(host)
}

/// The text of a query part. An incorrect escape stays as it is.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let digit = |index: usize| {
        bytes
            .get(index)
            .and_then(|byte| char::from(*byte).to_digit(16))
    };
    let mut result = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match (bytes[index], digit(index + 1), digit(index + 2)) {
            (b'%', Some(high), Some(low)) => {
                result.push((high * 16 + low) as u8);
                index += 2;
            }
            (b'+', ..) => result.push(b' '),
            (byte, ..) => result.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

/// The value of a `Basic` header after its scheme name. It is a secret.
pub fn basic_credentials(username: &str, password: &str) -> String {
    use base64::prelude::{BASE64_STANDARD, Engine as _};
    BASE64_STANDARD.encode(format!("{username}:{password}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_insecure_host_is_on_a_different_computer() {
        for (address, host) in [
            ("http://id.example/token", Some("id.example")),
            ("HTTP://user:pw@id.example:8080?x", Some("id.example")),
            ("http://[2001:db8::1]:80/", Some("2001:db8::1")),
            ("http://localhost.example/", Some("localhost.example")),
            ("http://localhost:1/", None),
            ("http://127.0.0.9/", None),
            ("http://[::1]/", None),
            ("https://id.example/", None),
        ] {
            assert_eq!(insecure_host(address), host, "{address}");
        }
    }

    #[test]
    fn encodes_each_reserved_character() {
        assert_eq!(encode("a b+c&d=é~"), "a%20b%2Bc%26d%3D%C3%A9~");
    }

    #[test]
    fn new_parameters_follow_the_existing_ones_and_the_fragment_stays() {
        let pairs = [("scope", "read write"), ("x", "1&2")];
        assert_eq!(
            add_query("https://idp/a?tenant=1#top", &pairs),
            "https://idp/a?tenant=1&scope=read%20write&x=1%262#top"
        );
        assert_eq!(
            add_query("https://idp/a", &pairs),
            "https://idp/a?scope=read%20write&x=1%262"
        );
        // An empty query adds no empty parameter.
        assert_eq!(
            add_query("https://idp/a?", &[("b", "")]),
            "https://idp/a?b="
        );
        assert_eq!(add_query("https://idp/a#f?x=1", &[]), "https://idp/a#f?x=1");
    }

    #[test]
    fn pairs_are_decoded() {
        let pairs = query_pairs("code=a%2Bb&state=x+y&&flag&bad=%zz%4&e=%C3%A9");
        let expected = [
            ("code", "a+b"),
            ("state", "x y"),
            ("flag", ""),
            ("bad", "%zz%4"),
            ("e", "é"),
        ];
        assert_eq!(pairs.len(), expected.len());
        for (pair, (name, value)) in pairs.iter().zip(expected) {
            assert_eq!((pair.0.as_str(), pair.1.as_str()), (name, value));
        }
    }

    #[test]
    fn removes_each_pair_with_the_name() {
        assert_eq!(
            remove_query("http://a/b?token=1&x=2&to%6Ben=3#f", "token"),
            "http://a/b?x=2#f"
        );
        assert_eq!(remove_query("http://a/b?token#f", "token"), "http://a/b#f");
        // Nothing else changes, also not an unusual query.
        for address in ["http://a/b", "http://a/b?&x", "http://a/b?Token=1"] {
            assert_eq!(remove_query(address, "token"), address);
        }
    }

    #[test]
    fn basic_credentials_have_the_standard_encoding() {
        assert_eq!(basic_credentials("user", "pass?>"), "dXNlcjpwYXNzPz4=");
    }
}
