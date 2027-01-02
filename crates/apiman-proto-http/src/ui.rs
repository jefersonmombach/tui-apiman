//! The HTTP request editor descriptor.
//!
//! The descriptor follows the tabs and fields of `contracts/http-api.md`.

use apiman_core::auth::callback::DEFAULT_CALLBACK;
use apiman_core::auth::{DEFAULT_HEADER, DEFAULT_PREFIX, INHERIT, OAUTH2};
use apiman_core::protocol::{
    DefaultValue, EntryChoice, FieldCondition, FieldDescriptor, FieldKind, FieldStore,
    ProtocolKind, ProtocolUiDescriptor, TabDescriptor, WholeValue,
};

/// Every key that the descriptor uses.
pub const HTTP_UI_KEYS: &[&str] = &[
    "ui.http.label",
    "ui.http.tab.request",
    "ui.http.tab.params",
    "ui.http.tab.headers",
    "ui.http.tab.body",
    "ui.http.tab.auth",
    "ui.http.tab.options",
    "ui.http.field.method",
    "ui.http.field.url",
    "ui.http.field.params",
    "ui.http.field.headers",
    "ui.http.field.body_type",
    "ui.http.field.body_json",
    "ui.http.field.body_xml",
    "ui.http.field.body_text",
    "ui.http.field.body_form",
    "ui.http.field.body_multipart",
    "ui.http.field.auth_type",
    "ui.http.field.auth_username",
    "ui.http.field.auth_password",
    "ui.http.field.auth_token",
    "ui.http.field.auth_key",
    "ui.http.field.auth_value",
    "ui.http.field.auth_placement",
    "ui.http.field.auth_flow",
    "ui.http.field.auth_authorization_url",
    "ui.http.field.auth_token_url",
    "ui.http.field.auth_refresh_url",
    "ui.http.field.auth_callback_url",
    "ui.http.field.auth_client_id",
    "ui.http.field.auth_client_secret",
    "ui.http.field.auth_client_placement",
    "ui.http.field.auth_owner_username",
    "ui.http.field.auth_owner_password",
    "ui.http.field.auth_scope",
    "ui.http.field.auth_state",
    "ui.http.field.auth_pkce_off",
    "ui.http.field.auth_pkce_method",
    "ui.http.field.auth_token_header",
    "ui.http.field.auth_token_prefix",
    "ui.http.field.auth_token_query",
    "ui.http.field.auth_token_id",
    "ui.http.field.auth_auto_fetch",
    "ui.http.field.auth_auto_refresh",
    "ui.http.field.auth_sign_in_parameters",
    "ui.http.field.auth_token_parameters",
    "ui.http.field.auth_refresh_parameters",
    "ui.http.field.timeout",
    "ui.http.field.max_redirects",
    "ui.http.field.follow_redirects",
];

const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const BODY_TYPES: &[&str] = &[
    "json",
    "xml",
    "text",
    "sparql",
    "form-urlencoded",
    "multipart-form",
];
const AUTH_TYPES: &[&str] = &["basic", "bearer", "apikey", OAUTH2, INHERIT];
/// The values of `auth.flow`.
const CODE: &str = "authorization_code";
const CLIENT: &str = "client_credentials";
const OWNER: &str = "resource_owner_password_credentials";
const FLOWS: &[&str] = &[CLIENT, CODE, OWNER];
const CLIENT_PLACEMENTS: &[&str] = &["basic_auth_header", "body"];
const PKCE_METHODS: &[&str] = &["S256", "plain"];
const PARAMETER_PLACES: &[&str] = &["body", "header", "query"];
const PLACEMENTS: &[&str] = &["header", "query"];

/// Describes the HTTP request editor. It has no terminal code.
pub struct HttpUiDescriptor {
    tabs: Vec<TabDescriptor>,
    /// The tabs for the settings of a folder or a collection.
    defaults_tabs: Vec<TabDescriptor>,
}

