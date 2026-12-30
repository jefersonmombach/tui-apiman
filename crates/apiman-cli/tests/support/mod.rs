//! Starts the real `apiman` binary with a clean environment, and writes test collections.

// Each test binary uses a part of this module.
#![allow(dead_code)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// The mock HTTP server of `apiman-proto-http`. The copy is shared, so it is not written twice (R15).
#[cfg(feature = "http")]
#[path = "../../../apiman-proto-http/tests/support/mod.rs"]
pub mod mock;

/// Environment variables that change the output or the network use of the binary.
const CLEARED: &[&str] = &[
    "NO_COLOR",
    "TERM",
    "APIMAN_LOCALE",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
];

/// A command for the binary. The standard input is null, and the proxy variables are removed.
pub fn apiman() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_apiman"));
    for name in CLEARED {
        command.env_remove(name);
    }
    command.stdin(Stdio::null());
    command
}

/// Runs the binary with the arguments and returns its output.
pub fn run(args: &[&str]) -> Output {
    apiman().args(args).output().unwrap()
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Writes files under a new temporary directory. The directory ends with the test.
pub fn collection(files: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    directory
}

/// A collection file with a name.
pub const COLLECTION: &str = "opencollection: 1.0.0\ninfo:\n  name: Sample\n";

/// A request file that calls `url`.
pub fn request(name: &str, seq: u32, url: &str) -> String {
    format!(
        "info: {{name: {name}, type: http, seq: {seq}}}\nhttp:\n  method: GET\n  url: \"{url}\"\n"
    )
}

/// Writes one file, and creates its parent directories.
pub fn write_file(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// The directory of a test collection path, as text.
pub fn path_text(path: &Path) -> String {
    path.display().to_string()
}
