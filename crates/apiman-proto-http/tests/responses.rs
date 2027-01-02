//! SC-007: response bodies stay in RAM up to the limit, then move to a temporary file.

mod support;

use std::fs;
use std::path::Path;

use apiman_core::protocol::{ExecutionContext, ProtocolExecutor};
use apiman_core::response::ResponseModel;
use apiman_proto_http::HttpExecutor;
use support::{Canned, block_on, request, start, start_raw};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The run settings of a test: a small RAM limit and a temporary directory of its own.
fn context(ram_limit: u64, temp: &Path) -> ExecutionContext {
    ExecutionContext {
        ram_limit,
        temp_dir: Some(temp.to_path_buf()),
        collection_root: None,
        body_limit: None,
    }
}

fn entries(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().count()
}

async fn get(
    executor: &HttpExecutor,
    url: &str,
    method: &str,
    ram_limit: u64,
    temp: &Path,
) -> Result<ResponseModel, apiman_core::error::CoreError> {
    let text = format!("method: {method}\nurl: \"{url}\"\n");
    executor
        .execute(&request(&text), &context(ram_limit, temp))
        .await
}

#[test]
fn bodies_at_and_around_the_ram_limit() {
    let temp = tempfile::tempdir().unwrap();
    block_on(async {
        for (size, on_disk) in [(99usize, false), (100, false), (101, true)] {
            let mock = start(move |_| Canned::new(200, vec![b'a'; size])).await;
            let response = get(
                &HttpExecutor::new(),
                &mock.url("/"),
                "GET",
                100,
                temp.path(),
            )
            .await
            .unwrap();
            assert_eq!(response.body.len(), size as u64, "{size}");
            assert_eq!(response.byte_size, size as u64, "{size}");
            assert_eq!(response.body.is_on_disk(), on_disk, "{size}");
            let mut read = Vec::new();
            response
                .body
                .reader()
                .unwrap()
                .read_to_end(&mut read)
                .unwrap();
            assert_eq!(read, vec![b'a'; size], "{size}");
        }
    });
}

#[test]
fn a_chunked_body_without_length_has_its_exact_bytes() {
    let temp = tempfile::tempdir().unwrap();
    block_on(async {
        let mock = start_raw(|mut stream| async move {
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer).await;
            let _ = stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
                )
                .await;
        })
        .await;
        let response = get(
            &HttpExecutor::new(),
            &mock.url("/"),
            "GET",
            1000,
            temp.path(),
        )
        .await
        .unwrap();
        assert_eq!(response.byte_size, 11);
        assert_eq!(response.body.bytes(), Some(&b"hello world"[..]));
    });
}

#[test]
fn responses_without_a_body_have_zero_bytes_and_no_file() {
    let temp = tempfile::tempdir().unwrap();
    block_on(async {
        let mock = start(|request| {
            let status = if request.method == "HEAD" { 200 } else { 204 };
            Canned::new(status, "not sent")
        })
        .await;
        let head = get(&HttpExecutor::new(), &mock.url("/"), "HEAD", 1, temp.path())
            .await
            .unwrap();
        let no_content = get(&HttpExecutor::new(), &mock.url("/"), "GET", 1, temp.path())
            .await
            .unwrap();
        assert_eq!(head.byte_size, 0);
        assert_eq!(no_content.status, 204);
        assert_eq!(no_content.byte_size, 0);
        assert!(!head.body.is_on_disk() && !no_content.body.is_on_disk());
        assert_eq!(entries(temp.path()), 0);
    });
}

#[test]
fn a_not_modified_response_has_no_body() {
    let temp = tempfile::tempdir().unwrap();
    block_on(async {
        let mock = start(|_| Canned::new(304, "not sent")).await;
        let response = get(&HttpExecutor::new(), &mock.url("/"), "GET", 1, temp.path())
            .await
            .unwrap();
        assert_eq!(response.status, 304);
        assert_eq!(response.byte_size, 0);
        assert_eq!(entries(temp.path()), 0);
    });
}

