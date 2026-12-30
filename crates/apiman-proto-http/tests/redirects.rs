//! Redirect and cookie tests (SC-010).

mod support;

use std::fs;
use std::sync::{Arc, OnceLock};

use apiman_proto_http::HttpExecutor;
use support::{
    Canned, Pki, Recorded, block_on, request, send, send_in_collection, start, start_tls,
};
use tempfile::TempDir;

/// A response that redirects to `location` with `status`.
fn redirect_to(status: u16, location: &str) -> Canned {
    Canned {
        status,
        headers: vec![("Location".to_owned(), location.to_owned())],
        body: Vec::new(),
    }
}

fn at(port: u16, path: &str) -> String {
    format!("http://127.0.0.1:{port}{path}")
}

/// The request text for a URL, with optional extra YAML lines.
fn get(url: &str, extra: &str) -> String {
    format!("method: GET\nurl: \"{url}\"\n{extra}")
}

#[test]
fn each_redirect_status_follows_the_table_for_each_method() {
    block_on(async {
        for status in [301_u16, 302, 303, 307, 308] {
            for method in ["GET", "POST", "HEAD"] {
                let mock = start(move |recorded: &Recorded| {
                    if recorded.target == "/start" {
                        redirect_to(status, "/landing")
                    } else {
                        Canned::new(200, "landed")
                    }
                })
                .await;
                let text = format!(
                    "method: {method}\nurl: \"{}\"\nbody:\n  type: text\n  data: payload\n",
                    mock.url("/start")
                );
                let response = send(&HttpExecutor::new(), &request(&text)).await.unwrap();
                assert_eq!(response.status, 200, "{status} {method}");
                let seen = mock.requests();
                assert_eq!(seen.len(), 2, "{status} {method}");
                assert_eq!(seen[0].method, method);

                // The expected method and body, written from the table of the data model.
                let (expected_method, expected_body): (&str, &[u8]) = match (status, method) {
                    (301 | 302, "POST") => ("GET", b""),
                    (303, "HEAD") => ("HEAD", b""),
                    (303, _) => ("GET", b""),
                    _ => (method, b"payload"),
                };
                assert_eq!(seen[1].method, expected_method, "{status} {method}");
                assert_eq!(seen[1].body, expected_body, "{status} {method}");
            }
        }
    });
}

#[test]
fn a_307_redirect_sends_the_file_again() {
    block_on(async {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("upload.bin"), b"file bytes").unwrap();
        let mock = start(|recorded: &Recorded| {
            if recorded.target == "/start" {
                redirect_to(307, "/landing")
            } else {
                Canned::new(200, "landed")
            }
        })
        .await;
        let text = format!(
            "method: POST\nurl: \"{}\"\nbody:\n  type: file\n  data:\n    - filePath: upload.bin\n      contentType: application/octet-stream\n      selected: true\n",
            mock.url("/start")
        );
        let response = send_in_collection(&HttpExecutor::new(), &request(&text), dir.path())
            .await
            .unwrap();
        assert_eq!(response.status, 200);
        let seen = mock.requests();
        assert_eq!(seen[0].body, b"file bytes");
        assert_eq!(seen[1].body, b"file bytes");
    });
}

#[test]
fn a_limit_of_zero_returns_the_redirect() {
    block_on(async {
        let mock = start(|_| redirect_to(302, "/landing")).await;
        let text = get(&mock.url("/start"), "options:\n  max_redirects: 0\n");
        let response = send(&HttpExecutor::new(), &request(&text)).await.unwrap();
        assert_eq!(response.status, 302);
        assert_eq!(mock.requests().len(), 1);
    });
}

#[test]
fn a_limit_of_one_stops_at_the_second_redirect() {
    block_on(async {
        let mock = start(|recorded: &Recorded| match recorded.target.as_str() {
            "/start" => redirect_to(302, "/hop"),
            "/hop" => redirect_to(302, "/landing"),
            _ => Canned::new(200, "landed"),
        })
        .await;
        let one = get(&mock.url("/start"), "options:\n  max_redirects: 1\n");
        let error = send(&HttpExecutor::new(), &request(&one))
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.http.redirect_limit");
        let two = get(&mock.url("/start"), "options:\n  max_redirects: 2\n");
        let response = send(&HttpExecutor::new(), &request(&two)).await.unwrap();
        assert_eq!(response.status, 200);
    });
}

#[test]
fn a_redirect_loop_ends_at_the_limit() {
    block_on(async {
        let mock = start(|_| redirect_to(302, "/loop")).await;
        let text = get(&mock.url("/loop"), "options:\n  max_redirects: 5\n");
        let error = send(&HttpExecutor::new(), &request(&text))
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.http.redirect_limit");
        assert_eq!(
            mock.requests().len(),
            6,
            "the first request and five redirects"
        );
    });
}

#[test]
fn a_missing_location_returns_the_response() {
    block_on(async {
        let mock = start(|_| Canned::new(302, "no location")).await;
        let response = send(
            &HttpExecutor::new(),
            &request(&get(&mock.url("/start"), "")),
        )
        .await
        .unwrap();
        assert_eq!(response.status, 302);
        assert_eq!(mock.requests().len(), 1);
    });
}

