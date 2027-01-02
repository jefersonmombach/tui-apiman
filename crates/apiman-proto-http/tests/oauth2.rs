//! OAuth 2.0 with real HTTP messages and a mock identity provider on loopback (feature 006,
//! SC-002). The tests check the exact token calls and the exact API requests.

mod support;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use apiman_core::auth::address::query_pairs;
use apiman_core::auth::{PkceMethod, pkce};
use apiman_core::collection::{Collection, PathAccess};
use apiman_core::protocol::BoxFuture;
use apiman_engine::error::EngineError;
use apiman_engine::oauth2::{
    AuthorizationCode, NonInteractiveAuthorizer, OAuth2InteractiveAuthorizer, SignInRequest,
};
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::RunReport;
use apiman_engine::runner::{CollectionRunner, RunControl};
use apiman_proto_http::{HttpExecutor, HttpUiDescriptor};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use support::{Canned, Mock, Pki, Recorded, block_on, start, start_tls};
use tempfile::TempDir;

const TOKEN: &str = r#"{"access_token":"the-token","token_type":"Bearer","expires_in":3600}"#;

/// A server that is the identity provider at `/token` and the API at each other path.
async fn server() -> Mock {
    start(answer).await
}

fn answer(recorded: &Recorded) -> Canned {
    if recorded.target.starts_with("/token") {
        Canned::new(200, TOKEN)
    } else {
        Canned::new(200, "{}")
    }
}

/// A collection with one request. `url` is the address of the request, and `section` is the
/// authentication section without the type and the token address.
fn collection(url: &str, token_url: &str, section: &str, more: &str) -> TempDir {
    let directory = tempfile::tempdir().unwrap();
    let section: String = section
        .lines()
        .map(|line| format!("    {line}\n"))
        .collect();
    let text = format!(
        "info: {{name: a, type: http}}\nhttp:\n  url: \"{url}\"\n{more}  auth:\n    \
         type: oauth2\n    accessTokenUrl: \"{token_url}\"\n{section}"
    );
    fs::write(directory.path().join("a.yml"), text).unwrap();
    directory
}

async fn run(root: &Path, options: &RunOptions) -> RunReport {
    run_as(root, options, Arc::new(NonInteractiveAuthorizer)).await
}

async fn run_as(
    root: &Path,
    options: &RunOptions,
    user: Arc<dyn OAuth2InteractiveAuthorizer>,
) -> RunReport {
    let mut registry = ExecutorRegistry::new();
    registry
        .register_with_descriptor(
            Arc::new(HttpExecutor::new()),
            Arc::new(HttpUiDescriptor::default()),
        )
        .unwrap();
    CollectionRunner::new(Arc::new(registry))
        .with_authorizer(user)
        .run(
            &Collection::scan(root, &PathAccess::default()).unwrap(),
            RunTarget::Collection,
            options,
            &RunControl::default(),
        )
        .await
        .unwrap()
}

fn options() -> RunOptions {
    RunOptions {
        use_system_proxy: false,
        ..RunOptions::default()
    }
}

fn error_key(report: &RunReport) -> Option<&'static str> {
    report.steps[0].error.as_ref().map(|error| error.key)
}

/// Runs one request and returns the requests that the server received.
async fn exchange(path: &str, section: &str, more: &str) -> Vec<Recorded> {
    let mock = server().await;
    let directory = collection(&mock.url(path), &mock.url("/token"), section, more);
    let report = run(directory.path(), &options()).await;
    assert_eq!(error_key(&report), None, "{section}");
    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "{section}");
    requests
}

const CLIENT: &str = "flow: client_credentials\ncredentials: {clientId: app, clientSecret: pass}\n";

