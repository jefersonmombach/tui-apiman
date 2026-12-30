//! The HTTP request editor descriptor.
//!
//! The descriptor follows the tabs and fields of `contracts/http-api.md`.

use apiman_core::protocol::{
    EditorHint, EntryChoice, FieldCondition, FieldDescriptor, FieldKind, ProtocolKind,
    ProtocolUiDescriptor, TabDescriptor,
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
const AUTH_TYPES: &[&str] = &["basic", "bearer", "apikey"];
const PLACEMENTS: &[&str] = &["header", "query"];

/// Describes the HTTP request editor. It has no terminal code.
pub struct HttpUiDescriptor {
    tabs: Vec<TabDescriptor>,
}

impl HttpUiDescriptor {
    /// Creates the descriptor with the tabs of the HTTP editor.
    pub fn new() -> Self {
        Self {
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
                tab(
                    "auth",
                    "ui.http.tab.auth",
                    vec![
                        clears(
                            field(
                                "auth_type",
                                "auth.type",
                                FieldKind::Choice {
                                    options: AUTH_TYPES,
                                },
                                "text",
                            ),
                            "auth",
                        ),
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
                    ],
                ),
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
    FieldDescriptor {
        payload_path,
        label_key,
        kind,
        editor: EditorHint { content_type },
        secret: false,
        visible_when: None,
        clear_path: None,
        entry_choice: None,
    }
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
    fn exactly_three_fields_are_secret() {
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
            ]
        );
    }
}
