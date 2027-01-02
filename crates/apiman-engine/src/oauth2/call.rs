//! The token calls. A token call is a request model that the HTTP executor sends, so it uses the
//! same certificates, proxy, and TLS rules as all other requests (R5).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use apiman_core::auth::address::{add_query, basic_credentials, encode};
use apiman_core::auth::{
    AuthError, ExtraParameter, OAuth2Config, OAuth2CredentialsPlacement, OAuth2Token,
    OAuth2TokenPlacement, ParameterPlace,
};
use apiman_core::protocol::{ExecutionContext, ProtocolKind};
use apiman_core::redact::{Redactor, credential_values};
use apiman_core::request::{Header, RequestModel, RequestOptions};
use apiman_core::response::ResponseModel;
use apiman_core::sanitize::sanitize;
use apiman_core::yaml::Node;
use serde_json::{Map, Value};

use super::store::now;
use crate::error::EngineError;
use crate::registry::ExecutorRegistry;
use crate::secrets::Secrets;

/// The maximum size of a token response. It stays in RAM (FR-022).
const RESPONSE_LIMIT: u64 = 1024 * 1024;
/// The maximum number of characters of a text from the identity provider.
const PROVIDER_TEXT_CHARS: usize = 256;

/// What a token call gives to the identity provider.
pub(super) enum Grant<'a> {
    ClientCredentials,
    PasswordCredentials,
    Code {
        code: &'a str,
        /// The same text as in the sign-in address.
        redirect_uri: &'a str,
        verifier: Option<&'a str>,
    },
    Refresh {
        token: &'a str,
    },
}

impl Grant<'_> {
    /// The address of the call.
    pub(super) fn address<'a>(&self, config: &'a OAuth2Config) -> &'a str {
        match (self, &config.refresh_url) {
            (Self::Refresh { .. }, Some(address)) => address,
            _ => &config.token_url,
        }
    }

    /// The standard body fields in the order of token-calls.md.
    fn fields<'a>(&'a self, config: &'a OAuth2Config) -> Vec<(&'a str, &'a str)> {
        let text = |value: &'a Option<String>| value.as_deref().unwrap_or_default();
        let mut fields = match self {
            Self::ClientCredentials => vec![("grant_type", "client_credentials")],
            Self::PasswordCredentials => vec![
                ("grant_type", "password"),
                ("username", text(&config.username)),
                ("password", text(&config.password)),
            ],
            Self::Code {
                code,
                redirect_uri,
                verifier,
            } => {
                let mut fields = vec![
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                ];
                fields.extend(verifier.map(|verifier| ("code_verifier", verifier)));
                fields
            }
            Self::Refresh { token } => {
                vec![("grant_type", "refresh_token"), ("refresh_token", token)]
            }
        };
        let with_scope = matches!(self, Self::ClientCredentials | Self::PasswordCredentials);
        if let Some(scope) = config.scope.as_deref().filter(|_| with_scope) {
            fields.push(("scope", scope));
        }
        fields
    }

    fn parameters<'a>(&self, config: &'a OAuth2Config) -> &'a [ExtraParameter] {
        match self {
            Self::Refresh { .. } => &config.refresh_parameters,
            _ => &config.token_parameters,
        }
    }
}

