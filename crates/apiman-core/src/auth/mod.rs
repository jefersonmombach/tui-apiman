//! Authorization with OAuth 2.0: the configuration, the token, and the formats of a sign-in.
//! The module opens no socket and writes no file.

pub mod address;
pub mod callback;
pub mod pkce;

use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use crate::error::MessageArgs;
use crate::yaml::Node;

/// The text that selects the configuration of the nearest parent.
pub const INHERIT: &str = "inherit";
/// The `type` of an OAuth 2.0 section.
pub const OAUTH2: &str = "oauth2";
/// The header of the access token when the configuration names none.
pub const DEFAULT_HEADER: &str = "Authorization";
/// The prefix of the access token when the collection file names none.
pub const DEFAULT_PREFIX: &str = "Bearer";

/// A failure of an OAuth 2.0 configuration, a token call, or a sign-in.
///
/// The text of `Provider` is masked and sanitized before it goes into the error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthError {
    UnsupportedGrant { grant: String },
    UnsupportedSource { source: String },
    InvalidField { field: String },
    MissingField { field: String },
    InvalidAddress { field: String },
    ReservedParameter { name: String },
    ParameterPlace { name: String, place: String },
    Provider { code: String, description: String },
    TokenStatus { status: u32 },
    TokenRedirect { status: u32 },
    TokenResponse,
    TokenMissing,
    TokenCharacters,
    TokenTimeout { timeout_ms: u128 },
    NoToken,
    NoRefreshToken,
    SignInRequired { grant: String },
    SignInCancelled,
    SignInTimeout { minutes: u64 },
    StateMismatch,
    CallbackInvalid,
    Random,
}

impl AuthError {
    /// All translation keys.
    pub const KEYS: &'static [&'static str] = &[
        "error.oauth2.unsupported_grant",
        "error.oauth2.unsupported_source",
        "error.oauth2.invalid_field",
        "error.oauth2.missing_field",
        "error.oauth2.invalid_address",
        "error.oauth2.reserved_parameter",
        "error.oauth2.parameter_place",
        "error.oauth2.provider",
        "error.oauth2.token_status",
        "error.oauth2.token_redirect",
        "error.oauth2.token_response",
        "error.oauth2.token_missing",
        "error.oauth2.token_characters",
        "error.oauth2.token_timeout",
        "error.oauth2.no_token",
        "error.oauth2.no_refresh_token",
        "error.oauth2.sign_in_required",
        "error.oauth2.sign_in_cancelled",
        "error.oauth2.sign_in_timeout",
        "error.oauth2.state_mismatch",
        "error.oauth2.callback_invalid",
        "error.oauth2.random",
    ];

    /// The translation key.
    pub fn key(&self) -> &'static str {
        match self {
            Self::UnsupportedGrant { .. } => "error.oauth2.unsupported_grant",
            Self::UnsupportedSource { .. } => "error.oauth2.unsupported_source",
            Self::InvalidField { .. } => "error.oauth2.invalid_field",
            Self::MissingField { .. } => "error.oauth2.missing_field",
            Self::InvalidAddress { .. } => "error.oauth2.invalid_address",
            Self::ReservedParameter { .. } => "error.oauth2.reserved_parameter",
            Self::ParameterPlace { .. } => "error.oauth2.parameter_place",
            Self::Provider { .. } => "error.oauth2.provider",
            Self::TokenStatus { .. } => "error.oauth2.token_status",
            Self::TokenRedirect { .. } => "error.oauth2.token_redirect",
            Self::TokenResponse => "error.oauth2.token_response",
            Self::TokenMissing => "error.oauth2.token_missing",
            Self::TokenCharacters => "error.oauth2.token_characters",
            Self::TokenTimeout { .. } => "error.oauth2.token_timeout",
            Self::NoToken => "error.oauth2.no_token",
            Self::NoRefreshToken => "error.oauth2.no_refresh_token",
            Self::SignInRequired { .. } => "error.oauth2.sign_in_required",
            Self::SignInCancelled => "error.oauth2.sign_in_cancelled",
            Self::SignInTimeout { .. } => "error.oauth2.sign_in_timeout",
            Self::StateMismatch => "error.oauth2.state_mismatch",
            Self::CallbackInvalid => "error.oauth2.callback_invalid",
            Self::Random => "error.oauth2.random",
        }
    }

    /// The arguments of the translated message.
    pub fn args(&self) -> MessageArgs {
        match self {
            Self::UnsupportedGrant { grant } | Self::SignInRequired { grant } => {
                vec![("grant", grant.clone())]
            }
            Self::UnsupportedSource { source } => vec![("source", source.clone())],
            Self::InvalidField { field }
            | Self::MissingField { field }
            | Self::InvalidAddress { field } => vec![("field", field.clone())],
            Self::ReservedParameter { name } => vec![("name", name.clone())],
            Self::ParameterPlace { name, place } => {
                vec![("name", name.clone()), ("place", place.clone())]
            }
            Self::Provider { code, description } => {
                vec![("code", code.clone()), ("description", description.clone())]
            }
            Self::TokenStatus { status } | Self::TokenRedirect { status } => {
                vec![("status", status.to_string())]
            }
            Self::TokenTimeout { timeout_ms } => vec![("timeout_ms", timeout_ms.to_string())],
            Self::SignInTimeout { minutes } => vec![("minutes", minutes.to_string())],
            Self::TokenResponse
            | Self::TokenMissing
            | Self::TokenCharacters
            | Self::NoToken
            | Self::NoRefreshToken
            | Self::SignInCancelled
            | Self::StateMismatch
            | Self::CallbackInvalid
            | Self::Random => Vec::new(),
        }
    }
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl std::error::Error for AuthError {}

