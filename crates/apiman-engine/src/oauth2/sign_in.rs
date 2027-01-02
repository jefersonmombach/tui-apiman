//! The sign-in of a user: the address, the check of the callback, and the authorizer (R11).

use std::fmt;

use apiman_core::auth::address::{add_query, query_pairs};
use apiman_core::auth::callback::{CallbackAddress, DEFAULT_CALLBACK, parse_address};
use apiman_core::auth::{AuthError, OAuth2Config, is_web_address, pkce};
use apiman_core::protocol::BoxFuture;
use apiman_core::redact::Redactor;

use super::call::provider_error;
use crate::error::EngineError;

/// Gets an authorization code from a user.
pub trait OAuth2InteractiveAuthorizer: Send + Sync {
    /// A drop of the future cancels the sign-in.
    fn authorize<'a>(
        &'a self,
        request: &'a SignInRequest,
    ) -> BoxFuture<'a, Result<AuthorizationCode, EngineError>>;
}

/// Returns an error immediately. It is the default, so a run without a user never waits.
#[derive(Clone, Copy, Debug, Default)]
pub struct NonInteractiveAuthorizer;

impl OAuth2InteractiveAuthorizer for NonInteractiveAuthorizer {
    fn authorize<'a>(
        &'a self,
        request: &'a SignInRequest,
    ) -> BoxFuture<'a, Result<AuthorizationCode, EngineError>> {
        let grant = request.config.grant.as_str().to_owned();
        Box::pin(async move { Err(AuthError::SignInRequired { grant }.into()) })
    }
}

/// A code of the identity provider. Only `SignInRequest` can create it, so each code passed the
/// check of the state value.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthorizationCode(String);

impl AuthorizationCode {
    pub(super) fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AuthorizationCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthorizationCode").finish_non_exhaustive()
    }
}

/// One sign-in with its own state value and its own PKCE secret.
#[derive(Clone)]
pub struct SignInRequest {
    config: OAuth2Config,
    address: String,
    callback: CallbackAddress,
    state: String,
    verifier: Option<String>,
    /// Masks each known secret in a text of the identity provider.
    redactor: Redactor,
    /// Masks only the secrets, for the address on the screen.
    mask: Redactor,
}

impl fmt::Debug for SignInRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The address can contain a secret.
        f.debug_struct("SignInRequest")
            .field("callback", &self.callback)
            .finish_non_exhaustive()
    }
}

/// The callback address of a configuration. The sign-in and the code exchange use the same text.
fn redirect_uri(config: &OAuth2Config) -> &str {
    config.callback_url.as_deref().unwrap_or(DEFAULT_CALLBACK)
}

impl SignInRequest {
    pub(super) fn new(config: &OAuth2Config) -> Result<Self, AuthError> {
        if !is_web_address(&config.authorization_url) {
            return Err(AuthError::InvalidAddress {
                field: "authorizationUrl".to_owned(),
            });
        }
        let redirect_uri = redirect_uri(config);
        let callback = parse_address(redirect_uri)?;
        let state = match &config.state {
            Some(state) => state.clone(),
            None => pkce::random_text()?,
        };
        let verifier = config.pkce.map(|_| pkce::random_text()).transpose()?;
        let challenge = config
            .pkce
            .zip(verifier.as_deref())
            .map(|(method, verifier)| (method.as_str(), pkce::challenge(method, verifier)));
        let mut pairs = vec![
            ("response_type", "code"),
            ("client_id", config.client_id.as_str()),
            ("redirect_uri", redirect_uri),
        ];
        pairs.extend(config.scope.as_deref().map(|scope| ("scope", scope)));
        pairs.push(("state", &state));
        if let Some((method, challenge)) = &challenge {
            pairs.push(("code_challenge", challenge));
            pairs.push(("code_challenge_method", method));
        }
        let parameters = config.sign_in_parameters.iter();
        pairs.extend(
            parameters.map(|parameter| (parameter.name.as_str(), parameter.value.as_str())),
        );
        Ok(Self {
            address: add_query(&config.authorization_url, &pairs),
            config: config.clone(),
            callback,
            state,
            verifier,
            redactor: Redactor::default(),
            mask: Redactor::default(),
        })
    }

    /// Sets the two masks. The caller first adds the PKCE secret to its secrets.
    pub(super) fn set_masks(&mut self, redactor: Redactor, mask: Redactor) {
        self.redactor = redactor;
        self.mask = mask;
    }

    /// The full address for the browser. It can contain a secret.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The address for the screen. It masks only the secrets (FR-047).
    pub fn masked_address(&self) -> String {
        self.mask.text(&self.address).into_owned()
    }

    pub fn callback(&self) -> &CallbackAddress {
        &self.callback
    }

    /// The text of the callback address.
    pub fn callback_address(&self) -> &str {
        redirect_uri(&self.config)
    }

    pub(super) fn verifier(&self) -> Option<&str> {
        self.verifier.as_deref()
    }