fn mapping(entries: Vec<(&str, Node)>) -> Node {
    Node::Mapping(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

/// The form of a client value in the `Basic` header. RFC 6749, section 2.3.1, requires the form
/// encoding before the base64 encoding. In this encoding, a space is a plus sign.
fn basic_values(config: &OAuth2Config, secret: &str) -> (String, String) {
    let form = |text: &str| encode(text).replace("%20", "+");
    (form(&config.client_id), form(secret))
}

/// The request of a token call. `options` has the certificates, the proxy, the TLS settings, and
/// the timeout of the request that needs the token.
pub(super) fn request(
    config: &OAuth2Config,
    grant: &Grant<'_>,
    options: &RequestOptions,
) -> RequestModel {
    let mut fields = grant.fields(config);
    let mut auth = None;
    match (&config.client_secret, config.credentials_placement) {
        (Some(secret), OAuth2CredentialsPlacement::BasicAuthHeader) => {
            let (username, password) = basic_values(config, secret);
            auth = Some(mapping(vec![
                ("type", Node::string("basic")),
                ("username", Node::string(username)),
                ("password", Node::string(password)),
            ]));
        }
        (Some(secret), OAuth2CredentialsPlacement::Body) => {
            fields.push(("client_id", &config.client_id));
            fields.push(("client_secret", secret));
        }
        (None, _) => fields.push(("client_id", &config.client_id)),
    }

    let mut query = Vec::new();
    let mut headers = Vec::new();
    for parameter in grant.parameters(config) {
        let (name, value) = (parameter.name.as_str(), parameter.value.as_str());
        match parameter.place {
            ParameterPlace::Body => fields.push((name, value)),
            ParameterPlace::Query => query.push((name, value)),
            ParameterPlace::Header => headers.push(Header {
                name: name.to_owned(),
                value: value.to_owned(),
                disabled: false,
            }),
        }
    }
    if !headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case("accept"))
    {
        headers.push(Header {
            name: "Accept".to_owned(),
            value: "application/json".to_owned(),
            disabled: false,
        });
    }

    let data = fields
        .iter()
        .map(|(name, value)| {
            mapping(vec![
                ("name", Node::string(*name)),
                ("value", Node::string(*value)),
            ])
        })
        .collect();
    let body = mapping(vec![
        ("type", Node::string("form-urlencoded")),
        ("data", Node::Sequence(data)),
    ]);
    let mut payload = vec![
        ("method", Node::string("POST")),
        (
            "url",
            Node::string(add_query(grant.address(config), &query)),
        ),
        ("body", body),
    ];
    payload.extend(auth.map(|auth| ("auth", auth)));

    let mut request = RequestModel::new("", ProtocolKind::HTTP);
    request.headers = headers;
    request.payload = mapping(payload);
    request.options = options.clone();
    // The executor returns a redirect, and the credentials go to no other address (FR-021).
    request.options.max_redirects = 0;
    request.options.use_cookie_jar = false;
    request
}

/// The secret texts of a configuration in all forms that a token call sends.
pub(super) fn secrets(config: &OAuth2Config) -> Vec<String> {
    let mut secrets: Vec<String> = config.secrets().into_iter().map(str::to_owned).collect();
    if let Some(secret) = &config.client_secret {
        let (username, password) = basic_values(config, secret);
        secrets.push(basic_credentials(&username, &password));
        secrets.push(password);
    }
    secrets
}

/// The fixed parts of all token calls of one step.
pub(super) struct Caller<'a> {
    pub(super) registry: &'a ExecutorRegistry,
    /// The secrets for the masks. The token store in it gets each new secret.
    pub(super) secrets: &'a Secrets,
    pub(super) options: &'a RequestOptions,
    pub(super) collection_root: Option<&'a Path>,
    pub(super) timeout: Duration,
}