/// An enumeration with one text in the file for each value.
macro_rules! file_values {
    ($(#[$meta:meta])* $name:ident { $($value:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($value),+ }

        impl $name {
            /// The text in a collection file.
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$value => $text),+ }
            }

            /// The value of a text in a collection file.
            pub fn from_text(text: &str) -> Option<Self> {
                match text { $($text => Some(Self::$value),)+ _ => None }
            }
        }
    };
}

file_values! {
    /// The supported grant types.
    OAuth2GrantType {
        AuthorizationCode = "authorization_code",
        ClientCredentials = "client_credentials",
        PasswordCredentials = "resource_owner_password_credentials",
    }
}

file_values! {
    /// Where a token call has the client credentials.
    OAuth2CredentialsPlacement {
        BasicAuthHeader = "basic_auth_header",
        Body = "body",
    }
}

file_values! {
    /// The method of the PKCE challenge.
    PkceMethod { S256 = "S256", Plain = "plain" }
}

file_values! {
    /// Where a call has an extra parameter.
    ParameterPlace { Header = "header", Query = "query", Body = "body" }
}

/// Where a request has the access token.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum OAuth2TokenPlacement {
    /// An empty prefix means that the header has only the token.
    Header {
        name: String,
        prefix: String,
    },
    QueryParam {
        name: String,
    },
}

impl OAuth2TokenPlacement {
    /// The name of the header or of the query parameter.
    pub fn name(&self) -> &str {
        match self {
            Self::Header { name, .. } | Self::QueryParam { name } => name,
        }
    }
}

/// One extra parameter of a sign-in or a token call.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ExtraParameter {
    pub name: String,
    pub value: String,
    pub place: ParameterPlace,
}

impl fmt::Debug for ExtraParameter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The value can be a secret.
        f.debug_struct("ExtraParameter")
            .field("name", &self.name)
            .field("place", &self.place)
            .finish_non_exhaustive()
    }
}

/// True when the value of an extra parameter with this name is a secret (FR-068).
pub fn is_secret_parameter(name: &str) -> bool {
    let name = name.to_lowercase();
    name == "client_assertion"
        || ["secret", "password", "token", "key"]
            .iter()
            .any(|part| name.contains(part))
}

/// The authentication section of an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthConfig {
    /// The item has no section. It sends no credentials.
    None,
    /// The nearest parent supplies the configuration.
    Inherit,
    OAuth2(Box<OAuth2Config>),
    /// A different type. The executor accepts or rejects it.
    Other(String),
}