#[test]
fn an_invalid_location_is_an_error() {
    block_on(async {
        let mock = start(|_| redirect_to(302, "http://[::1")).await;
        let error = send(
            &HttpExecutor::new(),
            &request(&get(&mock.url("/start"), "")),
        )
        .await
        .unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_redirect");
    });
}

#[test]
fn an_ftp_location_is_an_error() {
    block_on(async {
        let mock = start(|_| redirect_to(302, "ftp://127.0.0.1/file")).await;
        let error = send(
            &HttpExecutor::new(),
            &request(&get(&mock.url("/start"), "")),
        )
        .await
        .unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_scheme");
    });
}

#[test]
fn a_cross_origin_redirect_removes_the_first_origin_headers() {
    block_on(async {
        let other = start(|_| Canned::new(200, "other")).await;
        let other_port = other.address.port();
        let origin = start(move |recorded: &Recorded| {
            if recorded.target == "/start" {
                redirect_to(302, &at(other_port, "/landing"))
            } else {
                Canned::new(200, "origin")
            }
        })
        .await;
        let text = format!(
            "method: GET\nurl: \"{}\"\nheaders:\n  - name: Cookie\n    value: a=1\n  - name: X-API-Key\n    value: k1\n  - name: Api-Key\n    value: k2\n  - name: Authorization\n    value: Basic eHl6\n  - name: X-Keep\n    value: kept\nauth:\n  type: apikey\n  key: X-Token\n  value: t1\n  placement: header\n",
            origin.url("/start")
        );
        let response = send(&HttpExecutor::new(), &request(&text)).await.unwrap();
        assert_eq!(response.status, 200);

        let first = origin.requests();
        assert_eq!(
            first[0].header("x-token"),
            Some("t1"),
            "the first hop sends the key"
        );
        let landed = other.requests();
        assert_eq!(landed.len(), 1);
        for name in ["authorization", "cookie", "x-api-key", "api-key", "x-token"] {
            assert_eq!(
                landed[0].header(name),
                None,
                "{name} must not reach another origin"
            );
        }
        assert_eq!(landed[0].header("x-keep"), Some("kept"));
    });
}

#[test]
fn a_redirect_back_to_the_first_origin_does_not_restore_the_headers() {
    block_on(async {
        let first_port = Arc::new(OnceLock::<u16>::new());
        let second = {
            let first_port = Arc::clone(&first_port);
            start(move |recorded: &Recorded| {
                if recorded.target == "/bounce" {
                    redirect_to(302, &at(*first_port.get().unwrap(), "/final"))
                } else {
                    Canned::new(200, "second")
                }
            })
            .await
        };
        let second_port = second.address.port();
        let first = start(move |recorded: &Recorded| {
            if recorded.target == "/start" {
                redirect_to(302, &at(second_port, "/bounce"))
            } else {
                Canned::new(200, "first")
            }
        })
        .await;
        first_port.set(first.address.port()).unwrap();

        let text = format!(
            "method: GET\nurl: \"{}\"\nheaders:\n  - name: Authorization\n    value: Basic eHl6\n",
            first.url("/start")
        );
        let response = send(&HttpExecutor::new(), &request(&text)).await.unwrap();
        assert_eq!(response.status, 200);
        let back = first.requests();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].header("authorization"), Some("Basic eHl6"));
        assert_eq!(back[1].target, "/final");
        assert_eq!(back[1].header("authorization"), None);
    });
}

#[test]
fn a_redirect_to_another_host_sends_no_client_certificate() {
    block_on(async {
        let dir = TempDir::new().unwrap();
        let pki = Pki::new();
        pki.write(dir.path());
        let second = start_tls(&pki, Some(vec![pki.client_root()]), |_| {
            Canned::new(200, "second")
        })
        .await;
        let second_port = second.address.port();
        let first = start_tls(
            &pki,
            Some(vec![pki.client_root()]),
            move |recorded: &Recorded| {
                if recorded.target == "/start" {
                    redirect_to(302, &format!("https://127.0.0.1:{second_port}/secure"))
                } else {
                    Canned::new(200, "first")
                }
            },
        )
        .await;
        let text = format!(
            "method: GET\nurl: \"https://localhost:{}/start\"\noptions:\n  use_default_trust_store: false\n  ca_path: server.pem\n  client_certificates:\n    - domain: localhost\n      certificate: client.pem\n      private_key: client.key\n",
            first.address.port()
        );
        let result = send_in_collection(&HttpExecutor::new(), &request(&text), dir.path()).await;
        assert!(result.is_err(), "the second host refuses the handshake");
        assert!(
            second.requests().is_empty(),
            "no request reaches the second host"
        );
        assert_eq!(first.requests().len(), 1);
    });
}