impl Caller<'_> {
    /// Sends one token call and reads its response.
    pub(super) async fn token(
        &self,
        config: &OAuth2Config,
        grant: &Grant<'_>,
    ) -> Result<OAuth2Token, EngineError> {
        let executor = self.registry.executor(&ProtocolKind::HTTP)?;
        let request = request(config, grant, self.options);
        let store = &self.secrets.tokens;
        store.add_secrets(executor.derived_secrets(&request));
        let context = ExecutionContext {
            ram_limit: RESPONSE_LIMIT,
            temp_dir: None,
            collection_root: self.collection_root.map(Path::to_path_buf),
            body_limit: Some(RESPONSE_LIMIT),
        };
        let call = executor.execute(&request, &context);
        let response = tokio::time::timeout(self.timeout, call)
            .await
            .map_err(|_| AuthError::TokenTimeout {
                timeout_ms: self.timeout.as_millis(),
            })??;
        self.read(config, &response)
    }

    /// Reads a token response in the sequence of token-calls.md.
    fn read(
        &self,
        config: &OAuth2Config,
        response: &ResponseModel,
    ) -> Result<OAuth2Token, EngineError> {
        let status = response.status;
        if (300..400).contains(&status) {
            return Err(AuthError::TokenRedirect { status }.into());
        }
        let bytes = response.body.bytes().unwrap_or_default();
        let fields = match serde_json::from_slice(bytes) {
            Ok(Value::Object(fields)) => Some(fields),
            _ => None,
        };
        if let Some(fields) = &fields {
            // An error response can also contain a token, so the mask gets it first.
            for name in ["access_token", "refresh_token", "id_token"] {
                let secret = text(fields, name).map(str::to_owned);
                self.secrets.tokens.add_secrets(secret);
            }
            if let Some(error) = fields.get("error").filter(|error| !error.is_null()) {
                let code = match error {
                    Value::String(code) => code.clone(),
                    other => other.to_string(),
                };
                let description = text(fields, "error_description").unwrap_or_default();
                let redactor = self.secrets.redactor();
                return Err(provider_error(&redactor, config, &code, description).into());
            }
        }
        if !(200..300).contains(&status) {
            return Err(AuthError::TokenStatus { status }.into());
        }
        let fields = fields.ok_or(AuthError::TokenResponse)?;
        let access_token = text(&fields, "access_token").ok_or(AuthError::TokenMissing)?;
        if !access_token
            .bytes()
            .all(|byte| (0x20..=0x7e).contains(&byte))
        {
            return Err(AuthError::TokenCharacters.into());
        }
        let obtained_at = now();
        Ok(OAuth2Token {
            access_token: access_token.into(),
            token_type: text(&fields, "token_type").map(str::to_owned),
            refresh_token: text(&fields, "refresh_token").map(Arc::from),
            // The identity provider can put a secret in this text too.
            scope: text(&fields, "scope")
                .map(|scope| masked_text(&self.secrets.redactor(), &query_names(config), scope)),
            obtained_at,
            expires_at: lifetime(&fields).and_then(|life| obtained_at.checked_add(life)),
        })
    }
}

/// The error of an identity provider. Its text goes through the mask by value, the mask by name,
/// and the sanitizer (FR-069).
pub(super) fn provider_error(
    redactor: &Redactor,
    config: &OAuth2Config,
    code: &str,
    description: &str,
) -> AuthError {
    let names = query_names(config);
    AuthError::Provider {
        code: provider_text(redactor, &names, code),
        description: provider_text(redactor, &names, description),
    }
}

/// The name of the query parameter that has the token.
fn query_names(config: &OAuth2Config) -> Vec<&str> {
    match &config.token_placement {
        OAuth2TokenPlacement::QueryParam { name } => vec![name],
        OAuth2TokenPlacement::Header { .. } => Vec::new(),
    }
}

/// A text from the identity provider with the mask by value and the mask by name.
fn masked_text(redactor: &Redactor, query_names: &[&str], text: &str) -> String {
    let masked = redactor.text(text);
    credential_values(&masked, query_names).to_string()
}

/// A safe and short form of a text from the identity provider.
fn provider_text(redactor: &Redactor, query_names: &[&str], text: &str) -> String {
    sanitize(&masked_text(redactor, query_names, text))
        .chars()
        .take(PROVIDER_TEXT_CHARS)
        .collect()
}

/// A text field that is not empty.
fn text<'a>(fields: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    fields
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// The value of `expires_in`: a number, or a text with a number (R9).
fn lifetime(fields: &Map<String, Value>) -> Option<Duration> {
    let seconds = match fields.get("expires_in")? {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => text.trim().parse().ok()?,
        _ => return None,
    };
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(test)]
mod tests {
    use apiman_core::response::ResponseBodyWriter;

    use super::*;
    use crate::oauth2::test_section;

    const PARAMETERS: &str = "additionalParameters:\n  accessTokenRequest:\n    \
        - {name: audience, value: api}\n    \
        - {name: tenant, value: a b, placement: query}\n    \
        - {name: X-Extra, value: h, placement: header}\n";

    fn config(more: &str) -> OAuth2Config {
        OAuth2Config::from_node(&test_section(more)).unwrap()
    }

    type Pairs = Vec<(String, String)>;