impl AuthConfig {
    /// Reads an authentication section. `None` means that the section is absent.
    pub fn from_node(node: Option<&Node>) -> Result<Self, AuthError> {
        let Some(node) = node.filter(|node| !node.is_null()) else {
            return Ok(Self::None);
        };
        if node.as_str() == Some(INHERIT) {
            return Ok(Self::Inherit);
        }
        match node.get("type").and_then(Node::as_str) {
            Some(OAUTH2) => OAuth2Config::from_node(node).map(|config| Self::OAuth2(config.into())),
            Some(other) => Ok(Self::Other(other.to_owned())),
            None => Ok(Self::Other(String::new())),
        }
    }
}

/// An OAuth 2.0 configuration. It is only a view: the tree of the document stays the source.
///
/// It has only the fields of its grant type. Two configurations are equal when all values are
/// equal, and then their requests share one token (FR-031, FR-032).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct OAuth2Config {
    pub grant: OAuth2GrantType,
    pub authorization_url: String,
    pub token_url: String,
    pub refresh_url: Option<String>,
    pub callback_url: Option<String>,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub credentials_placement: OAuth2CredentialsPlacement,
    pub username: Option<String>,
    pub password: Option<String>,
    pub scope: Option<String>,
    /// `None` selects a random value for each sign-in.
    pub state: Option<String>,
    /// `None` turns PKCE off.
    pub pkce: Option<PkceMethod>,
    pub sign_in_parameters: Vec<ExtraParameter>,
    pub token_parameters: Vec<ExtraParameter>,
    pub refresh_parameters: Vec<ExtraParameter>,
    /// The cache identifier.
    pub token_id: Option<String>,
    /// The prefix comes from the collection file, so `from_node` sets the default prefix.
    pub token_placement: OAuth2TokenPlacement,
    pub auto_fetch: bool,
    pub auto_refresh: bool,
}

impl fmt::Debug for OAuth2Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A resolved address can also contain a secret.
        f.debug_struct("OAuth2Config")
            .field("grant", &self.grant)
            .field("token_id", &self.token_id)
            .finish_non_exhaustive()
    }
}

/// The names that an extra parameter cannot have in a query or a body (token-calls.md).
const RESERVED_NAMES: [&str; 14] = [
    "grant_type",
    "response_type",
    "client_id",
    "client_secret",
    "code",
    "redirect_uri",
    "scope",
    "state",
    "username",
    "password",
    "refresh_token",
    "code_verifier",
    "code_challenge",
    "code_challenge_method",
];

/// The names that an extra parameter cannot have in a header.
const RESERVED_HEADERS: [&str; 4] = ["authorization", "content-type", "content-length", "host"];

const SIGN_IN_PARAMETERS: &str = "additionalParameters.authorizationRequest";
const TOKEN_PARAMETERS: &str = "additionalParameters.accessTokenRequest";
const REFRESH_PARAMETERS: &str = "additionalParameters.refreshTokenRequest";

fn invalid(field: &str) -> AuthError {
    AuthError::InvalidField {
        field: field.to_owned(),
    }
}

/// Typed reads of the section. An empty text counts as an absent value.
struct Reader<'a>(&'a Node);

impl<'a> Reader<'a> {
    fn value(&self, field: &str) -> Result<Option<&'a Node>, AuthError> {
        let mut node = self.0;
        for key in field.split('.') {
            match node {
                Node::Mapping(_) => match node.get(key) {
                    Some(next) => node = next,
                    None => return Ok(None),
                },
                _ if node.is_null() => return Ok(None),
                _ => return Err(invalid(field)),
            }
        }
        Ok((!node.is_null()).then_some(node))
    }

    fn text(&self, field: &str) -> Result<Option<String>, AuthError> {
        let Some(node) = self.value(field)? else {
            return Ok(None);
        };
        let text = node.as_str().ok_or_else(|| invalid(field))?;
        Ok((!text.is_empty()).then(|| text.to_owned()))
    }

    fn choice<T>(
        &self,
        field: &str,
        read: impl Fn(&str) -> Option<T>,
    ) -> Result<Option<T>, AuthError> {
        self.text(field)?
            .map(|text| read(&text).ok_or_else(|| invalid(field)))
            .transpose()
    }

    /// A variable can supply a boolean, so the text `true` is also correct.
    fn flag(&self, field: &str) -> Result<Option<bool>, AuthError> {
        self.choice(field, |text| Node::plain(text).as_bool())
    }

    fn parameters(
        &self,
        field: &str,
        place: ParameterPlace,
    ) -> Result<Vec<ExtraParameter>, AuthError> {
        let Some(node) = self.value(field)? else {
            return Ok(Vec::new());
        };
        let entries = node.as_sequence().ok_or_else(|| invalid(field))?;
        entries
            .iter()
            .map(|entry| {
                let entry = Reader(entry);
                if entry.0.as_mapping().is_none() {
                    return Err(invalid(field));
                }
                let bad = |_| invalid(field);
                Ok(ExtraParameter {
                    name: entry
                        .text("name")
                        .map_err(bad)?
                        .ok_or_else(|| invalid(field))?,
                    value: entry.text("value").map_err(bad)?.unwrap_or_default(),
                    place: entry
                        .choice("placement", ParameterPlace::from_text)
                        .map_err(bad)?
                        .unwrap_or(place),
                })
            })
            .collect()
    }
}