#[test]
fn client_credentials_follow_the_standard() {
    block_on(async {
        // Each value is encoded for a form before the header (RFC 6749, section 2.3.1).
        let section = "flow: client_credentials\n\
             credentials: {clientId: \"my app\", clientSecret: \"p:w/é\"}\nscope: read write\n";
        let requests = exchange("/api", section, "").await;
        let call = &requests[0];
        assert_eq!(
            (call.method.as_str(), call.target.as_str()),
            ("POST", "/token")
        );
        assert_eq!(call.header("accept"), Some("application/json"));
        assert_eq!(
            call.header("content-type"),
            Some("application/x-www-form-urlencoded")
        );
        let basic = STANDARD.encode("my+app:p%3Aw%2F%C3%A9");
        assert_eq!(
            call.header("authorization"),
            Some(format!("Basic {basic}").as_str())
        );
        assert_eq!(call.body, b"grant_type=client_credentials&scope=read+write");
        assert_eq!(requests[1].target, "/api");
        assert_eq!(
            requests[1].header("authorization"),
            Some("Bearer the-token")
        );

        let body = "flow: client_credentials\n\
             credentials: {clientId: app, clientSecret: pass, placement: body}\n";
        let call = &exchange("/api", body, "").await[0];
        assert_eq!(call.header("authorization"), None);
        assert_eq!(
            call.body,
            b"grant_type=client_credentials&client_id=app&client_secret=pass"
        );

        let public = "flow: client_credentials\ncredentials: {clientId: app}\n";
        let call = &exchange("/api", public, "").await[0];
        assert_eq!(call.header("authorization"), None);
        assert_eq!(call.body, b"grant_type=client_credentials&client_id=app");
    });
}

#[test]
fn password_credentials_send_the_user() {
    block_on(async {
        let section = "flow: resource_owner_password_credentials\n\
             credentials: {clientId: app, clientSecret: pass}\n\
             resourceOwner: {username: \"ana@x\", password: \"a b&c\"}\n";
        let call = &exchange("/api", section, "").await[0];
        assert_eq!(
            call.body,
            b"grant_type=password&username=ana%40x&password=a+b%26c"
        );
        assert!(call.header("authorization").unwrap().starts_with("Basic "));
    });
}

#[test]
fn extra_parameters_go_to_their_place() {
    block_on(async {
        let section = format!(
            "{CLIENT}additionalParameters:\n  accessTokenRequest:\n\
             \x20   - {{name: audience, value: \"a b\", placement: body}}\n\
             \x20   - {{name: tenant, value: t1, placement: query}}\n\
             \x20   - {{name: X-Realm, value: r1, placement: header}}\n"
        );
        let call = &exchange("/api", &section, "").await[0];
        assert_eq!(call.target, "/token?tenant=t1");
        assert_eq!(call.header("x-realm"), Some("r1"));
        assert_eq!(call.body, b"grant_type=client_credentials&audience=a+b");
    });
}

#[test]
fn the_token_goes_to_the_configured_place() {
    block_on(async {
        let header = format!("{CLIENT}tokenConfig: {{placement: {{header: X-Token}}}}\n");
        let request = &exchange("/api", &header, "").await[1];
        assert_eq!(request.header("x-token"), Some("Bearer the-token"));
        assert_eq!(request.header("authorization"), None);

        // The pairs with the same name are replaced, and the other pairs stay.
        let query = format!("{CLIENT}tokenConfig: {{placement: {{query: access_token}}}}\n");
        let params = "  params: [{name: access_token, value: old, type: query}]\n";
        let request = &exchange("/api?access_token=older&b=1", &query, params).await[1];
        assert_eq!(request.target, "/api?b=1&access_token=the-token");
        assert_eq!(request.header("authorization"), None);
    });
}

#[test]
fn the_token_replaces_a_header_with_the_same_name() {
    block_on(async {
        let headers = "  headers: [{name: authorization, value: old}, {name: X-Other, value: a}]\n";
        let request = &exchange("/api", CLIENT, headers).await[1];
        let values: Vec<&str> = request
            .headers
            .iter()
            .filter(|(name, _)| name == "authorization")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(values, ["Bearer the-token"]);
        assert_eq!(request.header("x-other"), Some("a"));
    });
}

#[test]
fn a_custom_prefix_comes_from_the_collection_file() {
    block_on(async {
        for (prefix, expected) in [("Token", "Token the-token"), ("\"\"", "the-token")] {
            let mock = server().await;
            let directory = collection(&mock.url("/api"), &mock.url("/token"), CLIENT, "");
            let text = format!(
                "opencollection: 1.0.0\ninfo: {{name: c}}\nextensions:\n  tui-apiman:\n    \
                 oauth2: {{tokenPrefixes: {{a.yml: {prefix}}}}}\n"
            );
            fs::write(directory.path().join("opencollection.yml"), text).unwrap();
            let report = run(directory.path(), &options()).await;
            assert_eq!(error_key(&report), None);
            assert_eq!(mock.requests()[1].header("authorization"), Some(expected));
        }
    });
}

