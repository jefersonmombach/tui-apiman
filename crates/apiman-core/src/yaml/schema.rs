//! Known keys and canonical order.
//!
//! One table lists the keys of each mapping of the official schema. The parser uses it to
//! find unknown keys. The writer uses it to sort keys. A definition with several variants
//! lists the keys of all variants.

use std::path::Path;

use super::Node;
use crate::error::FileWarning;
use crate::protocol::ProtocolKind;

/// A known key and the definition of its value. A list uses the definition for each item.
/// `None` means that the value has no defined keys: a scalar or free-form data.
pub type Field = (&'static str, Option<&'static Def>);

/// The known keys of one mapping, in canonical order.
pub struct Def {
    pub fields: &'static [Field],
    /// A second key list for a mapping that contains the given key.
    pub alternative: Option<(&'static str, &'static Def)>,
}

impl Def {
    /// The definition that applies to a mapping with these entries.
    pub fn select(&'static self, entries: &[(String, Node)]) -> &'static Def {
        match self.alternative {
            Some((marker, other)) if entries.iter().any(|(key, _)| key == marker) => other,
            _ => self,
        }
    }

    /// The position of a key and the definition of its value.
    pub fn find(&self, key: &str) -> Option<(usize, Option<&'static Def>)> {
        let rank = self.fields.iter().position(|(name, _)| *name == key)?;
        Some((rank, self.fields[rank].1))
    }
}

/// The kind of a collection file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Request,
    Collection,
    Folder,
    Environment,
}

impl FileKind {
    /// The definition of the root mapping. A request file selects it with `info.type`.
    pub fn definition(self, root: &Node) -> &'static Def {
        match self {
            Self::Request => request_definition(
                root.get_path(&["info", "type"])
                    .and_then(Node::as_str)
                    .unwrap_or_default(),
            ),
            Self::Collection => &COLLECTION,
            Self::Folder => &FOLDER,
            Self::Environment => &ENVIRONMENT,
        }
    }
}

/// The definition of a request file of one protocol.
pub fn request_definition(protocol: &str) -> &'static Def {
    if protocol == ProtocolKind::HTTP.as_str() {
        &HTTP_REQUEST
    } else if protocol == ProtocolKind::GRAPHQL.as_str() {
        &GRAPHQL_REQUEST
    } else if protocol == ProtocolKind::GRPC.as_str() {
        &GRPC_REQUEST
    } else if protocol == ProtocolKind::WEBSOCKET.as_str() {
        &WEBSOCKET_REQUEST
    } else {
        &ITEM
    }
}

/// One warning for each key that the official schema does not define.
pub fn unknown_fields(root: &Node, kind: FileKind, path: &Path) -> Vec<FileWarning> {
    let mut warnings = Vec::new();
    check(
        root,
        kind.definition(root),
        &mut String::new(),
        path,
        &mut warnings,
    );
    warnings
}

fn check(
    node: &Node,
    def: &'static Def,
    field: &mut String,
    path: &Path,
    warnings: &mut Vec<FileWarning>,
) {
    let length = field.len();
    match node {
        Node::Scalar(_) => {}
        Node::Sequence(items) => {
            for (index, item) in items.iter().enumerate() {
                field.push_str(&format!("[{index}]"));
                check(item, def, field, path, warnings);
                field.truncate(length);
            }
        }
        Node::Mapping(entries) => {
            let def = def.select(entries);
            for (key, value) in entries {
                if length > 0 {
                    field.push('.');
                }
                field.push_str(key);
                match def.find(key) {
                    None => warnings.push(FileWarning::unknown_field(path, field)),
                    Some((_, Some(child))) => check(value, child, field, path, warnings),
                    Some((_, None)) => {}
                }
                field.truncate(length);
            }
        }
    }
}

macro_rules! child {
    () => {
        None
    };
    ($def:ident) => {
        Some(&$def)
    };
}

macro_rules! defs {
    ($($name:ident { $($key:literal $(: $child:ident)?),* $(,)? })*) => {
        $(static $name: Def = Def {
            fields: &[$(($key, child!($($child)?))),*],
            alternative: None,
        };)*
    };
}

