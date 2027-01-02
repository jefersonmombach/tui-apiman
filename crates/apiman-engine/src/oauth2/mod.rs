//! The token steps of a request: the token store, the token calls, and the sign-in.
//!
//! The runner calls this module between the resolution of a request and its send. The module
//! knows no protocol crate. It sends a token call with the executor of the registry.

mod call;
mod sign_in;
mod store;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use apiman_core::auth::address::{insecure_host, remove_query};
use apiman_core::auth::{
    AuthError, OAUTH2, OAuth2Config, OAuth2GrantType, OAuth2Token, OAuth2TokenPlacement,
};
use apiman_core::protocol::ProtocolKind;
use apiman_core::request::{RequestModel, RequestOptions};
use apiman_core::variables::{ResolveMode, VariableScopes};
use apiman_core::yaml::Node;

pub use sign_in::{
    AuthorizationCode, NonInteractiveAuthorizer, OAuth2InteractiveAuthorizer, SignInRequest,
};
pub use store::{EXPIRY_MARGIN, TokenKey, TokenSnapshot, TokenState, TokenStore};

use crate::error::EngineError;
use crate::registry::ExecutorRegistry;
use crate::report::Message;
use crate::secrets::Secrets;
use call::{Caller, Grant};
use store::{Entry, now, state_at};

/// What the user asks for with an explicit token action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenAction {
    Get,
    Refresh,
}

/// The result of a successful token action. The token is in the store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenOutcome {
    pub warnings: Vec<Message>,
}

/// The first error of each key in one run (R10).
pub(crate) type FailedCalls = HashMap<TokenKey, EngineError>;

/// True for an authentication section with the type OAuth 2.0.
pub(crate) fn is_oauth2(section: &Node) -> bool {
    section.get("type").and_then(Node::as_str) == Some(OAUTH2)
}

/// Resolves and validates a section. The resolution is always strict, so an address or a
/// credential never contains a variable name.
pub(crate) fn resolve(
    section: &Node,
    prefix: Option<&str>,
    scopes: &VariableScopes,
) -> Result<OAuth2Config, EngineError> {
    let resolved = scopes.resolve_section(section, ResolveMode::Strict)?;
    let mut config = OAuth2Config::from_node(&resolved)?;
    let prefix = prefix
        .map(|prefix| scopes.resolve(prefix, ResolveMode::Strict))
        .transpose()?;
    config.set_prefix(prefix.as_deref());
    config.validate()?;
    Ok(config)
}

/// The secret texts of a configuration in all forms that a token call sends.
pub(crate) fn config_secrets(config: &OAuth2Config) -> Vec<String> {
    call::secrets(config)
}

/// The parts of the request and the run that the token steps need.
pub(crate) struct TokenSteps<'a> {
    pub(crate) registry: &'a ExecutorRegistry,
    pub(crate) authorizer: &'a dyn OAuth2InteractiveAuthorizer,
    pub(crate) secrets: &'a Secrets,
    /// The resolved options of the request.
    pub(crate) options: &'a RequestOptions,
    pub(crate) collection_root: Option<&'a Path>,
    /// The time limit of each token call.
    pub(crate) timeout: Duration,
}

