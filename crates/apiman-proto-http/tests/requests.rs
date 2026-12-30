//! SC-005, SC-006, and SC-016: request methods, payloads, parameters, and connections.

mod support;

use std::fs;
use std::net::Ipv4Addr;

use apiman_core::protocol::ProtocolExecutor;
use apiman_proto_http::HttpExecutor;
use support::{Canned, block_on, request, send, start, start_raw};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Sends the request text and returns the status and the recorded request.
fn exchange(text: &str) -> (u32, support::Recorded) {
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let text = text.replace("{url}", &mock.url("/echo"));
        let response = send(&HttpExecutor::new(), &request(&text)).await.unwrap();
        (response.status, mock.requests().remove(0))
    })
}

fn header_names(recorded: &support::Recorded) -> Vec<&str> {
    recorded
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect()
}

#[test]
fn the_standard_and_a_custom_method_reach_the_server() {
    for method in [
        "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "PURGE",
    ] {
        let (status, recorded) = exchange(&format!("method: {method}\nurl: \"{{url}}\"\n"));
        assert_eq!(status, 200, "{method}");
        assert_eq!(recorded.method, method);
    }
}

#[test]
fn an_invalid_method_sends_no_request() {
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let text = format!("method: 'GE T'\nurl: \"{}\"\n", mock.url("/"));
        let error = send(&HttpExecutor::new(), &request(&text))
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.http.invalid_method");
        assert!(mock.requests().is_empty());
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn json_text_and_xml_bodies_have_their_default_content_types() {
    for (kind, content_type) in [
        ("json", "application/json"),
        ("xml", "application/xml"),
        ("text", "text/plain"),
        ("sparql", "application/sparql-query"),
    ] {
        let (_, recorded) = exchange(&format!(
            "method: POST\nurl: \"{{url}}\"\nbody:\n  type: {kind}\n  data: payload\n"
        ));
        assert_eq!(recorded.body, b"payload", "{kind}");
        assert_eq!(
            recorded.header("content-type"),
            Some(content_type),
            "{kind}"
        );
        assert_eq!(recorded.header("content-length"), Some("7"), "{kind}");
    }
}

#[test]
fn a_caller_content_type_wins_over_the_default() {
    let (_, recorded) = exchange(
        "method: POST\nurl: \"{url}\"\nheaders:\n  - name: Content-Type\n    value: text/x-custom\nbody:\n  type: json\n  data: '{}'\n",
    );
    assert_eq!(recorded.header("content-type"), Some("text/x-custom"));
}

#[test]
fn the_selected_variant_is_sent() {
    let (_, recorded) = exchange(
        "method: POST\nurl: \"{url}\"\nbody:\n  - title: first\n    body:\n      type: text\n      data: one\n  - title: second\n    selected: true\n    body:\n      type: text\n      data: two\n",
    );
    assert_eq!(recorded.body, b"two");
}

#[test]
fn form_fields_are_encoded_and_disabled_fields_are_not_sent() {
    let (_, recorded) = exchange(
        "method: POST\nurl: \"{url}\"\nbody:\n  type: form-urlencoded\n  data:\n    - name: a\n      value: x y\n    - name: off\n      value: z\n      disabled: true\n",
    );
    assert_eq!(recorded.body, b"a=x+y");
    assert_eq!(
        recorded.header("content-type"),
        Some("application/x-www-form-urlencoded")
    );
}

#[test]
fn multipart_text_and_streamed_file_parts_reach_the_server() {
    let base = tempfile::tempdir().unwrap();
    let file = base.path().join("data.bin");
    let content: Vec<u8> = (0..150_000u32).map(|i| (i % 253) as u8).collect();
    fs::write(&file, &content).unwrap();
    let empty = base.path().join("empty.bin");
    fs::write(&empty, b"").unwrap();
    let text = format!(
        "method: POST\nurl: \"{{url}}\"\nbody:\n  type: multipart-form\n  data:\n    - name: field\n      type: text\n      value: hello\n    - name: upload\n      type: file\n      value: {}\n    - name: empty\n      type: file\n      value: {}\n    - name: off\n      type: text\n      value: no\n      disabled: true\n",
        file.display(),
        empty.display()
    );
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let executor = HttpExecutor::with_permitted_paths([base.path().to_path_buf()]);
        let text = text.replace("{url}", &mock.url("/upload"));
        let response = send(&executor, &request(&text)).await.unwrap();
        assert_eq!(response.status, 200);
        let recorded = mock.requests().remove(0);
        let content_type = recorded.header("content-type").unwrap();
        assert!(content_type.starts_with("multipart/form-data; boundary="));
        let boundary = content_type.split("boundary=").nth(1).unwrap();
        let body = String::from_utf8_lossy(&recorded.body);
        assert!(body.contains("name=\"field\"\r\n\r\nhello\r\n"));
        assert!(body.contains("filename=\"data.bin\""));
        assert!(body.contains("name=\"empty\"; filename=\"empty.bin\""));
        assert!(!body.contains("name=\"off\""));
        assert!(body.ends_with(&format!("--{boundary}--\r\n")));
        assert_eq!(
            recorded.header("content-length"),
            Some(recorded.body.len().to_string().as_str())
        );
        let start = recorded
            .body
            .windows(content.len())
            .position(|window| window == content.as_slice());
        assert!(start.is_some(), "the file bytes are in the body");
    });
}

