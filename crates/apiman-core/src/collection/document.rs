//! Request documents and default files.
//!
//! A document keeps the full tree of its file. The model is a typed view of the sections
//! that the application uses. A save merges only the changed fields into the tree.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::merge::merge;
use super::prefixes::{self, PrefixDocument};
use super::write::{self, Fingerprint, WriteOptions};
use crate::error::{CoreError, FileWarning};
use crate::protocol::ProtocolKind;
use crate::request::{Assertion, Capture, ClientCertificate, Header, RequestModel, RequestOptions};
use crate::variables::environment::Variable;
use crate::yaml::Node;
use crate::yaml::emit::emit;
use crate::yaml::parse::parse;
use crate::yaml::schema::{self, FileKind};
use crate::yaml::view::View;

/// The result of a save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    /// The tree has no changes. The save did not access the file.
    Unchanged,
    Written,
}

/// The key of the header list in the protocol section.
pub(super) fn header_key(protocol: &ProtocolKind) -> &'static str {
    if *protocol == ProtocolKind::GRPC {
        "metadata"
    } else {
        "headers"
    }
}

/// One request file.
#[derive(Clone)]
pub struct RequestDocument {
    path: PathBuf,
    tree: Node,
    model: RequestModel,
    warnings: Vec<FileWarning>,
    fingerprint: Fingerprint,
    /// The tree before the first change.
    saved_tree: Option<Node>,
    /// The variables of the file, for the secret check.
    saved_variables: Vec<Variable>,
    /// The token prefix that is not saved yet. The collection file contains the prefixes.
    token_prefix: Option<String>,
}

impl fmt::Debug for RequestDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The tree can contain secrets.
        f.debug_struct("RequestDocument")
            .field("path", &self.path)
            .field("model", &self.model)
            .field("warnings", &self.warnings)
            .finish_non_exhaustive()
    }
}

impl RequestDocument {
    /// A document for a file that does not exist yet.
    pub fn new(path: PathBuf, model: RequestModel) -> Self {
        let info = Node::Mapping(vec![
            ("name".into(), Node::string(&model.name)),
            ("type".into(), Node::string(model.protocol.as_str())),
        ]);
        let mut tree = Node::Mapping(vec![("info".into(), info)]);
        let base = RequestModel::new(model.name.clone(), model.protocol.clone());
        merge(&mut tree, &base, &model);
        Self {
            path,
            tree,
            model,
            warnings: Vec::new(),
            fingerprint: Fingerprint::Absent,
            saved_tree: Some(Node::mapping()),
            saved_variables: Vec::new(),
            token_prefix: None,
        }
    }