/// A token call never follows a redirect, because the call contains credentials.
#[test]
fn a_redirect_of_the_token_address_is_an_error() {
    block_on(async {
        let other = server().await;
        let location = other.url("/token");
        let mock = start(move |_: &Recorded| Canned {
            status: 307,
            headers: vec![("Location".to_owned(), location.clone())],
            body: Vec::new(),
        })
        .await;
        let directory = collection(&mock.url("/api"), &mock.url("/token"), CLIENT, "");
        let report = run(directory.path(), &options()).await;
        assert_eq!(error_key(&report), Some("error.oauth2.token_redirect"));
        assert_eq!((mock.requests().len(), other.requests().len()), (1, 0));
    });
}

/// FR-028: a different server never receives the token.
#[test]
fn a_redirect_to_a_different_server_drops_the_token() {
    block_on(async {
        for (placement, name) in [
            ("{header: Authorization}", "authorization"),
            ("{header: X-Token}", "x-token"),
            ("{query: access_token}", ""),
        ] {
            let other = server().await;
            let location = other.url("/end");
            let mock = start(move |recorded: &Recorded| {
                if recorded.target.starts_with("/token") {
                    return Canned::new(200, TOKEN);
                }
                Canned {
                    status: 302,
                    headers: vec![("Location".to_owned(), location.clone())],
                    body: Vec::new(),
                }
            })
            .await;
            let section = format!("{CLIENT}tokenConfig: {{placement: {placement}}}\n");
            let directory = collection(&mock.url("/api"), &mock.url("/token"), &section, "");
            let report = run(directory.path(), &options()).await;
            assert_eq!(error_key(&report), None, "{placement}");
            let first = format!("{:?}", mock.requests()[1]);
            assert!(first.contains("the-token"), "{placement}");
            let received = other.requests();
            assert_eq!(received.len(), 1, "{placement}");
            assert_eq!(received[0].header(name), None, "{placement}");
            let second = format!("{received:?}");
            assert!(!second.contains("the-token"), "{placement}: {second}");
        }
    });
}

/// A redirect on the same server keeps the token in the header.
#[test]
fn a_redirect_on_the_same_server_keeps_the_token_header() {
    block_on(async {
        let mock = start(|recorded: &Recorded| match recorded.target.as_str() {
            "/api" => Canned {
                status: 302,
                headers: vec![("Location".to_owned(), "/end".to_owned())],
                body: Vec::new(),
            },
            _ => answer(recorded),
        })
        .await;
        let directory = collection(&mock.url("/api"), &mock.url("/token"), CLIENT, "");
        run(directory.path(), &options()).await;
        let end = mock.requests().pop().unwrap();
        assert_eq!(end.target, "/end");
        assert_eq!(end.header("authorization"), Some("Bearer the-token"));
    });
}

#[test]
fn a_large_token_response_makes_no_file() {
    block_on(async {
        let limit = 1024 * 1024;
        let temp = tempfile::tempdir().unwrap();
        for (size, expected) in [
            (limit, None),
            (limit + 1, Some("error.response.too_large")),
            (3 * limit, Some("error.response.too_large")),
        ] {
            let mock = start(move |recorded: &Recorded| {
                let mut body = answer(recorded);
                if recorded.target == "/token" {
                    // Spaces after the object keep the JSON text valid.
                    body.body.resize(size, b' ');
                }
                body
            })
            .await;
            let directory = collection(&mock.url("/api"), &mock.url("/token"), CLIENT, "");
            let options = RunOptions {
                // Each byte of a normal response would go to a file.
                ram_limit: 1,
                temp_dir: Some(temp.path().to_path_buf()),
                ..options()
            };
            let report = run(directory.path(), &options).await;
            assert_eq!(error_key(&report), expected, "{size}");
            if expected.is_some() {
                assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0, "{size}");
            }
        }
    });
}

