//! The callback address, the request of the browser, and the response page (R12). This module
//! only reads and creates bytes. It opens no socket.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::{AuthError, is_web_address};

/// The callback address when the configuration has none (FR-049).
pub const DEFAULT_CALLBACK: &str = "http://127.0.0.1:8765/callback";

/// Where the identity provider sends the browser after the sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallbackAddress {
    /// This computer. The workspace can receive the callback.
    Local {
        hosts: Vec<IpAddr>,
        port: u16,
        path: String,
    },
    /// All other addresses. The user must paste the callback.
    External,
}

/// What the start of a browser request means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    /// The head of the request is not complete.
    Incomplete,
    /// A `GET` request to the callback path. The query is not decoded.
    Callback { query: String },
    /// A different path, a different method, or damaged data.
    Unrelated,
}

/// The status of the response page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageStatus {
    Ok,
    BadRequest,
    NotFound,
}

/// Reads a callback address. Only `http` with one of the three loopback hosts is local.
pub fn parse_address(text: &str) -> Result<CallbackAddress, AuthError> {
    let invalid = || AuthError::InvalidAddress {
        field: "callbackUrl".to_owned(),
    };
    if !is_web_address(text) {
        return Err(invalid());
    }
    let (scheme, rest) = text.split_once("://").ok_or_else(invalid)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, target) = rest.split_at(end);
    // An IPv6 host is between brackets, so its colons do not start a port.
    let host_end = authority.find(']').map_or(0, |index| index + 1);
    let (host, port) = match authority[host_end..].find(':') {
        Some(index) => {
            let (host, port) = authority.split_at(host_end + index);
            (host, Some(&port[1..]))
        }
        None => (authority, None),
    };
    if host.is_empty() {
        return Err(invalid());
    }
    let (v4, v6) = (Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into());
    let hosts = match host.to_ascii_lowercase().as_str() {
        "127.0.0.1" => vec![v4],
        "[::1]" => vec![v6],
        // Some systems try the IPv6 address first.
        "localhost" => vec![v4, v6],
        _ => return Ok(CallbackAddress::External),
    };
    if !scheme.eq_ignore_ascii_case("http") {
        return Ok(CallbackAddress::External);
    }
    let port = match port {
        None | Some("") => 80,
        Some(port) => port
            .parse()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(invalid)?,
    };
    let path = target.split(['?', '#']).next().unwrap_or_default();
    Ok(CallbackAddress::Local {
        hosts,
        port,
        path: if path.is_empty() { "/" } else { path }.to_owned(),
    })
}

/// Reads the first line of a request. The answer comes after the full head, because a browser can
/// lose a response that comes before the end of its request.
pub fn read_request(bytes: &[u8], path: &str) -> Incoming {
    let line_end = bytes.iter().position(|byte| *byte == b'\n');
    let line = &bytes[..line_end.unwrap_or(bytes.len())];
    if line
        .iter()
        .any(|byte| !(0x20..0x7f).contains(byte) && *byte != b'\r')
    {
        return Incoming::Unrelated;
    }
    let complete = [b"\r\n\r\n".as_slice(), b"\n\n"]
        .iter()
        .any(|end| bytes.windows(end.len()).any(|part| part == *end));
    if line_end.is_none() || !complete {
        return Incoming::Incomplete;
    }
    let line = String::from_utf8_lossy(line);
    let mut parts = line.trim_end().split(' ');
    let (Some("GET"), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Incoming::Unrelated;
    };
    let (target_path, query) = target.split_once('?').unwrap_or((target, ""));
    if target_path != path || !version.starts_with("HTTP/1.") {
        return Incoming::Unrelated;
    }
    Incoming::Callback {
        query: query.to_owned(),
    }
}

fn escape_html(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' => result.push_str("&quot;"),
            '\'' => result.push_str("&#39;"),
            other => result.push(other),
        }
    }
    result
}