    /// Reads and parses one request file. `folder_path` starts at the collection root.
    pub(super) fn load(path: PathBuf, folder_path: PathBuf) -> Result<Self, CoreError> {
        let Some(bytes) = write::read_limited(&path)? else {
            return Err(CoreError::NotFound { path });
        };
        let fingerprint = Fingerprint::of(&bytes);
        let tree = parse(&write::to_text(bytes, &path)?, &path)?.node;
        let model = read_model(&tree, &path, folder_path)?;
        let warnings = schema::unknown_fields(&tree, FileKind::Request, &path);
        let saved_variables = model.variables.clone();
        Ok(Self {
            path,
            tree,
            model,
            warnings,
            fingerprint,
            saved_tree: None,
            saved_variables,
            token_prefix: None,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn model(&self) -> &RequestModel {
        &self.model
    }

    /// The tree of the full file.
    pub fn tree(&self) -> &Node {
        &self.tree
    }

    /// The unknown fields of the file.
    pub fn warnings(&self) -> &[FileWarning] {
        &self.warnings
    }

    /// Replaces the model. Only the changed fields go into the tree.
    pub fn set_model(&mut self, model: RequestModel) {
        if model == self.model {
            return;
        }
        if self.saved_tree.is_none() {
            self.saved_tree = Some(self.tree.clone());
        }
        merge(&mut self.tree, &self.model, &model);
        self.model = model;
    }

    /// The node at a descriptor path. A `settings.` path starts at the file root, and each
    /// other path starts in the section of the protocol.
    pub fn field(&self, path: &str) -> Option<&Node> {
        walk(&self.tree, self.model.protocol.as_str(), path)
    }

    /// The node at the same path in the saved file. A new document has none.
    pub fn saved_field(&self, path: &str) -> Option<&Node> {
        let saved = self.saved_tree.as_ref().unwrap_or(&self.tree);
        walk(saved, self.model.protocol.as_str(), path)
    }

    /// Changes or removes a node, and reads the model again. An error changes nothing.
    /// Removing a node that does not exist changes nothing.
    pub fn set_field(&mut self, path: &str, value: Option<Node>) -> Result<(), CoreError> {
        if value.is_none() && self.field(path).is_none() {
            return Ok(());
        }
        let mut tree = self.tree.clone();
        let protocol = self.model.protocol.as_str().to_owned();
        let stored = set_at(&mut tree, &protocol, path, value);
        let Some(()) = stored else {
            return Err(CoreError::InvalidField {
                path: self.path.clone(),
                field: path.to_owned(),
            });
        };
        let model = read_model(&tree, &self.path, self.model.folder_path.clone())?;
        if self.saved_tree.is_none() {
            self.saved_tree = Some(self.tree.clone());
        }
        self.warnings = schema::unknown_fields(&tree, FileKind::Request, &self.path);
        self.tree = tree;
        self.model = model;
        Ok(())
    }

    /// True when the tree or the prefix differs from the saved files.
    pub fn is_modified(&self) -> bool {
        self.token_prefix.is_some()
            || self
                .saved_tree
                .as_ref()
                .is_some_and(|saved| *saved != self.tree)
    }

    /// The prefix that is not saved yet. `None` means that the prefix of the collection file
    /// applies.
    pub fn token_prefix(&self) -> Option<&str> {
        self.token_prefix.as_deref()
    }

    /// Sets the prefix for the next `Collection::save_with_prefix`. `save` does not write it.
    pub fn set_token_prefix(&mut self, prefix: Option<String>) {
        self.token_prefix = prefix;
    }

    /// Goes back to the saved content. A document without changes stays the same.
    pub fn discard_edits(&mut self) -> Result<(), CoreError> {
        self.token_prefix = None;
        let Some(saved) = self.saved_tree.clone() else {
            return Ok(());
        };
        self.model = read_model(&saved, &self.path, self.model.folder_path.clone())?;
        self.warnings = schema::unknown_fields(&saved, FileKind::Request, &self.path);
        self.tree = saved;
        self.saved_tree = None;
        Ok(())
    }

    /// The new content in a temporary file, or `None` without a change.
    fn prepare(&self) -> Result<Option<write::PreparedWrite>, CoreError> {
        if self
            .saved_tree
            .as_ref()
            .is_none_or(|saved| *saved == self.tree)
        {
            return Ok(None);
        }
        let protocol = &self.model.protocol;
        let built_in = [
            ProtocolKind::HTTP,
            ProtocolKind::GRAPHQL,
            ProtocolKind::GRPC,
            ProtocolKind::WEBSOCKET,
        ];
        if !built_in.contains(protocol) {
            return Err(CoreError::UnsupportedProtocol {
                protocol: protocol.to_string(),
            });
        }
        self.check_secrets()?;
        let text = emit(&self.tree, FileKind::Request);
        // The new content must be a file that the loader accepts.
        parse(&text, &self.path)?;
        write::prepare(&self.path, text.as_bytes()).map(Some)
    }

    /// Writes the file atomically.
    pub fn save(&mut self, options: WriteOptions) -> Result<WriteOutcome, CoreError> {
        let Some(prepared) = self.prepare()? else {
            return Ok(WriteOutcome::Unchanged);
        };
        self.fingerprint = prepared.commit(self.fingerprint, options)?;
        self.saved_tree = None;
        self.saved_variables.clone_from(&self.model.variables);
        Ok(WriteOutcome::Written)
    }

    /// The fingerprint of the file as it was read or last written.
    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// Gives the open document the path, name, and fingerprint of a renamed file (FR-097). The
    /// unsaved edits stay. The saved content gets the new name too, so a rename is not an edit.
    pub fn rebase(&mut self, path: PathBuf, name: &str, fingerprint: Fingerprint) {
        self.path = path;
        self.model.name = name.to_owned();
        self.fingerprint = fingerprint;
        set_info_name(&mut self.tree, name);
        if let Some(saved) = self.saved_tree.as_mut() {
            set_info_name(saved, name);
        }
    }

    /// A save must not add or change the value of a secret variable.
    fn check_secrets(&self) -> Result<(), CoreError> {
        let stored = |variable: &&Variable| {
            self.saved_variables
                .iter()
                .any(|saved| saved.name == variable.name && saved.value == variable.value)
        };
        let secret = self
            .model
            .variables
            .iter()
            .filter(|variable| variable.secret && variable.value.is_some())
            .find(|variable| !stored(variable));
        match secret {
            Some(variable) => Err(CoreError::SecretValue {
                path: self.path.clone(),
                name: variable.name.clone(),
            }),
            None => Ok(()),
        }
    }
}

impl PrefixDocument for RequestDocument {
    fn token_prefix(&self) -> Option<&str> {
        self.token_prefix()
    }

    fn set_token_prefix(&mut self, prefix: Option<String>) {
        self.set_token_prefix(prefix);
    }

    fn check_file(&self, options: WriteOptions) -> Result<(), CoreError> {
        match self.prepare()? {
            Some(prepared) => prepared.check(self.fingerprint, options),
            None => Ok(()),
        }
    }

    fn save_file(&mut self, options: WriteOptions) -> Result<WriteOutcome, CoreError> {
        self.save(options)
    }
}

/// The index of the chosen variant of a list: the one with `selected: true`, or the first.
fn variant_index(variants: &[Node]) -> Option<usize> {
    variants
        .iter()
        .position(|variant| variant.get("selected").and_then(Node::as_bool) == Some(true))
        .or(if variants.is_empty() { None } else { Some(0) })
}

/// The mapping that holds the keys of a node. A list of variants gives the `body` key of
/// the chosen variant, as the body of a request does.
fn keys_of(node: &Node) -> Option<&Node> {
    match node.as_sequence() {
        None => Some(node),
        Some(variants) => variant_index(variants).and_then(|index| variants[index].get("body")),
    }
}

/// The mutable form of `keys_of`.
fn keys_of_mut(node: &mut Node) -> Option<&mut Node> {
    match node {
        Node::Sequence(variants) => {
            let index = variant_index(variants)?;
            let Node::Mapping(entries) = &mut variants[index] else {
                return None;
            };
            entries
                .iter_mut()
                .find(|(key, _)| key == "body")
                .map(|(_, value)| value)
        }
        other => Some(other),
    }
}

/// The node at a descriptor path in one tree.
pub(super) fn walk<'a>(root: &'a Node, protocol: &str, path: &str) -> Option<&'a Node> {
    let (start, rest) = match path.strip_prefix("settings.") {
        Some(rest) => (root.get("settings")?, rest),
        None => (root.get(protocol)?, path),
    };
    rest.split('.')
        .try_fold(start, |node, key| keys_of(node)?.get(key))
}

/// Sets or removes the node at a descriptor path. Returns `None` when the path does not fit
/// the tree, for example when a list has no variant.
pub(super) fn set_at(
    root: &mut Node,
    protocol: &str,
    path: &str,
    value: Option<Node>,
) -> Option<()> {
    let create = value.is_some();
    let (start, rest) = match path.strip_prefix("settings.") {
        Some(rest) => ("settings", rest),
        None => (protocol, path),
    };
    let keys: Vec<&str> = rest.split('.').collect();
    let (last, parents) = keys.split_last()?;
    let mut node = child_mut(root, start, create)?;
    for key in parents {
        node = child_mut(keys_of_mut(node)?, key, create)?;
    }
    let keys = keys_of_mut(node)?;
    match value {
        Some(value) => {
            keys.insert_ordered(last, value, &[]);
        }
        None => {
            if let Node::Mapping(entries) = keys {
                entries.retain(|(key, _)| key != last);
            }
            prune(root, start, parents);
        }
    }
    Some(())
}

/// Removes the parents that a removal left empty, from the innermost one. The section `start`
/// stays. The schema does not permit an empty mapping in each place.
fn prune(root: &mut Node, start: &str, parents: &[&str]) {
    for depth in (1..=parents.len()).rev() {
        let parent = child_mut(root, start, false).and_then(|section| {
            parents[..depth - 1].iter().try_fold(section, |node, key| {
                child_mut(keys_of_mut(node)?, key, false)
            })
        });
        let Some(Node::Mapping(entries)) = parent.and_then(keys_of_mut) else {
            return;
        };
        let empty = |node: &Node| node.as_mapping().is_some_and(<[_]>::is_empty);
        let before = entries.len();
        entries.retain(|(key, node)| key != parents[depth - 1] || !empty(node));
        if entries.len() == before {
            return;
        }
    }
}

/// The value of a mapping key. With `create`, a missing key gets an empty mapping.
fn child_mut<'a>(node: &'a mut Node, key: &str, create: bool) -> Option<&'a mut Node> {
    let Node::Mapping(entries) = node else {
        return None;
    };
    if !entries.iter().any(|(name, _)| name == key) {
        if !create {
            return None;
        }
        entries.push((key.to_owned(), Node::mapping()));
    }
    entries
        .iter_mut()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

