//! Signals stop a run (SC-017). The first signal writes a partial report and exits with 1. The
//! second signal exits with 130 at once. Unix only.

#![cfg(all(unix, feature = "http"))]

mod support;

use std::io::Read;
use std::process::{Child, Stdio};
use std::thread::sleep;
use std::time::Duration;

use support::mock::{Mock, start_raw};
use support::{COLLECTION, apiman, collection, request};

/// A server that keeps each connection open for the whole test.
fn silent_server(runtime: &tokio::runtime::Runtime) -> Mock {
    runtime.block_on(start_raw(|stream| async move {
        // The stream stays open while the test waits.
        let _open = stream;
        tokio::time::sleep(Duration::from_secs(20)).await;
    }))
}

fn send(signal: &str, child: &Child) {
    let status = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("kill -{signal} {}", child.id()))
        .status()
        .unwrap();
    assert!(status.success());
}

fn spawn(directory: &std::path::Path, reporter: &str) -> Child {
    apiman()
        .args([
            "run",
            &directory.display().to_string(),
            "--reporter",
            reporter,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn the_first_signal_writes_a_partial_report_and_exits_one() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = silent_server(&runtime);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("slow.yml", &request("Slow", 1, &mock.url("/slow"))),
    ]);
    let mut child = spawn(directory.path(), "json");
    sleep(Duration::from_millis(500));
    send("INT", &child);
    let status = child.wait().unwrap();
    let mut out = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    assert_eq!(status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&out).expect("a complete JSON report");
    assert_eq!(report["status"], "cancelled");
}

#[test]
fn a_termination_signal_also_cancels() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = silent_server(&runtime);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("slow.yml", &request("Slow", 1, &mock.url("/slow"))),
    ]);
    let mut child = spawn(directory.path(), "json");
    sleep(Duration::from_millis(500));
    send("TERM", &child);
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(1));
}

#[test]
fn the_second_signal_exits_with_130_while_the_report_is_blocked() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = silent_server(&runtime);
    // A name longer than the pipe buffer keeps the report write waiting. stdout is not read.
    let long_name = "n".repeat(200_000);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("slow.yml", &request(&long_name, 1, &mock.url("/slow"))),
    ]);
    let mut child = spawn(directory.path(), "json");
    sleep(Duration::from_millis(500));
    send("INT", &child);
    sleep(Duration::from_millis(800));
    send("INT", &child);
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(130));
}