defs! {
    COLLECTION {
        "opencollection", "info": COLLECTION_INFO, "config": CONFIG, "items": ITEM,
        "request": REQUEST_DEFAULTS, "docs": DOCUMENTATION, "bundled", "extensions",
    }
    FOLDER {
        "info": FOLDER_INFO, "items": ITEM, "request": REQUEST_DEFAULTS, "docs": DOCUMENTATION,
    }
    ENVIRONMENT {
        "name", "extends", "color", "description": DOCUMENTATION, "variables": ENV_VARIABLE,
        "externalSecrets": EXTERNAL_SECRETS, "clientCertificates": CERTIFICATE, "dotEnvFilePath",
    }

    HTTP_REQUEST {
        "info": REQUEST_INFO, "http": HTTP, "runtime": RUNTIME, "settings": HTTP_SETTINGS,
        "examples": EXAMPLE, "docs", "app": APP,
    }
    GRAPHQL_REQUEST {
        "info": REQUEST_INFO, "graphql": GRAPHQL, "runtime": RUNTIME,
        "settings": GRAPHQL_SETTINGS, "docs",
    }
    GRPC_REQUEST { "info": REQUEST_INFO, "grpc": GRPC, "runtime": GRPC_RUNTIME, "docs" }
    WEBSOCKET_REQUEST {
        "info": REQUEST_INFO, "websocket": WEBSOCKET, "runtime": WEBSOCKET_RUNTIME,
        "settings": WEBSOCKET_SETTINGS, "docs",
    }
    // An item of a bundled collection, and a file of an unknown protocol.
    ITEM {
        "info": REQUEST_INFO, "http": HTTP, "graphql": GRAPHQL, "grpc": GRPC,
        "websocket": WEBSOCKET, "runtime": RUNTIME, "settings": ANY_SETTINGS,
        "examples": EXAMPLE, "items": ITEM, "request": REQUEST_DEFAULTS, "docs": DOCUMENTATION,
        "app": APP, "type", "script", "code",
    }

    COLLECTION_INFO { "name", "summary", "version", "authors": AUTHOR }
    AUTHOR { "name", "email", "url" }
    FOLDER_INFO { "name", "description": DOCUMENTATION, "type", "seq", "tags" }
    REQUEST_INFO { "name", "type", "seq", "tags", "description": DOCUMENTATION }
    DOCUMENTATION { "content", "type" }

    HTTP {
        "method", "url", "headers": HEADER, "params": PARAM, "body": HTTP_BODY, "auth": AUTH,
    }
    GRAPHQL {
        "method", "url", "headers": HEADER, "params": PARAM, "body": GRAPHQL_BODY, "auth": AUTH,
    }
    GRPC {
        "url", "method", "methodType", "protoFilePath", "metadata": HEADER,
        "message": GRPC_MESSAGE, "auth": AUTH,
    }
    WEBSOCKET { "url", "headers": HEADER, "message": WEBSOCKET_MESSAGE, "auth": AUTH }
    HEADER { "name", "value", "description": DOCUMENTATION, "disabled" }
    PARAM { "name", "value", "description": DOCUMENTATION, "type", "disabled" }
    HTTP_BODY { "type", "data": BODY_DATA, "title", "selected", "body": HTTP_BODY_CONTENT }
    HTTP_BODY_CONTENT { "type", "data": BODY_DATA }
    FILE_DATA { "filePath", "contentType", "selected", "description" }
    GRAPHQL_BODY { "query", "variables", "title", "selected", "body": GRAPHQL_CONTENT }
    GRAPHQL_CONTENT { "query", "variables" }
    GRPC_MESSAGE { "title", "selected", "message" }
    WEBSOCKET_MESSAGE { "type", "data", "title", "selected", "message": WEBSOCKET_CONTENT }
    WEBSOCKET_CONTENT { "type", "data" }

    RUNTIME {
        "variables": VARIABLE, "scripts": SCRIPT, "assertions": ASSERTION, "actions": ACTION,
    }
    GRPC_RUNTIME { "variables": VARIABLE, "scripts": SCRIPT, "assertions": ASSERTION }
    WEBSOCKET_RUNTIME { "variables": VARIABLE, "scripts": SCRIPT }
    VARIABLE { "name", "value": VARIABLE_VALUE, "description": DOCUMENTATION, "disabled" }
    ENV_VARIABLE {
        "secret", "name", "value": VARIABLE_VALUE, "description": DOCUMENTATION, "disabled",
        "type",
    }
    VARIABLE_VALUE { "type", "data", "title", "selected", "value": TYPED_VALUE }
    TYPED_VALUE { "type", "data" }
    SCRIPT { "type", "code" }
    ASSERTION { "expression", "operator", "value", "disabled", "description": DOCUMENTATION }
    ACTION {
        "type", "description": DOCUMENTATION, "phase", "selector": SELECTOR,
        "variable": ACTION_VARIABLE, "disabled",
    }
    SELECTOR { "expression", "method" }
    ACTION_VARIABLE { "name", "scope" }

    HTTP_SETTINGS {
        "encodeUrl", "timeout", "followRedirects", "forwardAuthorizationHeader", "maxRedirects",
        "omitHeaders", "httpVersion",
    }
    GRAPHQL_SETTINGS {
        "encodeUrl", "timeout", "followRedirects", "forwardAuthorizationHeader", "maxRedirects",
        "httpVersion",
    }
    WEBSOCKET_SETTINGS { "timeout", "keepAliveInterval" }
    ANY_SETTINGS {
        "encodeUrl", "timeout", "followRedirects", "forwardAuthorizationHeader", "maxRedirects",
        "omitHeaders", "httpVersion", "keepAliveInterval",
    }

    EXAMPLE {
        "name", "description": DOCUMENTATION, "request": EXAMPLE_REQUEST,
        "response": EXAMPLE_RESPONSE,
    }
    EXAMPLE_REQUEST { "url", "method", "headers": HEADER, "params": PARAM, "body": HTTP_BODY_CONTENT }
    EXAMPLE_RESPONSE { "status", "statusText", "headers": RESPONSE_HEADER, "body": EXAMPLE_BODY }
    RESPONSE_HEADER { "name", "value" }
    EXAMPLE_BODY { "type", "data" }
    APP { "enabled", "code" }

    REQUEST_DEFAULTS {
        "headers": HEADER, "metadata": HEADER, "auth": AUTH, "variables": VARIABLE,
        "scripts": SCRIPT, "settings": DEFAULT_SETTINGS,
    }
    DEFAULT_SETTINGS { "http": HTTP_SETTINGS, "graphql": GRAPHQL_SETTINGS }

    CONFIG {
        "environments": ENVIRONMENT, "protobuf": PROTOBUF, "proxy": PROXY,
        "clientCertificates": CERTIFICATE,
    }
    PROTOBUF { "protoFiles": PROTO_FILE, "importPaths": IMPORT_PATH }
    PROTO_FILE { "type", "path" }
    IMPORT_PATH { "path", "disabled" }
    PROXY { "disabled", "inherit", "config": PROXY_CONNECTION }
    PROXY_CONNECTION { "protocol", "hostname", "port", "auth": PROXY_AUTH, "bypassProxy" }
    PROXY_AUTH { "disabled", "username", "password" }
    CERTIFICATE {
        "domain", "type", "certificateFilePath", "privateKeyFilePath", "pkcs12FilePath",
        "passphrase", "disabled",
    }
    EXTERNAL_SECRETS { "type", "variables": EXTERNAL_SECRET }
    EXTERNAL_SECRET {
        "name", "description": DOCUMENTATION, "disabled", "path", "secretName", "vaultName",
        "projectId", "secretReference",
    }

    AUTH {
        "type", "flow", "accessKeyId", "secretAccessKey", "sessionToken", "service", "region",
        "profileName", "username", "password", "domain", "token", "key", "value",
        "consumerKey", "consumerSecret", "accessToken", "accessTokenSecret", "authorizationUrl",
        "accessTokenUrl", "refreshTokenUrl", "callbackUrl", "verifier", "signatureMethod",
        "privateKey": PRIVATE_KEY, "timestamp", "nonce", "version", "realm", "placement",
        "includeBodyHash", "credentials": CREDENTIALS, "resourceOwner": RESOURCE_OWNER, "scope",
        "state", "pkce": PKCE, "additionalParameters": ADDITIONAL_PARAMETERS,
        "tokenConfig": TOKEN_CONFIG, "settings": OAUTH2_SETTINGS,
    }
    PRIVATE_KEY { "type", "value" }
    CREDENTIALS { "clientId", "clientSecret", "placement" }
    RESOURCE_OWNER { "username", "password" }
    PKCE { "disabled", "method" }
    ADDITIONAL_PARAMETERS {
        "authorizationRequest": ADDITIONAL_PARAMETER, "accessTokenRequest": ADDITIONAL_PARAMETER,
        "refreshTokenRequest": ADDITIONAL_PARAMETER,
    }
    ADDITIONAL_PARAMETER { "name", "value", "placement" }
    TOKEN_CONFIG { "id", "placement": TOKEN_PLACEMENT, "source" }
    TOKEN_PLACEMENT { "header", "query" }
    OAUTH2_SETTINGS { "autoFetchToken", "autoRefreshToken" }
}