fn read_model(tree: &Node, path: &Path, folder_path: PathBuf) -> Result<RequestModel, CoreError> {
    let root = View::root(tree, path);
    let Some(info) = root.get("info")? else {
        return Err(CoreError::InvalidField {
            path: path.to_path_buf(),
            field: "info".into(),
        });
    };
    let kind = info.required_text("type")?;
    let protocol = ProtocolKind::new(&kind).map_err(|_| CoreError::InvalidField {
        path: path.to_path_buf(),
        field: "info.type".into(),
    })?;
    let name = match info.optional_text("name")? {
        Some(name) => name,
        None => path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    let mut model = RequestModel::new(name, protocol);
    model.folder_path = folder_path;
    model.tags = info
        .list("tags")?
        .iter()
        .map(View::text)
        .collect::<Result<_, _>>()?;
    if let Some(section) = root.get(&kind)? {
        let headers = header_key(&model.protocol);
        model.headers = section.headers(headers)?;
        let entries = section.node.as_mapping().ok_or_else(|| section.invalid())?;
        model.payload = Node::Mapping(
            entries
                .iter()
                .filter(|(key, _)| key != headers)
                .cloned()
                .collect(),
        );
    }
    if let Some(runtime) = root.get("runtime")? {
        model.variables = runtime.variables("variables")?;
        for item in runtime.list("assertions")? {
            model.assertions.push(assertion(&item)?);
        }
        for item in runtime.list("actions")? {
            if let Some(capture) = capture(&item)? {
                model.captures.push(capture);
            }
        }
    }
    if let Some(settings) = root.get("settings")? {
        read_settings(&settings, &mut model.options)?;
    }
    Ok(model)
}

pub(super) fn assertion(view: &View<'_>) -> Result<Assertion, CoreError> {
    Ok(Assertion {
        expression: view.required_text("expression")?,
        operator: view.required_text("operator")?,
        value: view.optional_text("value")?,
        disabled: view.flag("disabled")?,
    })
}

/// A `set-variable` action after the response with the `runtime` scope is a capture.
pub(super) fn capture(view: &View<'_>) -> Result<Option<Capture>, CoreError> {
    let is = |node: Option<&Node>, text| node.and_then(Node::as_str) == Some(text);
    if !(is(view.node.get("type"), "set-variable")
        && is(view.node.get("phase"), "after-response")
        && is(view.node.get_path(&["variable", "scope"]), "runtime"))
    {
        return Ok(None);
    }
    let text = |section: &str, key: &str| match view.get(section)? {
        Some(section) => section.required_text(key),
        None => Err(view.invalid()),
    };
    Ok(Some(Capture {
        variable: text("variable", "name")?,
        expression: text("selector", "expression")?,
        disabled: view.flag("disabled")?,
    }))
}

/// Reads the settings of a request. A missing value or `inherit` keeps the default.
fn read_settings(settings: &View<'_>, options: &mut RequestOptions) -> Result<(), CoreError> {
    let set = |key| -> Result<Option<View<'_>>, CoreError> {
        Ok(settings
            .get(key)?
            .filter(|value| value.node.as_str() != Some("inherit")))
    };
    let number = |value: View<'_>| {
        value
            .node
            .as_f64()
            .filter(|number| number.is_finite() && *number >= 0.0)
            .ok_or_else(|| value.invalid())
    };
    if let Some(value) = set("timeout")? {
        let milliseconds = number(value)?;
        // The value 0 means "not set".
        options.timeout = (milliseconds >= 1.0).then(|| Duration::from_millis(milliseconds as u64));
    }
    if let Some(value) = set("maxRedirects")? {
        options.max_redirects = number(value)? as u32;
    }
    if let Some(value) = set("followRedirects")?
        && !value.node.as_bool().ok_or_else(|| value.invalid())?
    {
        options.max_redirects = 0;
    }
    Ok(())
}