#[test]
fn repeated_set_cookie_headers_keep_their_order_and_lowercase_names() {
    let temp = tempfile::tempdir().unwrap();
    block_on(async {
        let mock = start(|_| {
            let mut canned = Canned::new(200, "ok");
            canned
                .headers
                .push(("Set-Cookie".to_owned(), "a=1".to_owned()));
            canned
                .headers
                .push(("Set-Cookie".to_owned(), "b=2".to_owned()));
            canned
        })
        .await;
        let response = get(
            &HttpExecutor::new(),
            &mock.url("/"),
            "GET",
            1000,
            temp.path(),
        )
        .await
        .unwrap();
        let cookies: Vec<&str> = response
            .headers
            .iter()
            .filter(|(name, _)| name == "set-cookie")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(cookies, ["a=1", "b=2"]);
    });
}

#[test]
fn binary_bytes_and_a_gzip_body_are_not_changed() {
    let temp = tempfile::tempdir().unwrap();
    let binary: Vec<u8> = (0..=255u8).collect();
    let gzip = vec![0x1f, 0x8b, 0x08, 0x00, 0x01, 0x02];
    block_on(async {
        let binary_copy = binary.clone();
        let gzip_copy = gzip.clone();
        let mock = start(move |request| {
            if request.target == "/binary" {
                Canned::new(200, binary_copy.clone())
            } else {
                let mut canned = Canned::new(200, gzip_copy.clone());
                canned
                    .headers
                    .push(("Content-Encoding".to_owned(), "gzip".to_owned()));
                canned
            }
        })
        .await;
        let raw = get(
            &HttpExecutor::new(),
            &mock.url("/binary"),
            "GET",
            1000,
            temp.path(),
        )
        .await
        .unwrap();
        assert_eq!(raw.body.bytes(), Some(binary.as_slice()));
        let compressed = get(
            &HttpExecutor::new(),
            &mock.url("/gzip"),
            "GET",
            1000,
            temp.path(),
        )
        .await
        .unwrap();
        assert_eq!(compressed.body.bytes(), Some(gzip.as_slice()));
        assert_eq!(compressed.byte_size, gzip.len() as u64);
    });
}

#[test]
fn a_disconnect_during_the_body_gives_an_error_and_no_file() {
    let temp = tempfile::tempdir().unwrap();
    block_on(async {
        let mock = start_raw(|mut stream| async move {
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer).await;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100000\r\n\r\n")
                .await;
            let _ = stream.write_all(&vec![b'x'; 20_000]).await;
            // Closing the stream ends the body early.
        })
        .await;
        let error = get(
            &HttpExecutor::new(),
            &mock.url("/"),
            "GET",
            1000,
            temp.path(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.key(), "error.http.transport");
        assert_eq!(entries(temp.path()), 0);
    });
}

#[test]
fn dropping_a_body_on_disk_deletes_its_file() {
    let temp = tempfile::tempdir().unwrap();
    block_on(async {
        let mock = start(|_| Canned::new(200, vec![b'z'; 2000])).await;
        let response = get(
            &HttpExecutor::new(),
            &mock.url("/"),
            "GET",
            100,
            temp.path(),
        )
        .await
        .unwrap();
        assert!(response.body.is_on_disk());
        assert_eq!(entries(temp.path()), 1);
        drop(response);
        assert_eq!(entries(temp.path()), 0);
    });
}

#[test]
fn a_body_above_the_body_limit_stops_the_transfer_without_a_file() {
    let temp = tempfile::tempdir().unwrap();
    block_on(async {
        // The server never ends its body, so the test ends only if the client stops.
        let mock = start_raw(|mut stream| async move {
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer).await;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                .await;
            while stream.write_all(&[b'a'; 1000]).await.is_ok() {}
        })
        .await;
        let limited = ExecutionContext {
            body_limit: Some(5000),
            ..context(5000, temp.path())
        };
        let text = format!("method: GET\nurl: \"{}\"\n", mock.url("/"));
        let error = HttpExecutor::new()
            .execute(&request(&text), &limited)
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.response.too_large");
        assert_eq!(error.args(), [("limit", "5000".to_owned())]);
        assert_eq!(entries(temp.path()), 0);
    });
}
