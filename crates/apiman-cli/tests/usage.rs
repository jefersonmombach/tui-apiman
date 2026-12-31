//! Help, version, usage errors, and the locale choice (FR-026, FR-027, FR-062, FR-063, FR-092).

mod support;

use support::{apiman, run, text};

#[test]
fn help_prints_the_main_help() {
    for args in [&["--help"][..], &["-h"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        let out = text(&output.stdout);
        assert!(out.contains("Usage: apiman"), "{out}");
        assert_eq!(
            out.contains("no terminal interface"),
            !cfg!(feature = "tui"),
            "{out}"
        );
        assert!(output.stderr.is_empty());
    }
}

/// A headless build prints the main help without a command. An interactive build opens the
/// workspace, which needs a terminal, so the test has none and it fails with exit code 1.
#[cfg(not(feature = "tui"))]
#[test]
fn no_command_prints_the_main_help_in_a_headless_build() {
    let output = run(&[]);
    assert_eq!(output.status.code(), Some(0));
    let out = text(&output.stdout);
    assert!(out.contains("Usage: apiman"), "{out}");
    assert!(out.contains("no terminal interface"), "{out}");
    assert!(output.stderr.is_empty());
}

#[cfg(feature = "tui")]
#[test]
fn no_command_without_a_terminal_refuses_to_open_the_workspace() {
    let output = run(&[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let err = text(&output.stderr);
    assert!(err.contains("interactive terminal"), "{err}");
}

#[test]
fn run_help_prints_the_run_help() {
    let output = run(&["run", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(text(&output.stdout).contains("Usage: apiman run <TARGET>"));
}

#[test]
fn version_prints_the_version() {
    for args in [&["--version"][..], &["-V"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(
            text(&output.stdout),
            format!("apiman {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn each_usage_error_exits_with_two_and_writes_to_stderr_only() {
    let cases: &[&[&str]] = &[
        &["frob"],
        &["run"],
        &["run", "a", "b"],
        &["run", "--nope", "t"],
        &["run", "--env"],
        &["run", "--no-proxy=yes", "t"],
        &["run", "--timeout", "0", "t"],
        &["run", "--reporter", "xml", "t"],
        &["run", "--client-cert", "c.pem", "t"],
        &["run", "--ignore-default-trust-store", "t"],
    ];
    for args in cases {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let err = text(&output.stderr);
        assert!(err.starts_with("error: "), "{err}");
        assert!(err.contains("apiman --help"), "{err}");
    }
}

#[test]
fn secret_values_never_appear_in_usage_errors() {
    let secret = "s3cr3t-value";
    for args in [
        vec!["run", "--var", secret, "t"],
        vec!["run", "--allow-env", "s3cr3t value", "t"],
        vec!["run", "--reporter", secret, "t"],
        vec![secret, "run"],
        vec!["run", "t", secret],
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(!text(&output.stderr).contains("s3cr3t"), "{args:?}");
        assert!(!text(&output.stdout).contains("s3cr3t"), "{args:?}");
    }
}

#[test]
fn an_unknown_locale_warns_and_keeps_the_exit_code() {
    let output = run(&["--locale", "zz", "--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(text(&output.stderr).contains("zz"));
    let quiet = run(&["--locale", "zz", "--quiet", "--version"]);
    assert!(quiet.stderr.is_empty());
    let usage = run(&["--locale", "zz", "frob"]);
    assert_eq!(usage.status.code(), Some(2));
}

#[test]
fn the_flag_locale_has_priority_over_the_environment() {
    let output = apiman()
        .env("APIMAN_LOCALE", "yy")
        .args(["--locale", "zz", "--version"])
        .output()
        .unwrap();
    let err = text(&output.stderr);
    assert!(err.contains("zz") && !err.contains("yy"), "{err}");

    let environment = apiman()
        .env("APIMAN_LOCALE", "yy")
        .arg("--version")
        .output()
        .unwrap();
    assert!(text(&environment.stderr).contains("yy"));
}

#[test]
fn each_supplied_language_translates_the_help_and_the_errors() {
    for (locale, usage, hint) in [
        ("pt-BR", "Uso: apiman [OPÇÕES] <COMANDO>", "para ver o uso"),
        ("es", "Uso: apiman [OPCIONES] <COMANDO>", "para ver el uso"),
    ] {
        let help = run(&["--locale", locale, "--help"]);
        assert!(text(&help.stdout).contains(usage), "{locale}");
        assert!(help.stderr.is_empty(), "{locale}: no warning");
        let error = run(&["--locale", locale, "frob"]);
        assert_eq!(error.status.code(), Some(2));
        assert!(text(&error.stderr).contains(hint), "{locale}");
    }
}

#[test]
fn the_run_command_ignores_the_saved_language() {
    let config = tempfile::tempdir().unwrap();
    std::fs::create_dir(config.path().join("tui-apiman")).unwrap();
    std::fs::write(
        config.path().join("tui-apiman/preferences.yml"),
        "language: pt-BR\n",
    )
    .unwrap();
    let output = apiman()
        .env("XDG_CONFIG_HOME", config.path())
        .args(["run", "/no/such/collection"])
        .output()
        .unwrap();
    let err = text(&output.stderr);
    assert!(err.contains("error: "), "{err}");
}