impl HttpUiDescriptor {
    /// Creates the descriptor with the tabs of the HTTP editor.
    pub fn new() -> Self {
        Self {
            defaults_tabs: vec![auth_tab()],
            tabs: vec![
                tab(
                    "request",
                    "ui.http.tab.request",
                    vec![
                        field(
                            "method",
                            "method",
                            FieldKind::Choice { options: METHODS },
                            "text",
                        ),
                        field("url", "url", FieldKind::Text, "text"),
                    ],
                ),
                tab(
                    "params",
                    "ui.http.tab.params",
                    vec![entries(
                        field("params", "params", FieldKind::KeyValueList, "text"),
                        "type",
                        &["query", "path"],
                    )],
                ),
                tab(
                    "headers",
                    "ui.http.tab.headers",
                    vec![field("headers", "headers", FieldKind::KeyValueList, "text")],
                ),
                tab(
                    "body",
                    "ui.http.tab.body",
                    vec![
                        clears(
                            field(
                                "body_type",
                                "body.type",
                                FieldKind::Choice {
                                    options: BODY_TYPES,
                                },
                                "text",
                            ),
                            "body",
                        ),
                        when(
                            field("body_json", "body.data", FieldKind::MultilineText, "json"),
                            "body.type",
                            &["json"],
                        ),
                        when(
                            field("body_xml", "body.data", FieldKind::MultilineText, "xml"),
                            "body.type",
                            &["xml"],
                        ),
                        when(
                            field("body_text", "body.data", FieldKind::MultilineText, "text"),
                            "body.type",
                            &["text", "sparql"],
                        ),
                        when(
                            field("body_form", "body.data", FieldKind::KeyValueList, "text"),
                            "body.type",
                            &["form-urlencoded"],
                        ),
                        entries(
                            when(
                                field(
                                    "body_multipart",
                                    "body.data",
                                    FieldKind::KeyValueList,
                                    "text",
                                ),
                                "body.type",
                                &["multipart-form"],
                            ),
                            "type",
                            &["text", "file"],
                        ),
                    ],
                ),
                auth_tab(),
                tab(
                    "options",
                    "ui.http.tab.options",
                    vec![
                        field("timeout", "settings.timeout", FieldKind::Text, "text"),
                        field(
                            "max_redirects",
                            "settings.maxRedirects",
                            FieldKind::Text,
                            "text",
                        ),
                        field(
                            "follow_redirects",
                            "settings.followRedirects",
                            FieldKind::Toggle,
                            "text",
                        ),
                    ],
                ),
            ],
        }
    }
}

/// The tab for the authentication. Requests, folders, and collections have the same fields.
fn auth_tab() -> TabDescriptor {
    let mut auth_type = clears(
        field(
            "auth_type",
            "auth.type",
            FieldKind::Choice {
                options: AUTH_TYPES,
            },
            "text",
        ),
        "auth",
    );
    auth_type.whole_value = Some(WholeValue {
        option: INHERIT,
        path: "auth",
    });
    let mut fields = vec![
        auth_type,
        when(
            field("auth_username", "auth.username", FieldKind::Text, "text"),
            "auth.type",
            &["basic"],
        ),
        secret(when(
            field("auth_password", "auth.password", FieldKind::Text, "text"),
            "auth.type",
            &["basic"],
        )),
        secret(when(
            field("auth_token", "auth.token", FieldKind::Text, "text"),
            "auth.type",
            &["bearer"],
        )),
        when(
            field("auth_key", "auth.key", FieldKind::Text, "text"),
            "auth.type",
            &["apikey"],
        ),
        secret(when(
            field("auth_value", "auth.value", FieldKind::Text, "text"),
            "auth.type",
            &["apikey"],
        )),
        when(
            field(
                "auth_placement",
                "auth.placement",
                FieldKind::Choice {
                    options: PLACEMENTS,
                },
                "text",
            ),
            "auth.type",
            &["apikey"],
        ),
    ];
    fields.extend(oauth2_fields());
    TabDescriptor {
        authorization: true,
        ..tab("auth", "ui.http.tab.auth", fields)
    }
}