    /// Checks the query of a callback. Only this function and `accept_pasted` create a code.
    pub fn accept_callback(&self, query: &str) -> Result<AuthorizationCode, EngineError> {
        let pairs = query_pairs(query);
        let value = |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
                .unwrap_or_default()
        };
        // The state value comes first, so that a different program cannot stop the sign-in.
        if value("state") != self.state {
            return Err(AuthError::StateMismatch.into());
        }
        let error = value("error");
        if !error.is_empty() {
            let description = value("error_description");
            return Err(provider_error(&self.redactor, &self.config, error, description).into());
        }
        code(value("code"))
    }

    /// Checks a text that the user pasted: a callback address, or only the code.
    pub fn accept_pasted(&self, text: &str) -> Result<AuthorizationCode, EngineError> {
        let text = text.trim();
        if !(text.contains("://") || text.contains('?') || text.contains("code=")) {
            return code(text);
        }
        let without_fragment = text.split('#').next().unwrap_or_default();
        let query = match without_fragment.split_once('?') {
            Some((_, query)) => query,
            None if text.contains("://") => "",
            None => without_fragment,
        };
        let has = |name: &str| {
            query_pairs(query)
                .iter()
                .any(|(key, value)| key == name && !value.is_empty())
        };
        if !has("code") && !has("error") {
            return Err(AuthError::CallbackInvalid.into());
        }
        self.accept_callback(query)
    }
}

fn code(text: &str) -> Result<AuthorizationCode, EngineError> {
    if text.is_empty() || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(AuthError::CallbackInvalid.into());
    }
    Ok(AuthorizationCode(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oauth2::test_section;

    const CODE: &str = "flow: authorization_code\n\
        authorizationUrl: \"https://id.example/authorize?tenant=1\"\n";

    fn sign_in(more: &str) -> SignInRequest {
        let config = OAuth2Config::from_node(&test_section(&format!("{CODE}{more}"))).unwrap();
        SignInRequest::new(&config).unwrap()
    }

    fn pairs(request: &SignInRequest) -> Vec<(String, String)> {
        query_pairs(request.address().split_once('?').unwrap().1)
    }

    fn value(request: &SignInRequest, name: &str) -> Option<String> {
        let found = pairs(request).into_iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value)
    }

    #[test]
    fn the_address_has_the_parameters_in_order() {
        let request = sign_in(
            "scope: read write\nadditionalParameters:\n  \
             authorizationRequest: [{name: audience, value: api}]\n",
        );
        let all = pairs(&request);
        let names: Vec<&str> = all.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "tenant",
                "response_type",
                "client_id",
                "redirect_uri",
                "scope",
                "state",
                "code_challenge",
                "code_challenge_method",
                "audience",
            ]
        );
        assert_eq!(value(&request, "redirect_uri").unwrap(), DEFAULT_CALLBACK);
        assert_eq!(value(&request, "code_challenge_method").unwrap(), "S256");
        let verifier = request.verifier().unwrap();
        assert!(!request.address().contains(verifier));
        // Each sign-in has new random values.
        let other = sign_in("");
        assert_ne!(value(&other, "state"), value(&request, "state"));
        assert_ne!(other.verifier(), request.verifier());
    }

    #[test]
    fn a_fixed_state_the_plain_method_and_no_pkce() {
        let fixed = sign_in("state: fixed\npkce: {method: plain}\n");
        assert_eq!(value(&fixed, "state").as_deref(), Some("fixed"));
        assert_eq!(value(&fixed, "code_challenge").as_deref(), fixed.verifier());
        let off = sign_in("pkce: {disabled: true}\n");
        assert_eq!(off.verifier(), None);
        assert_eq!(value(&off, "code_challenge"), None);
    }

    #[test]
    fn a_callback_needs_the_correct_state() {
        let request = sign_in("state: s1\n");
        let key = |query: &str| request.accept_callback(query).unwrap_err().key();
        assert_eq!(
            request
                .accept_callback("code=a%2Fb&state=s1")
                .unwrap()
                .text(),
            "a/b"
        );
        for query in ["code=a", "code=a&state=s2", "code=a&state=", "", "error=x"] {
            assert_eq!(key(query), "error.oauth2.state_mismatch", "{query}");
        }
        assert_eq!(key("state=s1"), "error.oauth2.callback_invalid");
        let error = request
            .accept_callback("error=access_denied&error_description=No%1b%5B2J&state=s1")
            .unwrap_err();
        assert_eq!(error.key(), "error.oauth2.provider");
        assert_eq!(error.args()[0].1, "access_denied");
        assert!(!error.args()[1].1.contains('\u{1b}'));
    }

    #[test]
    fn a_pasted_text_is_an_address_or_a_code() {
        let request = sign_in("state: s1\n");
        for text in [
            "http://127.0.0.1:8765/callback?code=abc&state=s1",
            " http://127.0.0.1:8765/callback?state=s1&code=abc#top\n",
            "?code=abc&state=s1",
            "code=abc&state=s1",
            "abc",
            "  abc ",
        ] {
            let code = request.accept_pasted(text).unwrap();
            assert_eq!(code.text(), "abc", "{text}");
        }
        for (text, key) in [
            ("http://127.0.0.1:8765/callback?code=abc", "state_mismatch"),
            ("code=abc&state=no", "state_mismatch"),
            (
                "http://127.0.0.1:8765/callback?state=s1",
                "callback_invalid",
            ),
            ("http://127.0.0.1:8765/callback", "callback_invalid"),
            ("", "callback_invalid"),
            ("two words", "callback_invalid"),
            ("https://a/?error=denied&state=s1", "provider"),
        ] {
            let error = request.accept_pasted(text).unwrap_err();
            assert_eq!(error.key(), format!("error.oauth2.{key}"), "{text}");
        }
    }

    #[test]
    fn debug_forms_hide_the_secrets() {
        let request = sign_in("state: s1\npkce: {method: plain}\n");
        let code = request.accept_pasted("hidden-code").unwrap();
        let text = format!("{request:?} {code:?}");
        assert!(!text.contains("hidden-code"), "{text}");
        assert!(!text.contains(request.verifier().unwrap()), "{text}");
    }
}
