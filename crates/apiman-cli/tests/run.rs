//! The `run` command against the real binary and a mock server (SC-006, SC-014).

#![cfg(feature = "http")]

mod support;

use support::mock::{Canned, Mock, Recorded, start, start_raw};
use support::{COLLECTION, apiman, collection, path_text, request, run, text};

/// A runtime that keeps the mock server alive for the test.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().unwrap()
}

fn server(runtime: &tokio::runtime::Runtime, status: u16) -> Mock {
    runtime.block_on(start(move |_: &Recorded| Canned::new(status, "{}")))
}

fn path_of(directory: &tempfile::TempDir) -> String {
    directory.path().display().to_string()
}

fn targets(mock: &Mock) -> Vec<String> {
    mock.requests().into_iter().map(|r| r.target).collect()
}

#[test]
fn runs_the_steps_in_order_and_exits_zero() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/a"))),
        ("b.yml", &request("B", 2, &mock.url("/b"))),
    ]);
    let output = run(&["run", &path_of(&directory)]);
    let out = text(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{out}");
    assert!(out.contains("PASS  A (a.yml)"), "{out}");
    assert!(out.contains("Steps: 2 total, 2 passed"), "{out}");
    assert_eq!(targets(&mock), ["/a", "/b"]);
}

#[test]
fn a_failed_assertion_exits_one_and_shows_the_failure() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let failing = format!(
        "{}runtime:\n  assertions:\n    - {{expression: res.status, operator: eq, value: \"201\"}}\n",
        request("A", 1, &mock.url("/a"))
    );
    let directory = collection(&[("opencollection.yml", COLLECTION), ("a.yml", &failing)]);
    let output = run(&["run", &path_of(&directory)]);
    let out = text(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{out}");
    assert!(out.contains("FAIL  A"), "{out}");
    assert!(out.contains("Expected: 201"), "{out}");
}

#[test]
fn a_closed_port_and_a_damaged_file_exit_one() {
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("closed.yml", &request("Closed", 1, "http://127.0.0.1:9/")),
    ]);
    let output = run(&["run", &path_of(&directory)]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stdout).contains("ERROR Closed"));

    let damaged = collection(&[("opencollection.yml", COLLECTION), ("bad.yml", "info: [\n")]);
    let output = run(&["run", &path_of(&damaged)]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stdout).contains("ERROR"));
}

#[test]
fn an_unknown_flag_exits_two_without_requests() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/a"))),
    ]);
    let output = run(&["run", &path_of(&directory), "--nope"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(mock.requests().is_empty());
}

#[test]
fn a_folder_and_a_request_file_run_only_their_requests() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/a"))),
        ("nested/folder.yml", "info: {name: Nested, seq: 2}\n"),
        ("nested/b.yml", &request("B", 1, &mock.url("/b"))),
    ]);
    let folder = directory.path().join("nested");
    let output = run(&["run", &folder.display().to_string()]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(targets(&mock), ["/b"]);

    let file = directory.path().join("a.yml");
    let output = run(&["run", &file.display().to_string()]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(targets(&mock), ["/b", "/a"]);
}

#[test]
fn targets_that_cannot_run_exit_one_without_a_report() {
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("folder/folder.yml", "info: {name: Empty, seq: 1}\n"),
        ("folder/note.txt", "no request here\n"),
    ]);
    let empty = directory.path().join("folder");
    let output = run(&["run", &empty.display().to_string()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());

    let file = directory.path().join("folder/folder.yml");
    let output = run(&["run", &file.display().to_string()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("not a request"));

    let missing = directory.path().join("missing");
    let output = run(&["run", &missing.display().to_string()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("does not exist"));
}

#[test]
fn a_collection_without_its_file_runs_from_the_directory() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[("a.yml", &request("A", 1, &mock.url("/a")))]);
    let output = run(&["run", &path_of(&directory)]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(targets(&mock), ["/a"]);
}

#[test]
fn stop_on_failure_skips_the_rest() {
    let runtime = runtime();
    let mock = server(&runtime, 500);
    let first = format!(
        "{}runtime:\n  assertions:\n    - {{expression: res.status, operator: eq, value: \"200\"}}\n",
        request("A", 1, &mock.url("/a"))
    );
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &first),
        ("b.yml", &request("B", 2, &mock.url("/b"))),
    ]);
    let output = run(&["run", &path_of(&directory), "--stop-on-failure"]);
    let out = text(&output.stdout);
    assert_eq!(output.status.code(), Some(1));
    assert!(out.contains("SKIP  B"), "{out}");
    assert_eq!(targets(&mock), ["/a"]);
}

#[test]
fn a_timeout_stops_a_slow_request() {
    let runtime = runtime();
    let mock = runtime.block_on(start_raw(|stream| async move {
        // The stream stays open, so the request waits for an answer.
        let _open = stream;
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }));
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("Slow", 1, &mock.url("/slow"))),
    ]);
    let started = std::time::Instant::now();
    let output = run(&["run", &path_of(&directory), "--timeout", "300"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stdout).contains("ERROR Slow"));
    assert!(started.elapsed() < std::time::Duration::from_secs(4));
}