/// The fields of OAuth 2.0. With an unsupported grant type, only the grant type is visible.
fn oauth2_fields() -> Vec<FieldDescriptor> {
    let text = |name, path| field(name, path, FieldKind::Text, "text");
    let choice = |name, path, options| field(name, path, FieldKind::Choice { options }, "text");
    let toggle = |name, path| field(name, path, FieldKind::Toggle, "text");
    let list = |name, path| field(name, path, FieldKind::KeyValueList, "text");
    let all = |field| when(field, "auth.flow", FLOWS);
    let code = |field| when(field, "auth.flow", &[CODE]);
    let owner = |field| when(field, "auth.flow", &[OWNER]);
    let mut flow = when(
        choice("auth_flow", "auth.flow", FLOWS),
        "auth.type",
        &[OAUTH2],
    );
    // The schema requires this value, so the editor writes it.
    flow.default = Some(DefaultValue::Written(CLIENT));
    let mut header = shows(
        all(text(
            "auth_token_header",
            "auth.tokenConfig.placement.header",
        )),
        DEFAULT_HEADER,
    );
    header.excludes = Some("auth.tokenConfig.placement.query");
    let mut query = all(text("auth_token_query", "auth.tokenConfig.placement.query"));
    query.excludes = Some("auth.tokenConfig.placement.header");
    let mut prefix = shows(
        all(text("auth_token_prefix", "auth.tokenConfig.prefix")),
        DEFAULT_PREFIX,
    );
    prefix.store = FieldStore::TokenPrefix;
    prefix.excludes = Some("auth.tokenConfig.placement.query");
    vec![
        flow,
        code(text("auth_authorization_url", "auth.authorizationUrl")),
        all(text("auth_token_url", "auth.accessTokenUrl")),
        all(text("auth_refresh_url", "auth.refreshTokenUrl")),
        shows(
            code(text("auth_callback_url", "auth.callbackUrl")),
            DEFAULT_CALLBACK,
        ),
        all(text("auth_client_id", "auth.credentials.clientId")),
        secret(all(text(
            "auth_client_secret",
            "auth.credentials.clientSecret",
        ))),
        shows(
            all(choice(
                "auth_client_placement",
                "auth.credentials.placement",
                CLIENT_PLACEMENTS,
            )),
            CLIENT_PLACEMENTS[0],
        ),
        owner(text("auth_owner_username", "auth.resourceOwner.username")),
        secret(owner(text(
            "auth_owner_password",
            "auth.resourceOwner.password",
        ))),
        all(text("auth_scope", "auth.scope")),
        code(text("auth_state", "auth.state")),
        shows(code(toggle("auth_pkce_off", "auth.pkce.disabled")), "false"),
        shows(
            code(choice("auth_pkce_method", "auth.pkce.method", PKCE_METHODS)),
            PKCE_METHODS[0],
        ),
        header,
        prefix,
        query,
        all(text("auth_token_id", "auth.tokenConfig.id")),
        shows(
            all(toggle("auth_auto_fetch", "auth.settings.autoFetchToken")),
            "true",
        ),
        shows(
            all(toggle(
                "auth_auto_refresh",
                "auth.settings.autoRefreshToken",
            )),
            "true",
        ),
        parameters(
            code(list(
                "auth_sign_in_parameters",
                "auth.additionalParameters.authorizationRequest",
            )),
            &["query"],
        ),
        parameters(
            all(list(
                "auth_token_parameters",
                "auth.additionalParameters.accessTokenRequest",
            )),
            PARAMETER_PLACES,
        ),
        parameters(
            all(list(
                "auth_refresh_parameters",
                "auth.additionalParameters.refreshTokenRequest",
            )),
            PARAMETER_PLACES,
        ),
    ]
}

