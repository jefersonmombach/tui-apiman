//! The default values of the collection and the folders.

use std::sync::Arc;
use std::time::Duration;

use apiman_core::collection::{Defaults, RequestDocument};
use apiman_core::error::CoreError;
use apiman_core::protocol::ProtocolKind;
use apiman_core::request::{ClientCertificate, Header, RequestModel};
use apiman_core::yaml::Node;

const INHERIT: &str = "inherit";

/// The item that has the effective authentication section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuthSource {
    /// The request itself.
    Own,
    /// A folder of the list `Inherited.folders`.
    Folder(usize),
    Collection,
}

/// The defaults that apply to one request.
pub(crate) struct Inherited<'a> {
    pub(crate) collection: &'a Defaults,
    /// The nearest folder is first.
    pub(crate) folders: &'a [Arc<Defaults>],
    /// The redirect limit of the caller. It applies when no file sets a limit.
    pub(crate) caller_max_redirects: Option<u32>,
}

impl<'a> Inherited<'a> {
    /// The levels from the nearest folder to the collection.
    fn levels(&self) -> impl DoubleEndedIterator<Item = &'a Defaults> {
        self.folders
            .iter()
            .map(Arc::as_ref)
            .collect::<Vec<_>>()
            .into_iter()
            .chain(std::iter::once(self.collection))
    }

    /// The headers of all levels. A nearer header replaces the same name.
    fn headers(&self, request: &RequestModel) -> Vec<Header> {
        let grpc = request.protocol == ProtocolKind::GRPC;
        let defaults = self.levels().rev().map(|level| {
            if grpc {
                &level.metadata
            } else {
                &level.headers
            }
        });
        let mut result: Vec<Header> = Vec::new();
        for level in defaults.chain(std::iter::once(&request.headers)) {
            let names: Vec<String> = level
                .iter()
                .filter(|header| !header.disabled)
                .map(|header| header.name.to_lowercase())
                .collect();
            result.retain(|header| !names.contains(&header.name.to_lowercase()));
            result.extend(level.iter().cloned());
        }
        // A disabled header of a default file has no use.
        let own = result.len() - request.headers.len();
        let mut index = 0;
        result.retain(|header| {
            index += 1;
            index > own || !header.disabled
        });
        result
    }

    /// The nearest authentication that is not `inherit`, and its source.
    fn auth(&self) -> Option<(AuthSource, &'a Node)> {
        self.levels()
            .enumerate()
            .filter_map(|(index, level)| {
                let source = if index < self.folders.len() {
                    AuthSource::Folder(index)
                } else {
                    AuthSource::Collection
                };
                Some((source, level.auth.as_ref()?))
            })
            .find(|(_, auth)| auth.as_str() != Some(INHERIT))
    }

    /// The item that has the effective authentication section of a request. Without a section,
    /// the source is `None`.
    pub(crate) fn auth_source(&self, document: &RequestDocument) -> Option<AuthSource> {
        match document.model().payload.get("auth")? {
            auth if auth.as_str() == Some(INHERIT) => self.auth().map(|(source, _)| source),
            _ => Some(AuthSource::Own),
        }
    }

    /// The value of one setting: the request value, or the nearest default value.
    fn setting(
        &self,
        document: &'a RequestDocument,
        key: &str,
        is_set: impl Fn(&Node) -> bool,
    ) -> Option<&'a Node> {
        // The schema has default settings for these protocols only.
        let protocol = &document.model().protocol;
        let section = [ProtocolKind::HTTP, ProtocolKind::GRAPHQL]
            .contains(protocol)
            .then(|| protocol.as_str());
        let set = |node: &&Node| !node.is_null() && node.as_str() != Some(INHERIT) && is_set(node);
        document
            .tree()
            .get_path(&["settings", key])
            .filter(set)
            .or_else(|| {
                self.levels()
                    .filter_map(|level| level.settings.as_ref()?.get_path(&[section?, key]))
                    .find(set)
            })
    }

    /// Applies the defaults to the model of a request.
    pub(crate) fn apply(
        &self,
        document: &'a RequestDocument,
        environment_certificates: &[ClientCertificate],
    ) -> Result<RequestModel, CoreError> {
        let mut request = document.model().clone();
        request.headers = self.headers(&request);

        if request.payload.get("auth").and_then(Node::as_str) == Some(INHERIT)
            && let Node::Mapping(entries) = &mut request.payload
        {
            match self.auth() {
                Some((_, auth)) => {
                    for (_, value) in entries.iter_mut().filter(|(key, _)| key == "auth") {
                        value.clone_from(auth);
                    }
                }
                None => entries.retain(|(key, _)| key != "auth"),
            }
        }

        let invalid = |key: &str| CoreError::InvalidField {
            path: document.path().to_path_buf(),
            field: format!("settings.{key}"),
        };
        let number = |node: &Node, key| {
            node.as_f64()
                .filter(|number| number.is_finite() && *number >= 0.0)
                .ok_or_else(|| invalid(key))
        };
        // The value 0 of a timeout means "not set".
        if let Some(node) = self.setting(document, "timeout", |node| node.as_f64() != Some(0.0)) {
            let milliseconds = number(node, "timeout")?;
            request.options.timeout = Some(Duration::from_millis(milliseconds as u64));
        }
        let mut file_redirects = None;
        if let Some(node) = self.setting(document, "maxRedirects", |_| true) {
            file_redirects = Some(number(node, "maxRedirects")? as u32);
        }
        if let Some(node) = self.setting(document, "followRedirects", |_| true)
            && !node.as_bool().ok_or_else(|| invalid("followRedirects"))?
        {
            file_redirects = Some(0);
        }
        // The lower value applies when a file and the caller both set a limit (FR-079).
        request.options.max_redirects = match (file_redirects, self.caller_max_redirects) {
            (Some(file), Some(caller)) => file.min(caller),
            (Some(file), None) => file,
            (None, Some(caller)) => caller,
            (None, None) => request.options.max_redirects,
        };
        request.options.use_system_proxy = self.collection.use_system_proxy;
        request.options.client_certificates = environment_certificates
            .iter()
            .chain(&self.collection.client_certificates)
            .cloned()
            .collect();
        Ok(request)
    }
}