/// The default values of `opencollection.yml` or `folder.yml`.
#[derive(Clone, PartialEq, Eq)]
pub struct Defaults {
    pub headers: Vec<Header>,
    /// The default gRPC metadata.
    pub metadata: Vec<Header>,
    /// The `request.auth` node.
    pub auth: Option<Node>,
    pub variables: Vec<Variable>,
    /// The `request.settings` node, with one section for each protocol.
    pub settings: Option<Node>,
    /// False when the collection disables the proxy.
    pub use_system_proxy: bool,
    pub client_certificates: Vec<ClientCertificate>,
    /// The custom token prefixes, by item path. Only the collection file supplies them.
    pub token_prefixes: BTreeMap<String, String>,
    /// The warnings of the file.
    pub warnings: Vec<FileWarning>,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            headers: Vec::new(),
            metadata: Vec::new(),
            auth: None,
            variables: Vec::new(),
            settings: None,
            use_system_proxy: true,
            client_certificates: Vec::new(),
            token_prefixes: BTreeMap::new(),
            warnings: Vec::new(),
        }
    }
}

impl fmt::Debug for Defaults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Defaults")
            .field("headers", &self.headers)
            .field("metadata", &self.metadata)
            .field("auth", &self.auth.as_ref().map(|_| "[REDACTED]"))
            .field("variables", &self.variables)
            .field("settings", &self.settings.is_some())
            .field("use_system_proxy", &self.use_system_proxy)
            .field("client_certificates", &self.client_certificates)
            .finish()
    }
}

