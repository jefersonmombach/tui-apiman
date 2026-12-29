//! Sensitive headers and secret values (FR-048 to FR-055, FR-119).

use apiman_core::redact::Redactor;
use apiman_core::sanitize::sanitize;
use apiman_core::variables::VariableScopes;
use apiman_core::variables::dotenv::DotenvValues;
use apiman_core::variables::environment::Variable;

const NONE: [&str; 0] = [];

fn secrets(values: &[&str]) -> Redactor {
    Redactor::new(NONE, values, NONE)
}

#[test]
fn masks_the_default_and_custom_headers() {
    let redactor = Redactor::new(["X-Company-Token"], NONE, NONE);
    for name in [
        "AUTHORIZATION",
        "Proxy-Authorization",
        "cookie",
        "Set-Cookie",
        "X-Api-Key",
        "API-KEY",
        "x-company-TOKEN",
    ] {
        assert!(redactor.is_sensitive_header(name), "{name}");
        assert_eq!(redactor.header(name, "value"), "[REDACTED]", "{name}");
    }
    assert_eq!(redactor.header("Accept", "value"), "value");
}

#[test]
fn masks_overlapping_secrets_completely() {
    let redactor = secrets(&["abcdef", "cdefgh", "de"]);
    assert_eq!(redactor.text("<abcdefgh>"), "<[REDACTED]>");
    assert_eq!(redactor.text("abcdefabcdef"), "[REDACTED][REDACTED]");
    assert_eq!(redactor.text("de cdefgh"), "[REDACTED] [REDACTED]");
    // A marker is never damaged by a second secret.
    assert_eq!(secrets(&["abcdef", "ACT"]).text("abcdef"), "[REDACTED]");
}

#[test]
fn masks_secrets_and_long_values() {
    let mut scopes = VariableScopes::default();
    scopes.environment.push(Variable {
        name: "pin".into(),
        value: Some("42".into()),
        secret: true,
        disabled: false,
    });
    scopes.environment.push(Variable {
        name: "empty".into(),
        value: Some(String::new()),
        secret: true,
        disabled: false,
    });
    let text = "FIVE=12345\nSIX=123456\n";
    scopes.dotenv = DotenvValues::parse(text, ".env".as_ref()).unwrap();
    let values = scopes.redaction_values();
    let redactor = Redactor::new(NONE, &values.secrets, &values.limited);
    assert_eq!(
        redactor.text("42 12345 123456"),
        "[REDACTED] 12345 [REDACTED]"
    );
}

#[test]
fn masks_secrets_before_the_sanitizer_runs() {
    let redactor = secrets(&["a\u{1b}[2Jb"]);
    let text = "\u{1b}[2J a\u{1b}[2Jb";
    assert_eq!(sanitize(&redactor.text(text)), "\\u{1b}[2J [REDACTED]");
}

#[test]
fn masks_encoded_forms() {
    let redactor = secrets(&["p@ss \"word\"/1"]);
    for text in [
        "p@ss \"word\"/1",
        "p%40ss%20%22word%22%2F1",
        "p%40ss%20%22word%22%2f1",
        "p%40ss+%22word%22%2F1",
        r#"p@ss \"word\"/1"#,
    ] {
        assert_eq!(
            redactor.text(&format!("[{text}]")),
            "[[REDACTED]]",
            "{text}"
        );
    }
}