impl TokenSteps<'_> {
    fn store(&self) -> &TokenStore {
        &self.secrets.tokens
    }

    /// The access token for a request, with the table "Token decision for one request" of the
    /// data model.
    ///
    /// `fetch` is true when a request can get a token without an action of the user.
    pub(crate) async fn usable(
        &self,
        key: &TokenKey,
        fetch: bool,
        failed: &mut FailedCalls,
        warnings: &mut Vec<Message>,
    ) -> Result<Arc<str>, EngineError> {
        if let Some(error) = failed.get(key) {
            add(warnings, call_failed(error));
            return Err(error.clone());
        }
        self.store().add_secrets(config_secrets(key.config()));
        let entry = self.store().entry(key);
        let _call = entry.call.lock().await;
        if let Some(token) = entry.token() {
            match state_at(&token, now()) {
                TokenState::Active { .. } => return Ok(token.access_token),
                TokenState::Expired { can_refresh: true } if key.config().auto_refresh => {
                    match self.refresh(key, &entry, &token, warnings).await {
                        Ok(token) => return Ok(token),
                        Err(error) => add(warnings, call_failed(&error)),
                    }
                }
                TokenState::Expired { .. } | TokenState::None => {}
            }
        }
        if !fetch {
            return Err(AuthError::NoToken.into());
        }
        match self.fetch(key.config(), warnings).await {
            Ok(token) => {
                let text = Arc::clone(&token.access_token);
                entry.set(Some(token));
                // This request uses the token also when it expires very soon (R9).
                Ok(text)
            }
            Err(error) => {
                add(warnings, call_failed(&error));
                failed.insert(key.clone(), error.clone());
                Err(error)
            }
        }
    }

    /// Does an explicit action of the user. A failed "get" action keeps the old token, and a
    /// failed refresh deletes it.
    pub(crate) async fn act(
        &self,
        key: &TokenKey,
        action: TokenAction,
    ) -> Result<TokenOutcome, EngineError> {
        self.store().add_secrets(config_secrets(key.config()));
        let entry = self.store().entry(key);
        let _call = entry.call.lock().await;
        let mut warnings = Vec::new();
        match action {
            TokenAction::Get => {
                let token = self.fetch(key.config(), &mut warnings).await?;
                entry.set(Some(token));
            }
            TokenAction::Refresh => {
                let token = entry
                    .token()
                    .filter(|token| token.refresh_token.is_some())
                    .ok_or(AuthError::NoRefreshToken)?;
                self.refresh(key, &entry, &token, &mut warnings).await?;
            }
        }
        Ok(TokenOutcome { warnings })
    }

    /// Refreshes a token. A failure deletes it.
    async fn refresh(
        &self,
        key: &TokenKey,
        entry: &Entry,
        old: &OAuth2Token,
        warnings: &mut Vec<Message>,
    ) -> Result<Arc<str>, EngineError> {
        let token = old.refresh_token.as_deref().unwrap_or_default();
        match self
            .call(key.config(), &Grant::Refresh { token }, warnings)
            .await
        {
            Ok(mut new) => {
                // The identity provider can keep the old refresh token and the old scope.
                new.refresh_token = new.refresh_token.or_else(|| old.refresh_token.clone());
                new.scope = new.scope.or_else(|| old.scope.clone());
                let text = Arc::clone(&new.access_token);
                entry.set(Some(new));
                Ok(text)
            }
            Err(error) => {
                entry.set(None);
                Err(error)
            }
        }
    }

    /// Gets a new token with the grant type of the configuration.
    async fn fetch(
        &self,
        config: &OAuth2Config,
        warnings: &mut Vec<Message>,
    ) -> Result<OAuth2Token, EngineError> {
        match config.grant {
            OAuth2GrantType::ClientCredentials => {
                self.call(config, &Grant::ClientCredentials, warnings).await
            }
            OAuth2GrantType::PasswordCredentials => {
                self.call(config, &Grant::PasswordCredentials, warnings)
                    .await
            }
            OAuth2GrantType::AuthorizationCode => {
                // Without an executor, a sign-in has no use.
                self.registry.executor(&ProtocolKind::HTTP)?;
                let mut request = SignInRequest::new(config)?;
                self.store()
                    .add_secrets(request.verifier().map(str::to_owned));
                request.set_masks(self.secrets.redactor(), self.secrets.secret_mask());
                warn_insecure(&config.authorization_url, warnings);
                let code = self.authorizer.authorize(&request).await?;
                self.store().add_secrets([code.text().to_owned()]);
                let grant = Grant::Code {
                    code: code.text(),
                    redirect_uri: request.callback_address(),
                    verifier: request.verifier(),
                };
                self.call(config, &grant, warnings).await
            }
        }
    }

    async fn call(
        &self,
        config: &OAuth2Config,
        grant: &Grant<'_>,
        warnings: &mut Vec<Message>,
    ) -> Result<OAuth2Token, EngineError> {
        warn_insecure(grant.address(config), warnings);
        let caller = Caller {
            registry: self.registry,
            secrets: self.secrets,
            options: self.options,
            collection_root: self.collection_root,
            timeout: self.timeout,
        };
        caller.token(config, grant).await
    }
}

fn add(warnings: &mut Vec<Message>, new: Option<Message>) {
    if let Some(new) = new
        && !warnings.contains(&new)
    {
        warnings.push(new);
    }
}

/// The warning that tells the user that the error comes from a token call. A missing sign-in is
/// not a failed call.
fn call_failed(error: &EngineError) -> Option<Message> {
    let sign_in = [
        "error.oauth2.sign_in_required",
        "error.oauth2.sign_in_cancelled",
        "error.oauth2.sign_in_timeout",
    ];
    (!sign_in.contains(&error.key()))
        .then(|| Message::new("warning.oauth2.token_call_failed", Vec::new()))
}

fn warn_insecure(address: &str, warnings: &mut Vec<Message>) {
    let warning = insecure_host(address).map(|host| {
        Message::new(
            "warning.oauth2.insecure_address",
            vec![("host", host.to_owned())],
        )
    });
    add(warnings, warning);
}