impl Defaults {
    /// Reads the tree of a collection file or a folder file.
    pub(super) fn from_node(node: &Node, kind: FileKind, path: &Path) -> Result<Self, CoreError> {
        let root = View::root(node, path);
        let mut defaults = Self::default();
        let mut warnings = schema::unknown_fields(node, kind, path);
        if let Some(request) = root.get("request")? {
            defaults.headers = request.headers("headers")?;
            defaults.metadata = request.headers("metadata")?;
            defaults.auth = request.get("auth")?.map(|auth| auth.node.clone());
            defaults.variables = request.variables("variables")?;
            if let Some(settings) = request.get("settings")? {
                // Check the types here, so that an error names this file.
                for protocol in [ProtocolKind::HTTP, ProtocolKind::GRAPHQL] {
                    if let Some(section) = settings.get(protocol.as_str())? {
                        read_settings(&section, &mut RequestOptions::default())?;
                    }
                }
                defaults.settings = Some(settings.node.clone());
            }
            if !request.list("scripts")?.is_empty() {
                warnings.push(FileWarning::new(
                    "warning.script_not_run",
                    vec![("path", path.display().to_string())],
                ));
            }
        }
        if kind == FileKind::Collection
            && let Some(config) = root.get("config")?
        {
            defaults.client_certificates = config.certificates("clientCertificates")?;
            if let Some(proxy) = config.get("proxy")? {
                defaults.use_system_proxy = !proxy.flag("disabled")?;
                if proxy.get("config")?.is_some() {
                    warnings.push(FileWarning::new(
                        "warning.environment_option_unsupported",
                        vec![
                            ("option", "config.proxy.config".to_owned()),
                            ("path", path.display().to_string()),
                        ],
                    ));
                }
            }
        }
        if kind == FileKind::Collection {
            defaults.token_prefixes = prefixes::read(&root)?;
        }
        defaults.warnings = warnings;
        Ok(defaults)
    }
}