#[test]
fn a_token_call_uses_the_certificate_authority_of_the_run() {
    block_on(async {
        let pki = Pki::new();
        let mock = start_tls(&pki, None, answer).await;
        let base = format!("https://localhost:{}", mock.address.port());
        let directory = collection(&format!("{base}/api"), &format!("{base}/token"), CLIENT, "");
        pki.write(directory.path());

        let report = run(directory.path(), &options()).await;
        assert!(error_key(&report).unwrap().starts_with("error.http."));
        assert!(mock.requests().is_empty());

        let mut options = options();
        options.tls.ca_path = Some(directory.path().join("server.pem"));
        let report = run(directory.path(), &options).await;
        assert_eq!(error_key(&report), None);
        assert_eq!(mock.requests().len(), 2);
    });
}

/// A user that signs in immediately. It keeps the parameters of the sign-in address, as an identity
/// provider does.
#[derive(Default)]
struct User(Mutex<Vec<(String, String)>>);

impl User {
    fn value(&self, name: &str) -> String {
        let pairs = self.0.lock().unwrap();
        let pair = pairs.iter().find(|(key, _)| key == name);
        pair.unwrap_or_else(|| panic!("no {name}")).1.clone()
    }
}

impl OAuth2InteractiveAuthorizer for User {
    fn authorize<'a>(
        &'a self,
        request: &'a SignInRequest,
    ) -> BoxFuture<'a, Result<AuthorizationCode, EngineError>> {
        let (_, query) = request.address().split_once('?').unwrap();
        *self.0.lock().unwrap() = query_pairs(query);
        let query = format!("code=code%2F1%2Ba&state={}", self.value("state"));
        Box::pin(async move { request.accept_callback(&query) })
    }
}

/// SC-002: the code exchange with PKCE, as an identity provider checks it (RFC 6749, section
/// 4.1.3, and RFC 7636, section 4.6).
#[test]
fn an_authorization_code_is_exchanged_with_the_pkce_secret() {
    block_on(async {
        for (placement, client) in [
            ("basic_auth_header", ""),
            ("body", "&client_id=app&client_secret=pass"),
        ] {
            let mock = server().await;
            let section = format!(
                "flow: authorization_code\nauthorizationUrl: \"{}\"\nscope: read write\n\
                 callbackUrl: \"http://127.0.0.1:9999/cb\"\n\
                 credentials: {{clientId: app, clientSecret: pass, placement: {placement}}}\n",
                mock.url("/authorize?tenant=one")
            );
            let directory = collection(&mock.url("/api"), &mock.url("/token"), &section, "");
            let user = Arc::new(User::default());
            let report = run_as(directory.path(), &options(), user.clone()).await;
            assert_eq!(error_key(&report), None);

            for (name, value) in [
                ("tenant", "one"),
                ("response_type", "code"),
                ("client_id", "app"),
                ("redirect_uri", "http://127.0.0.1:9999/cb"),
                ("scope", "read write"),
                ("code_challenge_method", "S256"),
            ] {
                assert_eq!(user.value(name), value);
            }
            // The application opens no address itself, so the server sees only two requests.
            let requests = mock.requests();
            assert_eq!(requests.len(), 2);
            let body = String::from_utf8(requests[0].body.clone()).unwrap();
            let fields = query_pairs(&body);
            let field = |name: &str| {
                let pair = fields.iter().find(|(key, _)| key == name);
                pair.unwrap_or_else(|| panic!("no {name} in {body}"))
                    .1
                    .clone()
            };
            assert_eq!(field("grant_type"), "authorization_code");
            assert_eq!(field("code"), "code/1+a");
            assert_eq!(field("redirect_uri"), "http://127.0.0.1:9999/cb");
            let verifier = field("code_verifier");
            assert!((43..=128).contains(&verifier.len()), "{verifier}");
            let challenge = pkce::challenge(PkceMethod::S256, &verifier);
            assert_eq!(challenge, user.value("code_challenge"));
            assert_ne!(challenge, verifier);
            assert!(body.ends_with(client), "{body}");
            let basic = format!("Basic {}", STANDARD.encode("app:pass"));
            let header = client.is_empty().then_some(basic.as_str());
            assert_eq!(requests[0].header("authorization"), header);
            assert_eq!(
                requests[1].header("authorization"),
                Some("Bearer the-token")
            );
        }
    });
}
