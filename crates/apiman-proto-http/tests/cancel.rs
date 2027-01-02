//! FR-037, FR-049: a deadline or a dropped future releases the socket and the temporary file.

mod support;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use apiman_core::protocol::{ExecutionContext, ProtocolExecutor};
use apiman_proto_http::HttpExecutor;
use support::{block_on, request, start_raw};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn context(ram_limit: u64, temp: &Path) -> ExecutionContext {
    ExecutionContext {
        ram_limit,
        temp_dir: Some(temp.to_path_buf()),
        collection_root: None,
        body_limit: None,
    }
}

/// Waits until the flag is set, for at most two seconds.
async fn wait_for(flag: &AtomicBool) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        if flag.load(Ordering::SeqCst) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

#[test]
fn a_slow_response_head_gives_the_timeout_error() {
    block_on(async {
        let mock = start_raw(|mut stream| async move {
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        })
        .await;
        let text = format!(
            "method: GET\nurl: \"{}\"\noptions:\n  timeout_ms: 200\n",
            mock.url("/")
        );
        let started = Instant::now();
        let error = support::send(&HttpExecutor::new(), &request(&text))
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.http.timeout");
        assert_eq!(error.args(), vec![("timeout_ms", "200".to_owned())]);
        assert!(started.elapsed() < Duration::from_secs(2));
    });
}

#[test]
fn a_slow_body_gives_the_timeout_error() {
    block_on(async {
        let mock = start_raw(|mut stream| async move {
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer).await;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc")
                .await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        })
        .await;
        let text = format!(
            "method: GET\nurl: \"{}\"\noptions:\n  timeout_ms: 200\n",
            mock.url("/")
        );
        let error = support::send(&HttpExecutor::new(), &request(&text))
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.http.timeout");
    });
}

#[test]
fn a_dropped_download_closes_the_socket_and_deletes_its_file() {
    let temp = tempfile::tempdir().unwrap();
    let closed = Arc::new(AtomicBool::new(false));
    block_on(async {
        let server_closed = Arc::clone(&closed);
        let mock = start_raw(move |mut stream| {
            let closed = Arc::clone(&server_closed);
            async move {
                let mut buffer = [0u8; 2048];
                let _ = stream.read(&mut buffer).await;
                let _ = stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\n")
                    .await;
                let _ = stream.write_all(&[b'x'; 4000]).await;
                // Wait until the client closes the connection.
                loop {
                    match stream.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                closed.store(true, Ordering::SeqCst);
            }
        })
        .await;
        let executor = HttpExecutor::new();
        let model = request(&format!("method: GET\nurl: \"{}\"\n", mock.url("/")));
        let run_context = context(100, temp.path());
        let future = executor.execute(&model, &run_context);
        let outcome = tokio::time::timeout(Duration::from_millis(300), future).await;
        assert!(outcome.is_err(), "the download should not finish");
        assert!(
            wait_for(&closed).await,
            "the server did not see a closed socket"
        );
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    });
}

#[test]
fn a_dropped_upload_to_a_server_that_does_not_read_closes_the_socket() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("upload.bin");
    fs::write(&file, vec![1u8; 8 * 1024 * 1024]).unwrap();
    let closed = Arc::new(AtomicBool::new(false));
    block_on(async {
        let server_closed = Arc::clone(&closed);
        let mock = start_raw(move |mut stream| {
            let closed = Arc::clone(&server_closed);
            async move {
                let mut buffer = [0u8; 2048];
                let _ = stream.read(&mut buffer).await;
                // Do not read the upload for a while, so that the client blocks.
                tokio::time::sleep(Duration::from_millis(400)).await;
                loop {
                    match stream.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                closed.store(true, Ordering::SeqCst);
            }
        })
        .await;
        let text = format!(
            "method: POST\nurl: \"{}\"\nbody:\n  type: file\n  data:\n    - filePath: {}\n      contentType: application/octet-stream\n      selected: true\n",
            mock.url("/"),
            file.display()
        );
        let executor = HttpExecutor::with_permitted_paths([temp.path().to_path_buf()]);
        let model = request(&text);
        let run_context = context(100, temp.path());
        let future = executor.execute(&model, &run_context);
        let outcome = tokio::time::timeout(Duration::from_millis(200), future).await;
        assert!(outcome.is_err(), "the upload should not finish");
        assert!(
            wait_for(&closed).await,
            "the server did not see a closed socket"
        );
    });
}