#[test]
fn query_and_path_parameters_are_applied() {
    let text = "method: GET\nurl: \"{url}/users/:id\"\nparams:\n  - name: id\n    value: a b\n    type: path\n  - name: q\n    value: 1\n    type: query\n  - name: q\n    value: 1\n    type: query\n  - name: off\n    value: 2\n    type: query\n    disabled: true\n";
    let (_, recorded) = exchange(text);
    assert_eq!(recorded.target, "/echo/users/a%20b?q=1&q=1");
}

#[test]
fn bad_urls_send_no_request() {
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let cases = [
            ("localhost:3000/x".to_owned(), "error.http.missing_scheme"),
            (
                "ftp://example.test/".to_owned(),
                "error.http.invalid_scheme",
            ),
            (
                "http://user:pw@example.test/".to_owned(),
                "error.http.url_credentials",
            ),
        ];
        for (url, key) in cases {
            let text = format!("method: GET\nurl: \"{url}\"\n");
            let error = send(&HttpExecutor::new(), &request(&text))
                .await
                .unwrap_err();
            assert_eq!(error.key(), key, "{url}");
        }
        let text = format!(
            "method: GET\nurl: \"{}/users/:id\"\nparams:\n  - name: id\n    value: ..\n    type: path\n",
            mock.url("")
        );
        let error = send(&HttpExecutor::new(), &request(&text))
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.http.path_parameter");
        assert!(mock.requests().is_empty());
        assert_eq!(mock.connections(), 0);
    });
}

#[test]
fn a_dot_path_parameter_is_rejected_for_both_values() {
    for value in [".", ".."] {
        let text = format!(
            "method: GET\nurl: \"http://127.0.0.1:9/users/:id\"\nparams:\n  - name: id\n    value: \"{value}\"\n    type: path\n"
        );
        let error = block_on(send(&HttpExecutor::new(), &request(&text))).unwrap_err();
        assert_eq!(error.key(), "error.http.path_parameter", "{value}");
    }
}

#[test]
fn a_closed_port_gives_the_connect_error() {
    let port = block_on(async {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        listener.local_addr().unwrap().port()
    });
    let text = format!("method: GET\nurl: \"http://127.0.0.1:{port}/\"\n");
    let error = block_on(send(&HttpExecutor::new(), &request(&text))).unwrap_err();
    assert_eq!(error.key(), "error.http.connect");
    assert_eq!(
        error.args(),
        vec![("host", "127.0.0.1".to_owned()), ("port", port.to_string())]
    );
}

#[test]
fn the_host_header_is_added_or_kept_from_the_caller() {
    let (_, recorded) = exchange("method: GET\nurl: \"{url}\"\n");
    let mock_host = recorded.header("host").unwrap();
    assert!(mock_host.starts_with("127.0.0.1:"), "{mock_host}");

    let (_, recorded) =
        exchange("method: GET\nurl: \"{url}\"\nheaders:\n  - name: Host\n    value: custom.test\n");
    assert_eq!(recorded.header("host"), Some("custom.test"));
}

#[test]
fn computed_and_proxy_headers_from_the_caller_do_not_reach_the_server() {
    let (_, recorded) = exchange(
        "method: POST\nurl: \"{url}\"\nheaders:\n  - name: Content-Length\n    value: '999'\n  - name: Transfer-Encoding\n    value: chunked\n  - name: Proxy-Authorization\n    value: Basic c2VjcmV0\nbody:\n  type: text\n  data: abc\n",
    );
    assert_eq!(recorded.header("content-length"), Some("3"));
    assert_eq!(recorded.header("transfer-encoding"), None);
    assert_eq!(recorded.header("proxy-authorization"), None);
    assert_eq!(recorded.body, b"abc");
}

