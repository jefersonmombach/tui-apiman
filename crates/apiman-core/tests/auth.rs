//! The OAuth 2.0 section of a collection file: the official schema, unsupported values, and the
//! validation (FR-003 to FR-007, FR-015, FR-019).

use std::fs;
use std::path::Path;

use apiman_core::auth::{AuthConfig, AuthError, OAuth2Config, is_secret_parameter};
use apiman_core::collection::{Collection, PathAccess, WriteOptions, WriteOutcome};
use apiman_core::error::CoreError;
use apiman_core::yaml::Node;
use apiman_core::yaml::parse::parse;

const CLIENT: &str = "type: oauth2\nflow: client_credentials\n\
    accessTokenUrl: https://id.example/token\ncredentials:\n  clientId: app\n";

fn node(text: &str) -> Node {
    parse(text, Path::new("auth.yml")).unwrap().node
}

fn check(text: &str) -> Result<(), AuthError> {
    OAuth2Config::from_node(&node(text))?.validate()
}

/// The section with one key replaced or added, at a path with at most two parts.
fn with(base: &str, path: &str, value: &str) -> Node {
    fn set(node: &mut Node, keys: &[&str], value: Node) {
        let Node::Mapping(entries) = node else {
            panic!("the parent is a mapping");
        };
        let [key, rest @ ..] = keys else { return };
        if !entries.iter().any(|(name, _)| name == key) {
            entries.push(((*key).to_owned(), Node::mapping()));
        }
        let (_, child) = entries.iter_mut().find(|(name, _)| name == key).unwrap();
        if rest.is_empty() {
            *child = value;
        } else {
            set(child, rest, value);
        }
    }
    let mut tree = node(base);
    let keys: Vec<&str> = path.split('.').collect();
    set(&mut tree, &keys, node(value));
    tree
}

fn error_of(section: &Node) -> AuthError {
    OAuth2Config::from_node(section)
        .and_then(|config| config.validate())
        .unwrap_err()
}

#[test]
fn a_complete_section_of_each_grant_type_is_valid() {
    assert_eq!(check(CLIENT), Ok(()));
    let owner = CLIENT.replace("client_credentials", "resource_owner_password_credentials")
        + "resourceOwner: {username: ada, password: p}\n";
    assert_eq!(check(&owner), Ok(()));
    let code = CLIENT.replace("client_credentials", "authorization_code")
        + "authorizationUrl: https://id.example/authorize\n";
    assert_eq!(check(&code), Ok(()));
}