/// The editor shows the default value while the file has none.
fn shows(mut field: FieldDescriptor, default: &'static str) -> FieldDescriptor {
    field.default = Some(DefaultValue::Shown(default));
    field
}

/// A list of extra parameters. An entry has a place and no enable control, and its name can make
/// its value a secret.
fn parameters(field: FieldDescriptor, places: &'static [&'static str]) -> FieldDescriptor {
    let mut field = entries(field, "placement", places);
    field.entry_toggle = false;
    field.credential_names = true;
    field
}

impl Default for HttpUiDescriptor {
    fn default() -> Self {
        Self::new()
    }
}

fn tab(id: &'static str, label_key: &'static str, fields: Vec<FieldDescriptor>) -> TabDescriptor {
    TabDescriptor {
        id,
        label_key,
        fields,
        authorization: false,
    }
}

/// Builds a field whose label key is `ui.http.field.<name>`, taken from `HTTP_UI_KEYS`.
fn field(
    name: &'static str,
    payload_path: &'static str,
    kind: FieldKind,
    content_type: &'static str,
) -> FieldDescriptor {
    let label_key = HTTP_UI_KEYS
        .iter()
        .copied()
        .find(|key| key.strip_prefix("ui.http.field.") == Some(name))
        .expect("every field has a key in HTTP_UI_KEYS");
    FieldDescriptor::new(payload_path, label_key, kind, content_type)
}

/// The field is shown only when the choice at `payload_path` has one of the `values`.
fn when(
    mut field: FieldDescriptor,
    payload_path: &'static str,
    values: &'static [&'static str],
) -> FieldDescriptor {
    field.visible_when = Some(FieldCondition {
        payload_path,
        values,
    });
    field
}

/// The value of the field is masked.
fn secret(mut field: FieldDescriptor) -> FieldDescriptor {
    field.secret = true;
    field
}

/// Clearing the choice removes the value at `clear_path`.
fn clears(mut field: FieldDescriptor, clear_path: &'static str) -> FieldDescriptor {
    field.clear_path = Some(clear_path);
    field
}

/// Each entry of the list has the key `key`, and the first of `options` is the new value.
fn entries(
    mut field: FieldDescriptor,
    key: &'static str,
    options: &'static [&'static str],
) -> FieldDescriptor {
    field.entry_choice = Some(EntryChoice { key, options });
    field
}

impl ProtocolUiDescriptor for HttpUiDescriptor {
    fn kind(&self) -> ProtocolKind {
        ProtocolKind::HTTP
    }

