//! The document of the open item: a request, or the settings of a folder or of the collection
//! (R15). The editor changes both in the same way.

use std::path::Path;

use apiman_core::collection::{DefaultsDocument, DefaultsOwner, PrefixDocument, RequestDocument};
use apiman_core::error::CoreError;
use apiman_core::protocol::TabDescriptor;
use apiman_core::yaml::Node;
use apiman_engine::registry::ExecutorRegistry;

/// The document that the editor owns until a save.
#[derive(Clone, Debug)]
pub enum OpenDocument {
    Request(Box<RequestDocument>),
    Settings(Box<DefaultsDocument>),
}

impl From<RequestDocument> for OpenDocument {
    fn from(document: RequestDocument) -> Self {
        Self::Request(Box::new(document))
    }
}

impl From<DefaultsDocument> for OpenDocument {
    fn from(document: DefaultsDocument) -> Self {
        Self::Settings(Box::new(document))
    }
}

/// Calls the same function of both documents.
macro_rules! both {
    ($document:expr, $inner:ident => $call:expr) => {
        match $document {
            OpenDocument::Request($inner) => $call,
            OpenDocument::Settings($inner) => $call,
        }
    };
}

impl OpenDocument {
    /// The request, if the open item is one.
    pub fn request(&self) -> Option<&RequestDocument> {
        match self {
            Self::Request(document) => Some(document),
            Self::Settings(_) => None,
        }
    }

    /// True for the settings of the collection. They have no parent.
    pub fn is_collection(&self) -> bool {
        matches!(self, Self::Settings(document) if document.owner() == DefaultsOwner::Collection)
    }

    /// The name of the request, the folder, or the collection.
    pub fn name(&self) -> &str {
        match self {
            Self::Request(document) => &document.model().name,
            Self::Settings(document) => document.name(),
        }
    }

    /// The file of the document.
    pub fn path(&self) -> &Path {
        both!(self, document => document.path())
    }

    /// True when a descriptor has tabs for this document.
    pub fn has_tabs(&self, registry: &ExecutorRegistry) -> bool {
        match self {
            Self::Request(document) => registry.descriptor(&document.model().protocol).is_some(),
            Self::Settings(_) => self.tabs(registry).is_some(),
        }
    }

    /// The tabs of the editor for this document. `None` means that no descriptor has them.
    pub fn tabs<'a>(&self, registry: &'a ExecutorRegistry) -> Option<&'a [TabDescriptor]> {
        match self {
            Self::Request(document) => registry
                .descriptor(&document.model().protocol)
                .map(|descriptor| descriptor.tabs()),
            Self::Settings(_) => registry
                .descriptors()
                .into_iter()
                .map(|descriptor| descriptor.defaults_tabs())
                .find(|tabs| !tabs.is_empty()),
        }
    }

    pub fn field(&self, path: &str) -> Option<&Node> {
        both!(self, document => document.field(path))
    }

    pub fn saved_field(&self, path: &str) -> Option<&Node> {
        both!(self, document => document.saved_field(path))
    }

    pub fn set_field(&mut self, path: &str, value: Option<Node>) -> Result<(), CoreError> {
        both!(self, document => document.set_field(path, value))
    }

    pub fn is_modified(&self) -> bool {
        both!(self, document => document.is_modified())
    }

    pub fn discard_edits(&mut self) -> Result<(), CoreError> {
        both!(self, document => document.discard_edits())
    }

    /// The prefix of the token that is not saved yet.
    pub fn token_prefix(&self) -> Option<&str> {
        both!(self, document => document.token_prefix())
    }

    pub fn set_token_prefix(&mut self, prefix: Option<String>) {
        both!(self, document => document.set_token_prefix(prefix));
    }

    /// The document for a save together with the prefix.
    pub fn as_prefix_document(&mut self) -> &mut dyn PrefixDocument {
        both!(self, document => &mut **document)
    }
}