impl OAuth2Config {
    /// Reads an OAuth 2.0 section. It reads only the fields of the grant type.
    pub fn from_node(node: &Node) -> Result<Self, AuthError> {
        let read = Reader(node);
        let flow = read.text("flow")?.ok_or_else(|| AuthError::MissingField {
            field: "flow".to_owned(),
        })?;
        if flow == "implicit" {
            return Err(AuthError::UnsupportedGrant { grant: flow });
        }
        let grant = OAuth2GrantType::from_text(&flow).ok_or_else(|| invalid("flow"))?;
        match read.text("tokenConfig.source")? {
            Some(source) if source == "id_token" => {
                return Err(AuthError::UnsupportedSource { source });
            }
            Some(source) if source != "access_token" => {
                return Err(invalid("tokenConfig.source"));
            }
            _ => {}
        }
        let sign_in = grant == OAuth2GrantType::AuthorizationCode;
        let owner = grant == OAuth2GrantType::PasswordCredentials;
        let text = |used: bool, field: &str| if used { read.text(field) } else { Ok(None) };
        let pkce = if !sign_in || read.flag("pkce.disabled")?.unwrap_or(false) {
            None
        } else {
            let method = read.choice("pkce.method", PkceMethod::from_text)?;
            Some(method.unwrap_or(PkceMethod::S256))
        };
        let header = read.text("tokenConfig.placement.header")?;
        let token_placement = match (header, read.text("tokenConfig.placement.query")?) {
            (Some(_), Some(_)) => return Err(invalid("tokenConfig.placement")),
            (None, Some(name)) => OAuth2TokenPlacement::QueryParam { name },
            (header, None) => OAuth2TokenPlacement::Header {
                name: header.unwrap_or_else(|| DEFAULT_HEADER.to_owned()),
                prefix: DEFAULT_PREFIX.to_owned(),
            },
        };
        Ok(Self {
            grant,
            authorization_url: text(sign_in, "authorizationUrl")?.unwrap_or_default(),
            token_url: read.text("accessTokenUrl")?.unwrap_or_default(),
            refresh_url: read.text("refreshTokenUrl")?,
            callback_url: text(sign_in, "callbackUrl")?,
            client_id: read.text("credentials.clientId")?.unwrap_or_default(),
            client_secret: read.text("credentials.clientSecret")?,
            credentials_placement: read
                .choice(
                    "credentials.placement",
                    OAuth2CredentialsPlacement::from_text,
                )?
                .unwrap_or(OAuth2CredentialsPlacement::BasicAuthHeader),
            username: text(owner, "resourceOwner.username")?,
            password: text(owner, "resourceOwner.password")?,
            scope: read.text("scope")?,
            state: text(sign_in, "state")?,
            pkce,
            sign_in_parameters: if sign_in {
                read.parameters(SIGN_IN_PARAMETERS, ParameterPlace::Query)?
            } else {
                Vec::new()
            },
            token_parameters: read.parameters(TOKEN_PARAMETERS, ParameterPlace::Body)?,
            refresh_parameters: read.parameters(REFRESH_PARAMETERS, ParameterPlace::Body)?,
            token_id: read.text("tokenConfig.id")?,
            token_placement,
            auto_fetch: read.flag("settings.autoFetchToken")?.unwrap_or(true),
            auto_refresh: read.flag("settings.autoRefreshToken")?.unwrap_or(true),
        })
    }