/// Sets `info.name` of a request tree, when the tree has it.
fn set_info_name(tree: &mut Node, name: &str) {
    let Node::Mapping(entries) = tree else {
        return;
    };
    let Some((_, info)) = entries.iter_mut().find(|(key, _)| key == "info") else {
        return;
    };
    if let Node::Mapping(fields) = info
        && let Some((_, value)) = fields.iter_mut().find(|(key, _)| key == "name")
    {
        *value = Node::string(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(text: &str) -> Result<RequestModel, CoreError> {
        let path = Path::new("get.yml");
        read_model(&parse(text, path)?.node, path, PathBuf::new())
    }

    #[test]
    fn reads_the_typed_view() {
        let request = model(concat!(
            "info: {type: grpc, tags: [a]}\n",
            "grpc: {url: u, metadata: [{name: n, value: v}]}\n",
            "runtime:\n",
            "  actions:\n",
            "    - {type: set-variable, phase: after-response, selector: {expression: res.body.id}, variable: {name: id, scope: runtime}}\n",
            "    - {type: set-variable, phase: before-request, selector: {expression: x}, variable: {name: y, scope: runtime}}\n",
            "settings: {timeout: 250, followRedirects: false}\n",
        ))
        .unwrap();
        assert_eq!(request.name, "get");
        assert_eq!(request.headers[0].name, "n");
        assert!(request.payload.get("metadata").is_none());
        assert_eq!(request.captures.len(), 1);
        assert_eq!(request.options.timeout, Some(Duration::from_millis(250)));
        assert_eq!(request.options.max_redirects, 0);
    }

    #[test]
    fn zero_and_inherit_keep_the_defaults() {
        let request = model("info: {type: http}\nsettings: {timeout: 0, maxRedirects: inherit}\n");
        assert_eq!(request.unwrap().options, RequestOptions::default());
    }

    #[test]
    fn reports_incorrect_types() {
        for (text, field) in [
            ("a: 1\n", "info"),
            ("info: {name: x}\n", "info.type"),
            ("info: {type: http}\nhttp: 5\n", "http"),
            ("info: {type: http}\nhttp: {headers: x}\n", "http.headers"),
            (
                "info: {type: http}\nsettings: {timeout: soon}\n",
                "settings.timeout",
            ),
        ] {
            let error = model(text).unwrap_err();
            assert_eq!(error.args()[1], ("field", field.to_owned()), "{text}");
        }
    }
}
