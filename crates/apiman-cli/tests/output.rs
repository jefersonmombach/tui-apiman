//! Streams, colors, progress, and the output file (SC-007, SC-008, SC-011).

#![cfg(feature = "http")]

mod support;

use support::mock::{Canned, Mock, Recorded, start};
use support::{COLLECTION, apiman, collection, request, run, text};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().unwrap()
}

fn server(runtime: &tokio::runtime::Runtime) -> Mock {
    runtime.block_on(start(|_: &Recorded| Canned::new(200, "{}")))
}

fn passing(runtime: &tokio::runtime::Runtime) -> (tempfile::TempDir, Mock) {
    let mock = server(runtime);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/a"))),
    ]);
    (directory, mock)
}

fn path_of(directory: &tempfile::TempDir) -> String {
    directory.path().display().to_string()
}

#[test]
fn each_reporter_writes_its_format_to_stdout() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let schema_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../specs/001-core-engine-foundation/contracts/run-report.schema.json"
    );
    let schema: serde_json::Value =
        serde_json::from_slice(&std::fs::read(schema_path).unwrap()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();

    let json = run(&["run", &path_of(&directory), "--reporter", "json"]);
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("JSON on stdout");
    assert!(validator.is_valid(&value));

    let junit = run(&["run", &path_of(&directory), "--reporter", "junit"]);
    let xml = text(&junit.stdout);
    let document = roxmltree::Document::parse(&xml).expect("XML on stdout");
    assert_eq!(document.root_element().tag_name().name(), "testsuites");

    let plain = run(&["run", &path_of(&directory)]);
    assert!(text(&plain.stdout).starts_with("Collection:"));
}

#[test]
fn progress_goes_to_stderr_only() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let output = run(&["run", &path_of(&directory)]);
    assert!(
        text(&output.stderr).contains("[1/1] PASS A 0 ms")
            || text(&output.stderr).contains("[1/1] ")
    );
    assert!(!text(&output.stdout).contains("[1/1]"));
}

#[test]
fn quiet_hides_progress_on_a_passed_run_but_not_errors() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let passed = run(&["run", &path_of(&directory), "--quiet"]);
    assert_eq!(passed.status.code(), Some(0));
    assert!(passed.stderr.is_empty(), "{}", text(&passed.stderr));

    let closed = collection(&[
        ("opencollection.yml", COLLECTION),
        ("closed.yml", &request("Closed", 1, "http://127.0.0.1:9/")),
    ]);
    let failed = run(&["run", &path_of(&closed), "--quiet"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(text(&failed.stdout).contains("ERROR Closed"));
}

#[test]
fn piped_streams_have_no_escape_codes() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let output = run(&["run", &path_of(&directory)]);
    assert!(!text(&output.stdout).contains('\u{1b}'));
    assert!(!text(&output.stderr).contains('\u{1b}'));
}

#[test]
fn an_escape_code_in_a_name_is_shown_in_escaped_form() {
    let runtime = runtime();
    let mock = server(&runtime);
    let name = "info: {name: \"A\\e[31mred\", type: http, seq: 1}\nhttp:\n  method: GET\n  url: \"";
    let file = format!("{name}{}\"\n", mock.url("/a"));
    let directory = collection(&[("opencollection.yml", COLLECTION), ("a.yml", &file)]);
    let output = run(&["run", &path_of(&directory)]);
    let out = text(&output.stdout);
    assert!(!out.contains('\u{1b}'), "{out:?}");
    assert!(out.contains("\\u{1b}"), "{out}");
}