    /// The body fields, the address, and the headers of a token call.
    fn parts(config: &OAuth2Config, grant: &Grant<'_>) -> (Pairs, String, Pairs) {
        let request = request(config, grant, &RequestOptions::default());
        let text = |node: &Node, key: &str| node.get(key).unwrap().as_str().unwrap().to_owned();
        let data = request.payload.get_path(&["body", "data"]).unwrap();
        let fields = data.as_sequence().unwrap().iter();
        (
            fields
                .map(|field| (text(field, "name"), text(field, "value")))
                .collect(),
            text(&request.payload, "url"),
            request
                .headers
                .iter()
                .map(|header| (header.name.clone(), header.value.clone()))
                .collect(),
        )
    }

    fn pairs(list: &[(&str, &str)]) -> Pairs {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn client_credentials_are_form_encoded_in_the_header() {
        let config = config("credentials: {clientId: a b, clientSecret: \"s:+\"}\nscope: r w\n");
        let (fields, url, headers) = parts(&config, &Grant::ClientCredentials);
        assert_eq!(
            fields,
            pairs(&[("grant_type", "client_credentials"), ("scope", "r w")])
        );
        assert_eq!(url, "https://id.example/token");
        assert_eq!(headers, pairs(&[("Accept", "application/json")]));
        let request = request(
            &config,
            &Grant::ClientCredentials,
            &RequestOptions::default(),
        );
        let auth = |key| request.payload.get_path(&["auth", key]).unwrap().as_str();
        assert_eq!(auth("type"), Some("basic"));
        assert_eq!(auth("username"), Some("a+b"));
        assert_eq!(auth("password"), Some("s%3A%2B"));
        assert!(secrets(&config).contains(&"s%3A%2B".to_owned()));
        assert_eq!(request.options.max_redirects, 0);
        assert!(!request.options.use_cookie_jar);
    }

    #[test]
    fn client_credentials_can_be_in_the_body() {
        let config = config("credentials: {clientId: app, clientSecret: s, placement: body}\n");
        let grant = Grant::ClientCredentials;
        assert_eq!(
            parts(&config, &grant).0,
            pairs(&[
                ("grant_type", "client_credentials"),
                ("client_id", "app"),
                ("client_secret", "s"),
            ])
        );
        let request = request(&config, &grant, &RequestOptions::default());
        assert!(request.payload.get("auth").is_none());
    }

    #[test]
    fn a_configuration_without_a_secret_has_the_client_id_in_the_body() {
        let (fields, ..) = parts(&config(""), &Grant::ClientCredentials);
        assert_eq!(
            fields,
            pairs(&[("grant_type", "client_credentials"), ("client_id", "app")])
        );
    }

    #[test]
    fn password_credentials_have_the_owner_before_the_scope() {
        let config = config(
            "flow: resource_owner_password_credentials\n\
             resourceOwner: {username: ada, password: p}\nscope: read\n",
        );
        assert_eq!(
            parts(&config, &Grant::PasswordCredentials).0,
            pairs(&[
                ("grant_type", "password"),
                ("username", "ada"),
                ("password", "p"),
                ("scope", "read"),
                ("client_id", "app"),
            ])
        );
    }

    #[test]
    fn a_code_exchange_has_the_verifier_only_with_pkce() {
        let grant = |verifier| Grant::Code {
            code: "c",
            redirect_uri: "http://127.0.0.1/cb",
            verifier,
        };
        let mut expected = pairs(&[
            ("grant_type", "authorization_code"),
            ("code", "c"),
            ("redirect_uri", "http://127.0.0.1/cb"),
            ("code_verifier", "v"),
            ("client_id", "app"),
        ]);
        // The scope belongs to the sign-in address.
        let config = config("scope: read\n");
        assert_eq!(parts(&config, &grant(Some("v"))).0, expected);
        expected.remove(3);
        assert_eq!(parts(&config, &grant(None)).0, expected);
    }

    #[test]
    fn a_refresh_uses_its_own_address_and_parameters() {
        let grant = Grant::Refresh { token: "r" };
        let fields = pairs(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", "r"),
            ("client_id", "app"),
        ]);
        let (body, url, _) = parts(&config(PARAMETERS), &grant);
        assert_eq!((body, url.as_str()), (fields, "https://id.example/token"));
        let config = config(
            "refreshTokenUrl: https://id.example/refresh\nadditionalParameters:\n  \
             refreshTokenRequest: [{name: audience, value: api}]\n",
        );
        let (body, url, _) = parts(&config, &grant);
        assert_eq!(url, "https://id.example/refresh");
        assert_eq!(body.last().unwrap().0, "audience");
    }