/// The full response for the browser. It escapes the text.
///
/// The caller gives only translated text. The page must contain no part of the request (FR-055).
pub fn page(status: PageStatus, title: &str, text: &str) -> Vec<u8> {
    let status = match status {
        PageStatus::Ok => "200 OK",
        PageStatus::BadRequest => "400 Bad Request",
        PageStatus::NotFound => "404 Not Found",
    };
    let (title, text) = (escape_html(title), escape_html(text));
    let body = format!(
        "<!DOCTYPE html>\n<html>\n<head><meta charset=\"utf-8\"><title>{title}</title></head>\n\
         <body><h1>{title}</h1><p>{text}</p></body>\n</html>\n"
    );
    format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(text: &str) -> (Vec<String>, u16, String) {
        match parse_address(text) {
            Ok(CallbackAddress::Local { hosts, port, path }) => {
                (hosts.iter().map(ToString::to_string).collect(), port, path)
            }
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn only_loopback_addresses_are_local() {
        let hosts = |list: &[&str]| list.iter().map(|host| (*host).to_owned()).collect();
        assert_eq!(
            local(DEFAULT_CALLBACK),
            (hosts(&["127.0.0.1"]), 8765, "/callback".into())
        );
        assert_eq!(
            local("http://[::1]:9000/a/b?x=1"),
            (hosts(&["::1"]), 9000, "/a/b".into())
        );
        assert_eq!(
            local("HTTP://LocalHost"),
            (hosts(&["127.0.0.1", "::1"]), 80, "/".into())
        );
        for text in [
            "https://127.0.0.1:8765/callback",
            "http://127.0.0.2/callback",
            "http://0.0.0.0:8765/callback",
            "http://app.example/callback",
            "http://127.0.0.1.evil.example/callback",
            "http://localhost@evil.example/callback",
        ] {
            assert_eq!(parse_address(text), Ok(CallbackAddress::External), "{text}");
        }
        for text in [
            "",
            "127.0.0.1:8765",
            "http://",
            "http://127.0.0.1:0/",
            "http://localhost:99999/",
            "myapp://callback",
        ] {
            let error = parse_address(text).unwrap_err();
            assert_eq!(error.key(), "error.oauth2.invalid_address", "{text}");
        }
    }

    #[test]
    fn only_a_get_request_to_the_path_is_a_callback() {
        let read = |text: &str| read_request(text.as_bytes(), "/callback");
        let end = "HTTP/1.1\r\nHost: a\r\n\r\n";
        assert_eq!(
            read(&format!("GET /callback?code=a&state=b {end}")),
            Incoming::Callback {
                query: "code=a&state=b".into()
            }
        );
        assert_eq!(
            read(&format!("GET /callback {end}")),
            Incoming::Callback {
                query: String::new()
            }
        );
        for text in [
            format!("GET /favicon.ico {end}"),
            format!("GET /callback/x?code=a {end}"),
            format!("POST /callback?code=a {end}"),
            format!("GET http://127.0.0.1/callback?code=a {end}"),
            "GET /callback\r\n\r\n".to_owned(),
            "\r\n\r\n".to_owned(),
        ] {
            assert_eq!(read(&text), Incoming::Unrelated, "{text:?}");
        }
    }

    #[test]
    fn an_incomplete_request_is_not_an_answer() {
        for text in [
            "",
            "GET /callb",
            "GET /callback?code=a HTTP/1.1\r\nHost: a\r\n",
        ] {
            assert_eq!(
                read_request(text.as_bytes(), "/callback"),
                Incoming::Incomplete,
                "{text:?}"
            );
        }
        // Damaged data gets an answer at once, for example the start of a TLS connection.
        assert_eq!(
            read_request(&[0x16, 0x03, 0x01], "/callback"),
            Incoming::Unrelated
        );
        let long = vec![b'a'; 20_000];
        assert_eq!(read_request(&long, "/callback"), Incoming::Incomplete);
    }

    #[test]
    fn the_page_escapes_its_text_and_has_the_headers() {
        let bytes = page(PageStatus::BadRequest, "A <b>", "\"x\" & 'é'");
        let text = String::from_utf8(bytes).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("HTTP/1.1 400 Bad Request\r\n"));
        for header in [
            "Content-Type: text/html; charset=utf-8",
            "Cache-Control: no-store",
            "Connection: close",
            "Referrer-Policy: no-referrer",
            "Content-Security-Policy: default-src 'none'",
        ] {
            assert!(head.contains(header), "{header}");
        }
        assert!(head.contains(&format!("Content-Length: {}", body.len())));
        assert!(body.contains("<h1>A &lt;b&gt;</h1>"));
        assert!(body.contains("&quot;x&quot; &amp; &#39;é&#39;"));
    }
}