#[test]
fn only_the_default_user_agent_is_added() {
    let (_, recorded) = exchange("method: GET\nurl: \"{url}\"\n");
    let mut names = header_names(&recorded);
    names.sort_unstable();
    assert_eq!(names, ["host", "user-agent"]);
    assert_eq!(
        recorded.header("user-agent"),
        Some(format!("tui-apiman/{}", env!("CARGO_PKG_VERSION")).as_str())
    );

    let (_, recorded) =
        exchange("method: GET\nurl: \"{url}\"\nheaders:\n  - name: User-Agent\n    value: mine\n");
    assert_eq!(recorded.header("user-agent"), Some("mine"));
}

#[test]
fn sequential_requests_share_one_connection() {
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let executor = HttpExecutor::new();
        let text = format!("method: GET\nurl: \"{}\"\n", mock.url("/"));
        for _ in 0..3 {
            let response = send(&executor, &request(&text)).await.unwrap();
            assert_eq!(response.status, 200);
        }
        assert_eq!(mock.requests().len(), 3);
        assert_eq!(mock.connections(), 1);
    });
}

#[test]
fn a_closed_connection_is_replaced() {
    block_on(async {
        let mock = start(|_| {
            let mut canned = Canned::new(200, "ok");
            canned
                .headers
                .push(("Connection".to_owned(), "close".to_owned()));
            canned
        })
        .await;
        let executor = HttpExecutor::new();
        let text = format!("method: GET\nurl: \"{}\"\n", mock.url("/"));
        for _ in 0..2 {
            send(&executor, &request(&text)).await.unwrap();
        }
        assert_eq!(mock.requests().len(), 2);
        assert_eq!(mock.connections(), 2);
    });
}

#[test]
fn a_response_that_arrives_before_the_upload_ends_is_returned() {
    let base = tempfile::tempdir().unwrap();
    let file = base.path().join("big.bin");
    fs::write(&file, vec![7u8; 8 * 1024 * 1024]).unwrap();
    let text = format!(
        "method: POST\nurl: \"{{url}}\"\nbody:\n  type: file\n  data:\n    - filePath: {}\n      contentType: application/octet-stream\n      selected: true\n",
        file.display()
    );
    block_on(async {
        // The server answers at once and never reads the upload.
        let mock = start_raw(|mut stream| async move {
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer).await;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .await;
            let mut sink = Vec::new();
            let _ = stream.read_to_end(&mut sink).await;
        })
        .await;
        let executor = HttpExecutor::with_permitted_paths([base.path().to_path_buf()]);
        let text = text.replace("{url}", &mock.url("/"));
        let response = tokio_timeout(send(&executor, &request(&text)))
            .await
            .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body.bytes(), Some(&b"ok"[..]));
    });
}

/// Fails the test when a request takes longer than a few seconds.
async fn tokio_timeout<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(5), future)
        .await
        .expect("the request did not finish in time")
}

#[test]
fn a_multipart_content_type_with_a_line_break_is_an_error() {
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let executor = HttpExecutor::new();
        let text = format!(
            "method: POST\nurl: \"{}\"\nbody:\n  type: multipart-form\n  data:\n    - name: field\n      type: text\n      value: hello\n      contentType: \"text/plain\\r\\n\\r\\n--injected\"\n",
            mock.url("/upload")
        );
        let result = send(&executor, &request(&text))
            .await
            .map(|response| response.status)
            .map_err(|error| error.key().to_owned());
        assert_eq!(result, Err("error.http.invalid_header_value".to_owned()));
        assert!(mock.requests().is_empty(), "nothing is sent");
    });
}

#[test]
fn clear_session_drops_cookies_and_the_idle_connection() {
    block_on(async {
        let mock = start(|_| {
            let mut canned = Canned::new(200, "ok");
            canned
                .headers
                .push(("Set-Cookie".to_owned(), "sid=1; Path=/".to_owned()));
            canned
        })
        .await;
        let executor = HttpExecutor::new();
        let text = format!("method: GET\nurl: \"{}\"\n", mock.url("/"));
        send(&executor, &request(&text)).await.unwrap();
        send(&executor, &request(&text)).await.unwrap();
        assert_eq!(mock.requests()[1].header("cookie"), Some("sid=1"));
        assert_eq!(mock.connections(), 1);

        executor.clear_session();
        send(&executor, &request(&text)).await.unwrap();
        assert_eq!(mock.requests()[2].header("cookie"), None);
        assert_eq!(mock.connections(), 2);
    });
}