    #[test]
    fn each_place_of_an_extra_parameter() {
        let (fields, url, headers) = parts(&config(PARAMETERS), &Grant::ClientCredentials);
        assert_eq!(fields.last().unwrap(), &pairs(&[("audience", "api")])[0]);
        assert_eq!(url, "https://id.example/token?tenant=a%20b");
        assert_eq!(
            headers,
            pairs(&[("X-Extra", "h"), ("Accept", "application/json")])
        );
    }

    fn read(status: u32, body: &str) -> Result<OAuth2Token, EngineError> {
        let registry = ExecutorRegistry::new();
        let options = RequestOptions::default();
        let secrets = Secrets::default();
        secrets.tokens.add_secrets(["known-secret".to_owned()]);
        let caller = Caller {
            registry: &registry,
            secrets: &secrets,
            options: &options,
            collection_root: None,
            timeout: Duration::from_secs(1),
        };
        let mut writer = ResponseBodyWriter::new(RESPONSE_LIMIT, None);
        writer.write_chunk(body.as_bytes()).unwrap();
        let response =
            ResponseModel::new(status, Vec::new(), Duration::ZERO, writer.finish().unwrap());
        caller.read(&config(""), &response)
    }

    #[test]
    fn each_response_gives_its_result() {
        for (status, body, key) in [
            (302, r#"{"access_token":"a"}"#, "token_redirect"),
            (200, r#"{"error":"invalid_client"}"#, "provider"),
            (400, r#"{"error":"invalid_client"}"#, "provider"),
            (500, "oops", "token_status"),
            (200, "access_token=a", "token_response"),
            (200, "[1]", "token_response"),
            (200, "{}", "token_missing"),
            (200, r#"{"access_token":""}"#, "token_missing"),
            (200, r#"{"access_token":5}"#, "token_missing"),
            (200, r#"{"access_token":"a\nb"}"#, "token_characters"),
            (200, r#"{"access_token":"é"}"#, "token_characters"),
        ] {
            let error = read(status, body).unwrap_err();
            assert_eq!(
                error.key(),
                format!("error.oauth2.{key}"),
                "{status} {body}"
            );
        }
        let token = read(
            201,
            r#"{"access_token":"a","token_type":"bearer","refresh_token":"r","scope":"s","error":null}"#,
        )
        .unwrap();
        assert_eq!(&*token.access_token, "a");
        assert_eq!(token.refresh_token.as_deref(), Some("r"));
        assert_eq!(token.scope.as_deref(), Some("s"));
        assert_eq!(token.token_type.as_deref(), Some("bearer"));
        assert_eq!(token.expires_at, None);
    }

    #[test]
    fn the_lifetime_can_be_a_number_or_a_text() {
        let life = |value: &str| {
            let body = format!("{{\"access_token\":\"a\",\"expires_in\":{value}}}");
            let token = read(200, &body).unwrap();
            token
                .expires_at
                .map(|end| (end - token.obtained_at).as_secs())
        };
        assert_eq!(life("3600"), Some(3600));
        assert_eq!(life("\" 60 \""), Some(60));
        for value in ["null", "\"soon\"", "-5", "1e300", "true"] {
            assert_eq!(life(value), None, "{value}");
        }
    }

    #[test]
    fn the_provider_text_is_masked_sanitized_and_short() {
        let body = format!(
            "{{\"error\":\"bad\\u001b[2J\",\"access_token\":\"unknown-1\",\"error_description\":\
             \"known-secret unknown-1 client_secret=unknown-2 \\r\\n{}\"}}",
            "x".repeat(2000)
        );
        let error = read(400, &body).unwrap_err();
        let args = error.args();
        let text = format!("{} {}", args[0].1, args[1].1);
        assert!(
            !text.contains("unknown") && !text.contains("known-secret"),
            "{text}"
        );
        assert!(!text.chars().any(char::is_control), "{text}");
        assert_eq!(args[1].1.chars().count(), 256);
    }
}