/// Puts an access token into a resolved request. The executor receives an API key section, so it
/// replaces a header with the same name and protects the token after a redirect (R7).
pub(crate) fn attach(request: &mut RequestModel, config: &OAuth2Config, token: &str) {
    let (place, value) = match &config.token_placement {
        OAuth2TokenPlacement::Header { prefix, .. } if prefix.is_empty() => {
            ("header", token.to_owned())
        }
        OAuth2TokenPlacement::Header { prefix, .. } => ("header", format!("{prefix} {token}")),
        OAuth2TokenPlacement::QueryParam { name } => {
            remove_query_pairs(&mut request.payload, name);
            ("query", token.to_owned())
        }
    };
    let section = Node::Mapping(vec![
        ("type".to_owned(), Node::string("apikey")),
        (
            "key".to_owned(),
            Node::string(config.token_placement.name()),
        ),
        ("value".to_owned(), Node::string(value)),
        ("placement".to_owned(), Node::string(place)),
    ]);
    if request.payload.is_null() {
        request.payload = Node::mapping();
    }
    request.payload.insert_ordered("auth", section, &[]);
}

/// Removes each query parameter with this name from the address and from the list of parameters.
fn remove_query_pairs(payload: &mut Node, name: &str) {
    let Node::Mapping(entries) = payload else {
        return;
    };
    for (key, value) in entries {
        match value {
            Node::Scalar(scalar) if key == "url" => {
                scalar.text = remove_query(&scalar.text, name);
            }
            Node::Sequence(items) if key == "params" => items.retain(|item| {
                let is = |key: &str, text: &str| item.get(key).and_then(Node::as_str) == Some(text);
                !(is("name", name) && is("type", "query"))
            }),
            _ => {}
        }
    }
}

/// A Client Credentials section for the tests. `more` adds keys or replaces them.
#[cfg(test)]
pub(crate) fn test_section(more: &str) -> Node {
    use apiman_core::yaml::parse::parse;
    let read = |text: &str| parse(text, Path::new("auth.yml")).unwrap().node;
    let mut section = read(
        "type: oauth2\nflow: client_credentials\naccessTokenUrl: https://id.example/token\n\
         credentials: {clientId: app}\n",
    );
    if let Node::Mapping(entries) = read(more) {
        for (key, value) in entries {
            section.insert_ordered(&key, value, &[]);
        }
    }
    section
}

#[cfg(test)]
pub(crate) fn test_config() -> OAuth2Config {
    OAuth2Config::from_node(&test_section("")).unwrap()
}

#[cfg(test)]
pub(crate) fn test_token(access_token: &str) -> OAuth2Token {
    OAuth2Token {
        access_token: access_token.into(),
        token_type: None,
        refresh_token: None,
        scope: None,
        obtained_at: now(),
        expires_at: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attached(placement: &str, prefix: Option<&str>) -> Node {
        let section = test_section(&format!("tokenConfig: {{placement: {placement}}}\n"));
        let mut config = OAuth2Config::from_node(&section).unwrap();
        config.set_prefix(prefix);
        let mut request = RequestModel::new("a", ProtocolKind::HTTP);
        request.payload = test_section(
            "url: \"https://api.example/a?token=old&x=1\"\nparams:\n  \
             - {name: token, value: old, type: query}\n  \
             - {name: token, value: id, type: path}\n  \
             - {name: y, value: z, type: query}\n",
        );
        attach(&mut request, &config, "tk");
        request.payload
    }

    fn text<'a>(payload: &'a Node, path: &[&str]) -> &'a str {
        payload.get_path(path).and_then(Node::as_str).unwrap()
    }

    #[test]
    fn a_header_has_the_prefix_and_the_token() {
        for (prefix, value) in [
            (None, "Bearer tk"),
            (Some("JWT"), "JWT tk"),
            (Some(""), "tk"),
        ] {
            let payload = attached("{header: X-Auth}", prefix);
            assert_eq!(text(&payload, &["auth", "type"]), "apikey");
            assert_eq!(text(&payload, &["auth", "key"]), "X-Auth");
            assert_eq!(text(&payload, &["auth", "value"]), value);
            assert_eq!(text(&payload, &["auth", "placement"]), "header");
            assert!(text(&payload, &["url"]).contains("token=old"));
        }
    }

    #[test]
    fn a_query_token_replaces_the_pairs_with_its_name() {
        let payload = attached("{query: token}", Some("JWT"));
        assert_eq!(text(&payload, &["auth", "value"]), "tk");
        assert_eq!(text(&payload, &["auth", "placement"]), "query");
        assert_eq!(text(&payload, &["url"]), "https://api.example/a?x=1");
        let params = payload.get("params").unwrap().as_sequence().unwrap();
        // A path parameter with the same name stays.
        assert_eq!(params.len(), 2);
    }

    #[test]
    fn the_resolution_is_strict_and_includes_the_prefix() {
        let mut scopes = VariableScopes::default();
        scopes.overrides.insert("kind".into(), "JWT".into());
        let section = test_section("scope: \"{{missing}}\"\n");
        let error = resolve(&section, None, &scopes).unwrap_err();
        assert_eq!(error.key(), "error.variable.undefined");
        let config = resolve(&test_section(""), Some("{{kind}}"), &scopes).unwrap();
        assert!(matches!(config.token_placement,
            OAuth2TokenPlacement::Header { prefix, .. } if prefix == "JWT"));
    }
}