#[test]
fn cookies_are_sent_only_when_the_jar_is_on() {
    block_on(async {
        let mock = start(|recorded: &Recorded| {
            if recorded.target == "/set" {
                Canned {
                    status: 200,
                    headers: vec![("Set-Cookie".to_owned(), "sid=1; Path=/".to_owned())],
                    body: Vec::new(),
                }
            } else {
                Canned::new(200, "ok")
            }
        })
        .await;
        let executor = HttpExecutor::new();
        send(&executor, &request(&get(&mock.url("/set"), "")))
            .await
            .unwrap();
        send(&executor, &request(&get(&mock.url("/check"), "")))
            .await
            .unwrap();
        assert_eq!(mock.requests()[1].header("cookie"), Some("sid=1"));

        let off = HttpExecutor::new();
        let text = |path: &str| get(&mock.url(path), "options:\n  use_cookie_jar: false\n");
        send(&off, &request(&text("/set"))).await.unwrap();
        send(&off, &request(&text("/check"))).await.unwrap();
        // The four requests are: set and check with the jar on, then set and check with it off.
        let seen = mock.requests();
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[3].target, "/check");
        assert_eq!(seen[3].header("cookie"), None);
    });
}

#[test]
fn two_executors_do_not_share_cookies() {
    block_on(async {
        let mock = start(|recorded: &Recorded| {
            if recorded.target == "/set" {
                Canned {
                    status: 200,
                    headers: vec![("Set-Cookie".to_owned(), "sid=1; Path=/".to_owned())],
                    body: Vec::new(),
                }
            } else {
                Canned::new(200, "ok")
            }
        })
        .await;
        send(&HttpExecutor::new(), &request(&get(&mock.url("/set"), "")))
            .await
            .unwrap();
        send(
            &HttpExecutor::new(),
            &request(&get(&mock.url("/check"), "")),
        )
        .await
        .unwrap();
        assert_eq!(mock.requests()[1].header("cookie"), None);
    });
}

#[test]
fn a_cross_origin_redirect_sends_only_the_cookies_that_match_the_new_host() {
    block_on(async {
        let same_host = start(|_| Canned::new(200, "same host")).await;
        let other_host = start(|_| Canned::new(200, "other host")).await;
        let same_port = same_host.address.port();
        let other_port = other_host.address.port();
        let origin = start(move |recorded: &Recorded| match recorded.target.as_str() {
            "/set" => Canned {
                status: 200,
                headers: vec![("Set-Cookie".to_owned(), "sid=1; Path=/".to_owned())],
                body: Vec::new(),
            },
            "/to-same-host" => redirect_to(302, &at(same_port, "/landing")),
            "/to-other-host" => redirect_to(302, &format!("http://localhost:{other_port}/landing")),
            _ => Canned::new(200, "origin"),
        })
        .await;
        let executor = HttpExecutor::new();
        send(&executor, &request(&get(&origin.url("/set"), "")))
            .await
            .unwrap();
        send(&executor, &request(&get(&origin.url("/to-same-host"), "")))
            .await
            .unwrap();
        send(&executor, &request(&get(&origin.url("/to-other-host"), "")))
            .await
            .unwrap();
        assert_eq!(same_host.requests()[0].header("cookie"), Some("sid=1"));
        assert_eq!(other_host.requests()[0].header("cookie"), None);
    });
}

#[test]
fn the_caller_cookie_wins_over_the_jar_for_the_same_name() {
    block_on(async {
        let mock = start(|recorded: &Recorded| {
            if recorded.target == "/set" {
                Canned {
                    status: 200,
                    headers: vec![
                        ("Set-Cookie".to_owned(), "sid=stored; Path=/".to_owned()),
                        ("Set-Cookie".to_owned(), "theme=dark; Path=/".to_owned()),
                    ],
                    body: Vec::new(),
                }
            } else {
                Canned::new(200, "ok")
            }
        })
        .await;
        let executor = HttpExecutor::new();
        send(&executor, &request(&get(&mock.url("/set"), "")))
            .await
            .unwrap();
        let text = get(
            &mock.url("/check"),
            "headers:\n  - name: Cookie\n    value: sid=caller; lang=fr\n",
        );
        send(&executor, &request(&text)).await.unwrap();
        assert_eq!(
            mock.requests()[1].header("cookie"),
            Some("sid=caller; lang=fr; theme=dark")
        );
    });
}

#[test]
fn every_caller_cookie_header_joins_the_jar_cookies() {
    block_on(async {
        let mock = start(|recorded: &Recorded| {
            if recorded.target == "/set" {
                Canned {
                    status: 200,
                    headers: vec![("Set-Cookie".to_owned(), "sid=1; Path=/".to_owned())],
                    body: Vec::new(),
                }
            } else {
                Canned::new(200, "ok")
            }
        })
        .await;
        let executor = HttpExecutor::new();
        send(&executor, &request(&get(&mock.url("/set"), "")))
            .await
            .unwrap();
        let text = get(
            &mock.url("/check"),
            "headers:\n  - name: Cookie\n    value: a=1\n  - name: Cookie\n    value: b=2\n",
        );
        send(&executor, &request(&text)).await.unwrap();
        assert_eq!(mock.requests()[1].header("cookie"), Some("a=1; b=2; sid=1"));
    });
}