    fn label_key(&self) -> &'static str {
        "ui.http.label"
    }

    fn tabs(&self) -> &[TabDescriptor] {
        &self.tabs
    }

    fn defaults_tabs(&self) -> &[TabDescriptor] {
        &self.defaults_tabs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn key_list_matches_the_descriptor() {
        let descriptor = HttpUiDescriptor::new();
        let mut used = BTreeSet::from([descriptor.label_key()]);
        for tab in descriptor.tabs() {
            used.insert(tab.label_key);
            for field in &tab.fields {
                used.insert(field.label_key);
            }
        }
        let listed: BTreeSet<&str> = HTTP_UI_KEYS.iter().copied().collect();
        assert_eq!(used, listed);
        assert_eq!(listed.len(), HTTP_UI_KEYS.len(), "duplicate key");
    }

    #[test]
    fn tabs_have_the_contract_order() {
        let descriptor = HttpUiDescriptor::new();
        let ids: Vec<&str> = descriptor.tabs().iter().map(|tab| tab.id).collect();
        assert_eq!(
            ids,
            ["request", "params", "headers", "body", "auth", "options"]
        );
        assert_eq!(descriptor.kind(), ProtocolKind::HTTP);
    }

    #[test]
    fn conditions_name_existing_choice_fields() {
        let descriptor = HttpUiDescriptor::new();
        let fields: Vec<&FieldDescriptor> = descriptor
            .tabs()
            .iter()
            .flat_map(|tab| &tab.fields)
            .collect();
        for field in &fields {
            let Some(condition) = field.visible_when else {
                continue;
            };
            let choice = fields.iter().any(|other| {
                other.payload_path == condition.payload_path
                    && matches!(other.kind, FieldKind::Choice { .. })
            });
            assert!(
                choice,
                "{} depends on {}",
                field.label_key, condition.payload_path
            );
        }
    }

    #[test]
    fn exactly_five_fields_are_secret() {
        let descriptor = HttpUiDescriptor::new();
        let secret: Vec<&str> = descriptor
            .tabs()
            .iter()
            .flat_map(|tab| &tab.fields)
            .filter(|field| field.secret)
            .map(|field| field.label_key)
            .collect();
        assert_eq!(
            secret,
            [
                "ui.http.field.auth_password",
                "ui.http.field.auth_token",
                "ui.http.field.auth_value",
                "ui.http.field.auth_client_secret",
                "ui.http.field.auth_owner_password",
            ]
        );
    }

    /// The labels of the fields that are visible for a grant type.
    fn visible(flow: &str) -> Vec<&'static str> {
        let fields = oauth2_fields();
        fields
            .iter()
            .filter(|field| {
                let condition = field.visible_when.unwrap();
                condition.payload_path == "auth.type" || condition.values.contains(&flow)
            })
            .map(|field| field.label_key.strip_prefix("ui.http.field.auth_").unwrap())
            .collect()
    }

    #[test]
    fn each_grant_type_has_its_fields() {
        let only_code = [
            "authorization_url",
            "callback_url",
            "state",
            "pkce_off",
            "pkce_method",
            "sign_in_parameters",
        ];
        let only_owner = ["owner_username", "owner_password"];
        let code = visible(CODE);
        let client = visible(CLIENT);
        let owner = visible(OWNER);
        assert!(only_code.iter().all(|name| code.contains(name)));
        assert!(only_owner.iter().all(|name| owner.contains(name)));
        assert_eq!(code.len(), client.len() + only_code.len());
        assert_eq!(owner.len(), client.len() + only_owner.len());
        assert_eq!(visible("implicit"), ["flow"]);
    }

    /// A folder and a collection have only the authentication.
    #[test]
    fn the_defaults_have_the_same_authentication_tab() {
        let descriptor = HttpUiDescriptor::new();
        let defaults = descriptor.defaults_tabs();
        assert_eq!(defaults.len(), 1);
        let tab = descriptor.tabs().iter().find(|tab| tab.id == "auth");
        assert_eq!(Some(&defaults[0]), tab);
        assert!(defaults[0].authorization);
        let others = descriptor.tabs().iter().filter(|tab| tab.id != "auth");
        assert!(others.into_iter().all(|tab| !tab.authorization));
    }

    /// The choices of the editor are the values that the configuration accepts.
    #[test]
    fn the_choices_match_the_configuration() {
        use apiman_core::auth::{
            OAuth2CredentialsPlacement, OAuth2GrantType, ParameterPlace, PkceMethod,
        };
        assert!(
            FLOWS
                .iter()
                .all(|text| OAuth2GrantType::from_text(text).is_some())
        );
        let places = CLIENT_PLACEMENTS.iter();
        assert!(
            places
                .into_iter()
                .all(|text| OAuth2CredentialsPlacement::from_text(text).is_some())
        );
        assert!(
            PKCE_METHODS
                .iter()
                .all(|text| PkceMethod::from_text(text).is_some())
        );
        assert!(
            PARAMETER_PLACES
                .iter()
                .all(|text| ParameterPlace::from_text(text).is_some())
        );
    }
}