#[test]
fn the_output_file_takes_the_report_and_leaves_stdout_empty() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let outside = collection(&[]);
    let target = outside.path().join("report.json");
    let output = run(&[
        "run",
        &path_of(&directory),
        "--reporter",
        "json",
        "--output",
        &target.display().to_string(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(output.stdout.is_empty());
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
    assert_eq!(value["status"], "passed");

    // An existing file is replaced in full.
    std::fs::write(
        &target,
        "old content that is longer than the new report ".repeat(20),
    )
    .unwrap();
    let again = run(&[
        "run",
        &path_of(&directory),
        "--output",
        &target.display().to_string(),
    ]);
    assert_eq!(again.status.code(), Some(0));
    let written = std::fs::read_to_string(&target).unwrap();
    assert!(written.starts_with("Collection:"), "{written}");
    assert!(!written.contains("old content"));
}

#[cfg(unix)]
#[test]
fn an_output_link_is_resolved_and_the_text_file_has_no_colors() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let outside = collection(&[("real.txt", "")]);
    let real = outside.path().join("real.txt");
    let link = outside.path().join("link.txt");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let output = run(&[
        "run",
        &path_of(&directory),
        "--output",
        &link.display().to_string(),
        "--reporter",
        "text",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    let written = std::fs::read_to_string(&real).unwrap();
    assert!(written.contains("PASS"));
    assert!(!written.contains('\u{1b}'));
}

#[test]
fn bad_output_paths_fail_before_any_request() {
    let runtime = runtime();
    let (directory, mock) = passing(&runtime);
    let folder = tempfile::tempdir().unwrap();
    let missing = folder.path().join("missing/report.txt");
    for target in [
        missing.display().to_string(),
        folder.path().display().to_string(),
        "/dev/null".to_owned(),
    ] {
        let output = run(&["run", &path_of(&directory), "--output", &target]);
        assert_eq!(output.status.code(), Some(1), "{target}");
        assert!(output.stdout.is_empty(), "{target}");
    }
    assert!(mock.requests().is_empty());
}

#[cfg(unix)]
#[test]
fn a_directory_that_loses_write_permission_keeps_the_old_file() {
    use std::os::unix::fs::PermissionsExt;
    let id = std::process::Command::new("id").arg("-u").output().unwrap();
    if String::from_utf8_lossy(&id.stdout).trim() == "0" {
        return; // Root can write to any directory.
    }
    let runtime = runtime();
    let (directory, mock) = passing(&runtime);
    let outside = collection(&[("report.txt", "old")]);
    let folder = outside.path();
    let target = folder.join("report.txt");
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o500)).unwrap();
    let output = run(&[
        "run",
        &path_of(&directory),
        "--output",
        &target.display().to_string(),
    ]);
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(mock.requests().is_empty());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
}

#[cfg(unix)]
#[test]
fn a_closed_stdout_pipe_exits_one_without_a_panic() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let mut child = apiman()
        .args(["run", &path_of(&directory), "--reporter", "json"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Closing the read end makes the report write fail.
    drop(child.stdout.take());
    let status = child.wait().unwrap();
    let mut err = Vec::new();
    std::io::Read::read_to_end(&mut child.stderr.take().unwrap(), &mut err).unwrap();
    assert_eq!(status.code(), Some(1));
    assert!(!text(&err).contains("panicked"));
}

/// Runs the binary with a pseudo-terminal for each stream that is `true`. Other streams are
/// pipes. It returns the exit code and the bytes of each stream.
#[cfg(unix)]
fn run_with_terminals(
    args: &[&str],
    env: &[(&str, &str)],
    stdout_terminal: bool,
    stderr_terminal: bool,
) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    use std::fs::File;
    use std::io::Read;
    use std::process::Stdio;
    use std::thread;

    use rustix::fs::{Mode, OFlags};
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

    // Opens one pseudo-terminal. It returns the master and the slave.
    let pair = || {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let slave = rustix::fs::open(
            name.as_c_str(),
            OFlags::RDWR | OFlags::NOCTTY,
            Mode::empty(),
        )
        .unwrap();
        (master, File::from(slave))
    };
    let mut command = support::apiman();
    command.args(args);
    for (name, value) in env {
        command.env(name, value);
    }
    let out_pair = stdout_terminal.then(pair);
    let err_pair = stderr_terminal.then(pair);
    match &out_pair {
        Some((_, slave)) => command.stdout(Stdio::from(slave.try_clone().unwrap())),
        None => command.stdout(Stdio::piped()),
    };
    match &err_pair {
        Some((_, slave)) => command.stderr(Stdio::from(slave.try_clone().unwrap())),
        None => command.stderr(Stdio::piped()),
    };
    let mut child = command.spawn().unwrap();
    // The command holds copies of the slave ends. Drop it so that the masters see EOF.
    drop(command);
    // The parent drops the slave ends, so each master reads EOF after the child ends.
    let read_master = |master: Option<rustix::fd::OwnedFd>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(master) = master {
                let mut file = File::from(master);
                let _ = file.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let out_master = out_pair.map(|(master, _)| master);
    let err_master = err_pair.map(|(master, _)| master);
    let out_reader = read_master(out_master);
    let err_reader = read_master(err_master);
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let pipe_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let mut other = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut other);
        }
        (bytes, other)
    });
    let status = child.wait().unwrap();
    let (pipe_out, pipe_err) = pipe_reader.join().unwrap();
    let out_bytes = out_reader.join().unwrap();
    let err_bytes = err_reader.join().unwrap();
    let stdout = if stdout_terminal { out_bytes } else { pipe_out };
    let stderr = if stderr_terminal { err_bytes } else { pipe_err };
    (status.code(), stdout, stderr)
}

#[cfg(unix)]
fn has_escape(bytes: &[u8]) -> bool {
    bytes.contains(&0x1b)
}

#[cfg(unix)]
#[test]
fn terminals_get_colors_unless_a_rule_turns_them_off() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let path = path_of(&directory);
    let args = ["run", path.as_str()];

    let (_, out, err) = run_with_terminals(&args, &[("TERM", "xterm")], true, true);
    assert!(has_escape(&out), "stdout has colors");
    assert!(has_escape(&err), "stderr has colors");

    let (_, out, err) = run_with_terminals(
        &[args[0], args[1], "--no-color"],
        &[("TERM", "xterm")],
        true,
        true,
    );
    assert!(!has_escape(&out) && !has_escape(&err), "--no-color");

    let (_, out, err) = run_with_terminals(&args, &[("TERM", "dumb")], true, true);
    assert!(!has_escape(&out) && !has_escape(&err), "TERM=dumb");

    let (_, out, err) =
        run_with_terminals(&args, &[("TERM", "xterm"), ("NO_COLOR", "1")], true, true);
    assert!(!has_escape(&out) && !has_escape(&err), "NO_COLOR=1");

    let (_, out, err) =
        run_with_terminals(&args, &[("TERM", "xterm"), ("NO_COLOR", "")], true, true);
    assert!(
        has_escape(&out) && has_escape(&err),
        "an empty NO_COLOR keeps the colors"
    );
}

#[cfg(unix)]
#[test]
fn the_color_decision_is_separate_for_each_stream() {
    let runtime = runtime();
    let (directory, _mock) = passing(&runtime);
    let path = path_of(&directory);
    let args = ["run", path.as_str()];
    let (_, out, err) = run_with_terminals(&args, &[("TERM", "xterm")], true, false);
    assert!(has_escape(&out), "the terminal stdout has colors");
    assert!(!has_escape(&err), "the piped stderr has none");
    let (_, out, err) = run_with_terminals(&args, &[("TERM", "xterm")], false, true);
    assert!(!has_escape(&out), "the piped stdout has none");
    assert!(has_escape(&err), "the terminal stderr has colors");
}