// A multipart field and a file body share the key `data`. `filePath` selects the file order.
static BODY_DATA: Def = Def {
    fields: &[
        ("name", None),
        ("type", None),
        ("value", None),
        ("description", Some(&DOCUMENTATION)),
        ("contentType", None),
        ("disabled", None),
    ],
    alternative: Some(("filePath", &FILE_DATA)),
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::parse::parse;

    fn fields(text: &str, kind: FileKind) -> Vec<String> {
        let node = parse(text, Path::new("a.yml")).unwrap().node;
        unknown_fields(&node, kind, Path::new("a.yml"))
            .iter()
            .map(|warning| warning.args()[1].1.clone())
            .collect()
    }

    #[test]
    fn finds_unknown_keys_at_each_depth() {
        let text = "info: {type: http, x: 1}\nhttp: {headers: [{name: a, y: 2}]}\nz: {w: 1}\n";
        assert_eq!(
            fields(text, FileKind::Request),
            ["info.x", "http.headers[0].y", "z"]
        );
    }

    #[test]
    fn keys_depend_on_the_protocol() {
        let text = "info: {type: grpc}\nruntime: {actions: []}\n";
        assert_eq!(fields(text, FileKind::Request), ["runtime.actions"]);
    }

    #[test]
    fn accepts_free_form_extensions() {
        let text = "extensions: {anything: {at: all}}\n";
        assert!(fields(text, FileKind::Collection).is_empty());
    }
}
