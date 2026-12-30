//! Without the `http` feature, an HTTP step gives the unregistered protocol error (FR-004).

#![cfg(not(feature = "http"))]

mod support;

use support::{COLLECTION, collection, request, run, text};

#[test]
fn an_http_step_has_no_executor() {
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, "http://127.0.0.1:9/")),
    ]);
    let output = run(&["run", &directory.path().display().to_string()]);
    assert_eq!(output.status.code(), Some(1));
    let out = text(&output.stdout);
    assert!(out.contains("ERROR"), "{out}");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
}