#[test]
fn var_values_may_contain_equal_signs() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/{{part}}"))),
    ]);
    let output = run(&["run", &path_of(&directory), "--var", "part=a=b"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(targets(&mock), ["/a=b"]);
}

#[test]
fn env_file_outside_the_collection_supplies_variables() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/{{ID}}"))),
    ]);
    let outside = collection(&[("ci.env", "ID=42\n")]);
    let env_file = outside.path().join("ci.env");
    let output = run(&[
        "run",
        &path_of(&directory),
        "--env-file",
        &env_file.display().to_string(),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(targets(&mock), ["/42"]);
}

#[test]
fn a_missing_env_file_exits_one_before_any_request() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/a"))),
    ]);
    let output = run(&[
        "run",
        &path_of(&directory),
        "--env-file",
        "/no/such/file.env",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("--env-file"));
    assert!(mock.requests().is_empty());
}

#[test]
fn allow_env_passes_a_process_variable_and_hides_it_in_the_report() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        (
            "a.yml",
            &request("A", 1, &mock.url("/{{APIMAN_CLI_TEST_TOKEN}}")),
        ),
        (
            "environments/ci.yml",
            "name: ci\nvariables:\n  - {name: APIMAN_CLI_TEST_TOKEN, secret: true}\n",
        ),
    ]);
    let token = "tok-7f3a9c2e";
    let without = apiman()
        .env("APIMAN_CLI_TEST_TOKEN", token)
        .args(["run", &path_of(&directory), "--env", "ci"])
        .output()
        .unwrap();
    assert_eq!(
        without.status.code(),
        Some(1),
        "an undeclared name is not read"
    );
    assert!(mock.requests().is_empty());

    for reporter in ["text", "json", "junit"] {
        let output = apiman()
            .env("APIMAN_CLI_TEST_TOKEN", token)
            .args([
                "run",
                &path_of(&directory),
                "--env",
                "ci",
                "--allow-env",
                "APIMAN_CLI_TEST_TOKEN",
                "--reporter",
                reporter,
            ])
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(0),
            "{reporter}: {} {}",
            text(&output.stdout),
            text(&output.stderr)
        );
        assert!(!text(&output.stdout).contains(token), "{reporter}");
    }
    assert!(
        targets(&mock)
            .iter()
            .all(|target| target == &format!("/{token}"))
    );
}

#[test]
fn env_accepts_a_path_and_a_zero_ram_limit_still_reports() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("A", 1, &mock.url("/{{mode}}"))),
    ]);
    // The environment file is outside the collection, so the scan does not read it as a request.
    let outside = tempfile::tempdir().unwrap();
    let env_file = outside.path().join("dev.yml");
    support::write_file(
        &env_file,
        "name: dev\nvariables:\n  - {name: mode, value: pathed}\n",
    );
    let output = run(&[
        "run",
        &path_of(&directory),
        "--env",
        &env_file.display().to_string(),
        "--max-ram-bytes",
        "0",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(targets(&mock), ["/pathed"]);
}

/// An environment of the workspace after a Git clone, which has no secret file (feature 007).
fn cloned(url: &str) -> tempfile::TempDir {
    let environment = "name: dev\n\nvariables:\n  - name: host\n    value: \"HOST\"\n  - secret: true\n    name: api_token\n\ndotEnvFilePath: .env.dev\n";
    collection(&[
        ("opencollection.yml", COLLECTION),
        ("plain.yml", &request("Plain", 1, "{{host}}/plain")),
        (
            "secret.yml",
            &request("Secret", 2, "{{host}}/{{api_token}}"),
        ),
        ("environments/dev.yml", &environment.replace("HOST", url)),
        (".env", "api_token=common\n"),
    ])
}

#[test]
fn a_missing_own_secret_file_stops_only_the_requests_with_a_secret() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = cloned(&mock.url(""));
    let plain = directory.path().join("plain.yml").display().to_string();
    let output = run(&["run", &plain, "--env", "dev"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(targets(&mock), ["/plain"]);

    let secret = directory.path().join("secret.yml").display().to_string();
    let output = run(&["run", &secret, "--env", "dev"]);
    assert_eq!(output.status.code(), Some(1));
    let out = text(&output.stdout) + &text(&output.stderr);
    assert!(
        out.contains("api_token") && !out.contains("common"),
        "{out}"
    );
    assert_eq!(targets(&mock), ["/plain"]);
}

/// FR-037: only the workspace uses the remembered environment.
#[test]
fn a_run_does_not_read_the_remembered_environment() {
    let runtime = runtime();
    let mock = server(&runtime, 200);
    let directory = cloned(&mock.url(""));
    let state = tempfile::tempdir().unwrap();
    let file = state.path().join("tui-apiman/environments.yml");
    let root = std::fs::canonicalize(directory.path()).unwrap();
    let remembered = format!("- collection: {:?}\n  environment: dev\n", path_text(&root));
    support::write_file(&file, &remembered);
    let plain = directory.path().join("plain.yml").display().to_string();
    let output = apiman()
        .args(["run", &plain])
        .env("XDG_STATE_HOME", state.path())
        .env("LOCALAPPDATA", state.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let out = text(&output.stdout) + &text(&output.stderr);
    assert!(out.contains("host"), "{out}");
    assert!(mock.requests().is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), remembered);
}