    /// Sets the prefix of the collection file. Without a custom prefix, the default applies. A
    /// query parameter has no prefix.
    pub fn set_prefix(&mut self, custom: Option<&str>) {
        if let OAuth2TokenPlacement::Header { prefix, .. } = &mut self.token_placement {
            custom.unwrap_or(DEFAULT_PREFIX).clone_into(prefix);
        }
    }

    /// The section with the key order of the schema. Default values are absent.
    pub fn to_node(&self) -> Node {
        let section = |entries: Vec<(&str, Option<Node>)>| {
            let entries: Vec<_> = entries
                .into_iter()
                .filter_map(|(key, value)| Some((key.to_owned(), value?)))
                .collect();
            (!entries.is_empty()).then_some(Node::Mapping(entries))
        };
        let text = |value: &str| (!value.is_empty()).then(|| Node::string(value));
        let optional = |value: &Option<String>| value.as_deref().and_then(text);
        let flag =
            |value: bool, default: bool| (value != default).then(|| Node::plain(value.to_string()));
        let parameters = |list: &[ExtraParameter]| {
            let entries: Vec<Node> = list
                .iter()
                .map(|parameter| {
                    Node::Mapping(vec![
                        ("name".to_owned(), Node::string(&parameter.name)),
                        ("value".to_owned(), Node::string(&parameter.value)),
                        (
                            "placement".to_owned(),
                            Node::string(parameter.place.as_str()),
                        ),
                    ])
                })
                .collect();
            (!entries.is_empty()).then_some(Node::Sequence(entries))
        };
        let placement = match &self.token_placement {
            OAuth2TokenPlacement::Header { name, .. } => {
                vec![("header", text(name).filter(|_| name != DEFAULT_HEADER))]
            }
            OAuth2TokenPlacement::QueryParam { name } => vec![("query", text(name))],
        };
        let client_placement = (self.credentials_placement
            != OAuth2CredentialsPlacement::BasicAuthHeader)
            .then(|| Node::string(self.credentials_placement.as_str()));
        let sign_in = self.grant == OAuth2GrantType::AuthorizationCode;
        section(vec![
            ("type", text(OAUTH2)),
            ("flow", text(self.grant.as_str())),
            ("authorizationUrl", text(&self.authorization_url)),
            ("accessTokenUrl", text(&self.token_url)),
            ("refreshTokenUrl", optional(&self.refresh_url)),
            ("callbackUrl", optional(&self.callback_url)),
            (
                "credentials",
                section(vec![
                    ("clientId", text(&self.client_id)),
                    ("clientSecret", optional(&self.client_secret)),
                    ("placement", client_placement),
                ]),
            ),
            (
                "resourceOwner",
                section(vec![
                    ("username", optional(&self.username)),
                    ("password", optional(&self.password)),
                ]),
            ),
            ("scope", optional(&self.scope)),
            ("state", optional(&self.state)),
            (
                "pkce",
                section(vec![
                    (
                        "disabled",
                        (sign_in && self.pkce.is_none()).then(|| Node::plain("true")),
                    ),
                    (
                        "method",
                        (self.pkce == Some(PkceMethod::Plain)).then(|| Node::string("plain")),
                    ),
                ]),
            ),
            (
                "additionalParameters",
                section(vec![
                    ("authorizationRequest", parameters(&self.sign_in_parameters)),
                    ("accessTokenRequest", parameters(&self.token_parameters)),
                    ("refreshTokenRequest", parameters(&self.refresh_parameters)),
                ]),
            ),
            (
                "tokenConfig",
                section(vec![
                    ("id", optional(&self.token_id)),
                    ("placement", section(placement)),
                ]),
            ),
            (
                "settings",
                section(vec![
                    ("autoFetchToken", flag(self.auto_fetch, true)),
                    ("autoRefreshToken", flag(self.auto_refresh, true)),
                ]),
            ),
        ])
        .unwrap_or_else(Node::mapping)
    }