#[test]
fn each_rule_of_the_validation_gives_its_key() {
    let code = CLIENT.replace("client_credentials", "authorization_code")
        + "authorizationUrl: https://id.example/authorize\n";
    let owner = CLIENT.replace("client_credentials", "resource_owner_password_credentials")
        + "resourceOwner: {username: ada, password: p}\n";
    let parameter =
        |place: &str, name: &str| format!("[{{name: {name}, value: v, placement: {place}}}]");
    let sign_in = "additionalParameters.authorizationRequest";
    let token = "additionalParameters.accessTokenRequest";
    let refresh = "additionalParameters.refreshTokenRequest";
    let cases: Vec<(&str, &str, String, &str, &str)> = vec![
        (
            CLIENT,
            "flow",
            "implicit".into(),
            "unsupported_grant",
            "implicit",
        ),
        (
            CLIENT,
            "flow",
            "device_code".into(),
            "invalid_field",
            "flow",
        ),
        (CLIENT, "flow", "\"\"".into(), "missing_field", "flow"),
        (
            CLIENT,
            "tokenConfig.source",
            "id_token".into(),
            "unsupported_source",
            "id_token",
        ),
        (CLIENT, "scope", "[read]".into(), "invalid_field", "scope"),
        (
            CLIENT,
            "credentials.placement",
            "query".into(),
            "invalid_field",
            "credentials.placement",
        ),
        (
            CLIENT,
            "settings.autoFetchToken",
            "maybe".into(),
            "invalid_field",
            "settings.autoFetchToken",
        ),
        (
            &code,
            "pkce.method",
            "S512".into(),
            "invalid_field",
            "pkce.method",
        ),
        (
            CLIENT,
            "accessTokenUrl",
            "\"\"".into(),
            "missing_field",
            "accessTokenUrl",
        ),
        (
            CLIENT,
            "credentials.clientId",
            "\"\"".into(),
            "missing_field",
            "credentials.clientId",
        ),
        (
            &code,
            "authorizationUrl",
            "\"\"".into(),
            "missing_field",
            "authorizationUrl",
        ),
        (
            &owner,
            "resourceOwner.username",
            "\"\"".into(),
            "missing_field",
            "resourceOwner.username",
        ),
        (
            &owner,
            "resourceOwner.password",
            "\"\"".into(),
            "missing_field",
            "resourceOwner.password",
        ),
        (
            CLIENT,
            "accessTokenUrl",
            "ftp://id.example".into(),
            "invalid_address",
            "accessTokenUrl",
        ),
        (
            CLIENT,
            "refreshTokenUrl",
            "\"https://id.example/\\n\"".into(),
            "invalid_address",
            "refreshTokenUrl",
        ),
        (
            &code,
            "authorizationUrl",
            "javascript:alert(1)".into(),
            "invalid_address",
            "authorizationUrl",
        ),
        (
            CLIENT,
            token,
            parameter("body", "grant_type"),
            "reserved_parameter",
            "grant_type",
        ),
        (
            CLIENT,
            refresh,
            parameter("query", "client_secret"),
            "reserved_parameter",
            "client_secret",
        ),
        (
            CLIENT,
            token,
            parameter("header", "AUTHORIZATION"),
            "reserved_parameter",
            "AUTHORIZATION",
        ),
        (
            &code,
            sign_in,
            parameter("query", "state"),
            "reserved_parameter",
            "state",
        ),
        (
            &code,
            sign_in,
            parameter("body", "audience"),
            "parameter_place",
            "audience",
        ),
    ];
    for (base, path, value, key, argument) in cases {
        let error = error_of(&with(base, path, &value));
        assert_eq!(
            error.key(),
            format!("error.oauth2.{key}"),
            "{path}: {value}"
        );
        assert_eq!(error.args()[0].1, argument, "{path}: {value}");
    }
}

#[test]
fn the_comparison_of_body_names_is_exact() {
    let token = "additionalParameters.accessTokenRequest";
    let section = with(CLIENT, token, "[{name: Scope, value: v}]");
    let config = OAuth2Config::from_node(&section).unwrap();
    assert_eq!(config.validate(), Ok(()));
    assert!(!is_secret_parameter("Scope"));
}

fn request(auth: &str) -> String {
    let auth: String = auth.lines().map(|line| format!("    {line}\n")).collect();
    format!("info:\n  name: a\n  type: http\n\nhttp:\n  method: GET\n  url: u\n  auth:\n{auth}")
}

/// An unsupported value stays in the file until the user changes it (FR-015).
#[test]
fn a_save_keeps_unsupported_values() {
    for (section, key, argument) in [
        (
            "type: oauth2\nflow: implicit\nauthorizationUrl: https://id.example/a\n\
             credentials:\n  clientId: app\n",
            "error.oauth2.unsupported_grant",
            "implicit",
        ),
        (
            "type: oauth2\nflow: client_credentials\naccessTokenUrl: https://id.example/t\n\
             tokenConfig:\n  source: id_token\n",
            "error.oauth2.unsupported_source",
            "id_token",
        ),
        (
            "type: oauth2\nflow: device_code\naccessTokenUrl: https://id.example/t\n",
            "error.oauth2.invalid_field",
            "flow",
        ),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("a.yml");
        fs::write(&path, request(section)).unwrap();
        let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
        let mut document = (*collection.open(collection.items()[0].id).unwrap()).clone();
        document
            .set_field("url", Some(Node::string("changed")))
            .unwrap();
        let outcome = document.save(WriteOptions::default()).unwrap();
        assert_eq!(outcome, WriteOutcome::Written);
        let expected = request(section).replace("url: u\n", "url: changed\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);

        let error = CoreError::from(AuthConfig::from_node(document.field("auth")).unwrap_err());
        assert_eq!(error.key(), key);
        assert_eq!(error.args()[0].1, argument);
    }
}
