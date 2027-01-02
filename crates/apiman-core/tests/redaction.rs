//! Sensitive headers and secret values (FR-048 to FR-055, FR-119).

use apiman_core::redact::{Redactor, credential_values};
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

/// The name of a token header is sensitive after the configuration is known (FR-066).
#[test]
fn a_token_header_can_become_sensitive_later() {
    let mut redactor = secrets(&["s3cret"]);
    assert_eq!(redactor.header("X-My-Auth", "value"), "value");
    redactor.add_header("X-My-Auth");
    assert_eq!(redactor.header("x-my-auth", "value"), "[REDACTED]");
    assert_eq!(redactor.text("a s3cret b"), "a [REDACTED] b");
}

/// Values that no redactor knows are masked by their name (FR-065).
#[test]
fn credential_names_mask_unknown_values() {
    for text in [
        "client_id=app&client_secret=unknown-1&password=unknown-1",
        r#"{"access_token": "unknown-1", "refresh_token":"unknown-1", "id_token" : "unknown-1"}"#,
        "https://api.example/a?code=unknown-1&x=1#access_token=unknown-1",
        "https://api.example/a?my_token=unknown-1",
    ] {
        let masked = credential_values(text, &["my_token"]);
        assert!(!masked.contains("unknown"), "{masked}");
        assert!(masked.contains("[REDACTED]"), "{masked}");
    }
    let plain = "the scope read is not valid, see https://id.example/help?page=2";
    assert_eq!(credential_values(plain, &[]), plain);
}