    /// Checks the rules of the data model. It makes no network call.
    pub fn validate(&self) -> Result<(), AuthError> {
        let needed = |used: bool, field: &str, value: &str| {
            if used && value.is_empty() {
                return Err(AuthError::MissingField {
                    field: field.to_owned(),
                });
            }
            Ok(())
        };
        let sign_in = self.grant == OAuth2GrantType::AuthorizationCode;
        let owner = self.grant == OAuth2GrantType::PasswordCredentials;
        let empty = String::new();
        let username = self.username.as_ref().unwrap_or(&empty);
        let password = self.password.as_ref().unwrap_or(&empty);
        needed(sign_in, "authorizationUrl", &self.authorization_url)?;
        needed(true, "accessTokenUrl", &self.token_url)?;
        needed(true, "credentials.clientId", &self.client_id)?;
        needed(owner, "resourceOwner.username", username)?;
        needed(owner, "resourceOwner.password", password)?;

        for (field, address) in [
            (
                "authorizationUrl",
                sign_in.then_some(&self.authorization_url),
            ),
            ("accessTokenUrl", Some(&self.token_url)),
            ("refreshTokenUrl", self.refresh_url.as_ref()),
            ("callbackUrl", self.callback_url.as_ref()),
        ] {
            if address.is_some_and(|address| !is_web_address(address)) {
                return Err(AuthError::InvalidAddress {
                    field: field.to_owned(),
                });
            }
        }

        for parameter in &self.sign_in_parameters {
            if parameter.place != ParameterPlace::Query {
                return Err(AuthError::ParameterPlace {
                    name: parameter.name.clone(),
                    place: parameter.place.as_str().to_owned(),
                });
            }
        }
        let all = self.sign_in_parameters.iter();
        let all = all.chain(&self.token_parameters);
        for parameter in all.chain(&self.refresh_parameters) {
            let name = parameter.name.as_str();
            let reserved = match parameter.place {
                ParameterPlace::Header => RESERVED_HEADERS
                    .iter()
                    .any(|header| header.eq_ignore_ascii_case(name)),
                ParameterPlace::Query | ParameterPlace::Body => RESERVED_NAMES.contains(&name),
            };
            if reserved {
                return Err(AuthError::ReservedParameter {
                    name: name.to_owned(),
                });
            }
        }
        Ok(())
    }

    /// The name of the header that contains the token, if the token is in a header.
    pub fn token_header(&self) -> Option<&str> {
        match &self.token_placement {
            OAuth2TokenPlacement::Header { name, .. } => Some(name),
            OAuth2TokenPlacement::QueryParam { .. } => None,
        }
    }

    /// The secret values of the configuration. The caller masks them before the first use.
    pub fn secrets(&self) -> Vec<&str> {
        let all = self.sign_in_parameters.iter();
        let all = all.chain(&self.token_parameters);
        let parameters = all
            .chain(&self.refresh_parameters)
            .filter(|parameter| is_secret_parameter(&parameter.name))
            .map(|parameter| parameter.value.as_str());
        [&self.client_secret, &self.password]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .chain(parameters)
            .filter(|value| !value.is_empty())
            .collect()
    }
}

/// True for an address that starts with `http://` or `https://` and has no control character.
pub fn is_web_address(text: &str) -> bool {
    let starts = |scheme: &str| {
        text.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    };
    (starts("http://") || starts("https://")) && !text.chars().any(char::is_control)
}

/// A token of an identity provider. It exists only in RAM: the type has no conversion to a node,
/// so a save cannot contain a token (FR-030, FR-067).
#[derive(Clone)]
pub struct OAuth2Token {
    pub access_token: Arc<str>,
    pub token_type: Option<String>,
    pub refresh_token: Option<Arc<str>>,
    pub scope: Option<String>,
    pub obtained_at: Instant,
    pub expires_at: Option<Instant>,
}

