//! Protocol identifiers and traits.

use std::fmt;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use crate::error::CoreError;
use crate::request::RequestModel;
use crate::response::ResponseModel;

const MAX_KIND_LENGTH: usize = 64;

/// The identifier of a protocol. It is built-in or custom.
#[derive(Clone)]
pub struct ProtocolKind(Text);

#[derive(Clone)]
enum Text {
    Static(&'static str),
    Shared(Arc<str>),
}

impl ProtocolKind {
    pub const HTTP: Self = Self(Text::Static("http"));
    pub const GRAPHQL: Self = Self(Text::Static("graphql"));
    pub const GRPC: Self = Self(Text::Static("grpc"));
    pub const WEBSOCKET: Self = Self(Text::Static("websocket"));

    /// Creates an identifier of 1 to 64 characters from `a-z`, `0-9`, and `-`.
    pub fn new(kind: &str) -> Result<Self, CoreError> {
        let valid = (1..=MAX_KIND_LENGTH).contains(&kind.len())
            && kind
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if valid {
            Ok(Self(Text::Shared(kind.into())))
        } else {
            Err(CoreError::InvalidProtocolKind {
                kind: kind.to_owned(),
            })
        }
    }

    /// The identifier text.
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Text::Static(text) => text,
            Text::Shared(text) => text,
        }
    }
}

impl PartialEq for ProtocolKind {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for ProtocolKind {}

impl Hash for ProtocolKind {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl fmt::Display for ProtocolKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for ProtocolKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ProtocolKind({:?})", self.as_str())
    }
}

/// A boxed future that can move between threads. It keeps the trait object safe.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The run settings that an executor receives with each request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionContext {
    /// The maximum number of response body bytes in RAM.
    pub ram_limit: u64,
    /// The directory for large bodies. `None` selects the system temporary directory.
    pub temp_dir: Option<PathBuf>,
    /// The root directory of the collection, if the request comes from one.
    pub collection_root: Option<PathBuf>,
}

/// Runs the requests of one protocol.
///
/// Rules for an implementation:
///
/// - The request contains no variable tokens that the resolver can replace.
/// - Create the body with [`ResponseBodyWriter`](crate::response::ResponseBodyWriter) and
///   `context.ram_limit`.
/// - Stop all work when the caller drops the future. Do not start a detached task.
/// - Obey `request.options`. The engine always sets `timeout` before the call and also
///   enforces it.
/// - Return [`CoreError::Protocol`] with your own i18n key for a protocol failure.
/// - Return an error for an unsupported authentication type. Do not send that request
///   (FR-115).
pub trait ProtocolExecutor: Send + Sync {
    /// The protocol of this executor.
    fn kind(&self) -> ProtocolKind;

    /// Runs one request after variable substitution.
    fn execute<'a>(
        &'a self,
        request: &'a RequestModel,
        context: &'a ExecutionContext,
    ) -> BoxFuture<'a, Result<ResponseModel, CoreError>>;
}

/// The content type that an editor uses for a field, for example `json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorHint {
    pub content_type: &'static str,
}

/// The kind of input of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Choice { options: &'static [&'static str] },
    Toggle,
    KeyValueList,
    MultilineText,
}

/// One field of a request editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDescriptor {
    /// The path of the value in the payload, with dots between keys.
    pub payload_path: &'static str,
    pub label_key: &'static str,
    pub kind: FieldKind,
    pub editor: EditorHint,
}

/// One tab of a request editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabDescriptor {
    pub id: &'static str,
    pub label_key: &'static str,
    pub fields: Vec<FieldDescriptor>,
}

/// Metadata that a user interface uses to show one protocol. It has no terminal code.
pub trait ProtocolUiDescriptor: Send + Sync {
    fn kind(&self) -> ProtocolKind;
    fn label_key(&self) -> &'static str;
    fn tabs(&self) -> &[TabDescriptor];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_compare_by_text() {
        assert_eq!(ProtocolKind::new("http").unwrap(), ProtocolKind::HTTP);
        assert_eq!(
            ProtocolKind::new("my-proto-2").unwrap().as_str(),
            "my-proto-2"
        );
    }

    #[test]
    fn rejects_invalid_identifiers() {
        for kind in ["", "Http", "a b", "é", &"a".repeat(65)] {
            let error = ProtocolKind::new(kind).unwrap_err();
            assert_eq!(error.key(), "error.protocol.invalid_kind", "{kind}");
        }
        assert!(ProtocolKind::new(&"a".repeat(64)).is_ok());
    }
}