impl fmt::Debug for OAuth2Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuth2Token")
            .field("has_refresh_token", &self.refresh_token.is_some())
            .field("expires", &self.expires_at.is_some())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::yaml::parse::parse;

    fn node(text: &str) -> Node {
        parse(text, Path::new("test.yml")).unwrap().node
    }

    fn config(text: &str) -> OAuth2Config {
        OAuth2Config::from_node(&node(text)).unwrap()
    }

    const CLIENT: &str = "type: oauth2\nflow: client_credentials\n\
        accessTokenUrl: https://idp/token\ncredentials: {clientId: app}\n";

    #[test]
    fn a_section_gives_its_kind() {
        let read = |text: &str| AuthConfig::from_node(Some(&node(text))).unwrap();
        assert_eq!(AuthConfig::from_node(None).unwrap(), AuthConfig::None);
        assert_eq!(read("inherit"), AuthConfig::Inherit);
        assert_eq!(read("type: basic"), AuthConfig::Other("basic".into()));
        assert!(matches!(read(CLIENT), AuthConfig::OAuth2(_)));
    }

    #[test]
    fn absent_values_have_their_defaults() {
        let config = config(CLIENT);
        assert_eq!(config.pkce, None);
        assert!(config.auto_fetch && config.auto_refresh);
        assert_eq!(
            config.credentials_placement,
            OAuth2CredentialsPlacement::BasicAuthHeader
        );
        assert_eq!(
            config.token_placement,
            OAuth2TokenPlacement::Header {
                name: "Authorization".into(),
                prefix: "Bearer".into()
            }
        );
        assert_eq!(config.validate(), Ok(()));
        // The node has only the values of the file.
        assert_eq!(config.to_node(), node(CLIENT));
    }

    #[test]
    fn an_empty_text_is_an_absent_value() {
        let text = format!("{CLIENT}scope: \"\"\nrefreshTokenUrl: \"\"\nsettings: null\n");
        let config = config(&text);
        assert_eq!((config.scope, config.refresh_url), (None, None));
    }

    #[test]
    fn a_field_of_a_different_grant_type_has_no_effect() {
        let config = config(&format!("{CLIENT}callbackUrl: bad\npkce: 5\n"));
        assert_eq!(config.callback_url, None);
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn a_custom_prefix_applies_only_to_a_header() {
        let mut header = config(CLIENT);
        header.set_prefix(Some(""));
        assert_eq!(
            header.token_placement,
            OAuth2TokenPlacement::Header {
                name: "Authorization".into(),
                prefix: String::new()
            }
        );
        header.set_prefix(None);
        assert_eq!(header, config(CLIENT));
        let mut query = config(&format!(
            "{CLIENT}tokenConfig: {{placement: {{query: t}}}}\n"
        ));
        query.set_prefix(Some("JWT"));
        assert_eq!(query.token_placement.name(), "t");
    }

    #[test]
    fn secret_parameter_names() {
        for name in [
            "client_assertion",
            "My-Secret",
            "PASSWORD2",
            "x_token",
            "apiKey",
        ] {
            assert!(is_secret_parameter(name), "{name}");
        }
        for name in ["audience", "client_assertion_type", "resource", ""] {
            assert!(!is_secret_parameter(name), "{name}");
        }
    }

    #[test]
    fn debug_forms_hide_the_secrets() {
        let config = config(&format!(
            "{CLIENT}additionalParameters:\n  accessTokenRequest:\n    \
             - {{name: api_key, value: hidden-1}}\n    - {{name: audience, value: shown}}\n"
        ));
        assert_eq!(config.secrets(), ["hidden-1"]);
        let token = OAuth2Token {
            access_token: "hidden-2".into(),
            token_type: None,
            refresh_token: Some("hidden-3".into()),
            scope: None,
            obtained_at: Instant::now(),
            expires_at: None,
        };
        let text = format!("{config:?}{:?}{token:?}", config.token_parameters);
        assert!(!text.contains("hidden"), "{text}");
    }

    #[test]
    fn a_web_address_has_a_scheme_and_no_control_character() {
        for address in ["http://a", "HTTPS://a/b?c"] {
            assert!(is_web_address(address), "{address}");
        }
        for address in ["", "ftp://a", "http:/a", "https://a\nb", "javascript:1"] {
            assert!(!is_web_address(address), "{address}");
        }
    }

    #[test]
    fn each_error_has_a_key_of_the_list() {
        for error in [
            AuthError::UnsupportedGrant {
                grant: "implicit".into(),
            },
            AuthError::TokenTimeout { timeout_ms: 5 },
            AuthError::Random,
        ] {
            assert!(AuthError::KEYS.contains(&error.key()));
            assert_eq!(error.to_string(), error.key());
        }
    }
}
