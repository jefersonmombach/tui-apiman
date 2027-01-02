//! Variable scopes and resolution.

pub mod dotenv;
pub mod environment;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::{CoreError, ExpansionKind};
use crate::limits::{MAX_EXPANSION_DEPTH, MAX_EXPANSIONS_PER_TEXT, MAX_RESOLVED_TEXT_BYTES};
use crate::request::{CertificateFiles, RequestModel};
use crate::yaml::{Node, Scalar};
use dotenv::DotenvValues;
use environment::Variable;

const PROCESS_PREFIX: &str = "process.env.";

/// Reads one process environment variable.
type Lookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What the resolver does with an undefined variable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResolveMode {
    /// Returns an error.
    #[default]
    Strict,
    /// Keeps the token unchanged.
    KeepUndefined,
}

/// The values that the redactor must mask.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RedactionValues {
    /// Values of secret variables. The redactor masks each non-empty value.
    pub secrets: Vec<String>,
    /// Other values. The redactor masks them by length.
    pub limited: Vec<String>,
}

impl fmt::Debug for RedactionValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedactionValues").finish_non_exhaustive()
    }
}

/// All variables of one request, in the order of their priority.
///
/// The default value has no variables and permits no process variables.
#[derive(Clone, Default)]
pub struct VariableScopes {
    captured: BTreeMap<String, String>,
    /// Values of the caller.
    pub overrides: BTreeMap<String, String>,
    pub request: Vec<Variable>,
    /// The nearest folder is first.
    pub folders: Vec<Vec<Variable>>,
    /// The variables of the active environment.
    pub environment: Vec<Variable>,
    pub dotenv: DotenvValues,
    pub collection: Vec<Variable>,
    permitted: Vec<String>,
    lookup: Option<Lookup>,
}

impl fmt::Debug for VariableScopes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VariableScopes")
            .field("captured", &self.captured.keys())
            .field("overrides", &self.overrides.keys())
            .field("request", &self.request)
            .field("folders", &self.folders)
            .field("environment", &self.environment)
            .field("dotenv", &self.dotenv)
            .field("collection", &self.collection)
            .field("permitted", &self.permitted)
            .finish_non_exhaustive()
    }
}

/// The enabled variable with this name. The last one applies.
fn find<'a>(variables: &'a [Variable], name: &str) -> Option<&'a Variable> {
    variables
        .iter()
        .rev()
        .find(|variable| !variable.disabled && variable.name == name)
}

/// A value and whether it can contain tokens.
enum Found {
    Plain(String),
    Template(String),
}

/// The state of the resolution of one text.
#[derive(Default)]
struct Expansion {
    active: Vec<String>,
    count: usize,
    output: String,
}

impl Expansion {
    fn push(&mut self, text: &str) -> Result<(), CoreError> {
        if self.output.len() + text.len() > MAX_RESOLVED_TEXT_BYTES {
            return Err(self.limit(ExpansionKind::TextBytes));
        }
        self.output.push_str(text);
        Ok(())
    }

    fn limit(&self, limit: ExpansionKind) -> CoreError {
        CoreError::ExpansionLimit {
            name: self.active.first().cloned().unwrap_or_default(),
            limit,
        }
    }
}

/// True when the text has a variable name, for example `{{token}}`. A literal secret has none.
pub fn contains_token(text: &str) -> bool {
    next_token(text).is_some()
}

/// The text before the next token, the token, its name, and the rest.
fn next_token(text: &str) -> Option<(&str, &str, &str, &str)> {
    let mut from = 0;
    loop {
        let close = from + text[from..].find("}}")?;
        // The innermost braces make the token.
        if let Some(open) = text[from..close].rfind("{{") {
            let open = from + open;
            let name = text[open + 2..close].trim();
            if !name.is_empty() && !name.contains(['{', '}', '\n']) {
                let end = close + 2;
                return Some((&text[..open], &text[open..end], name, &text[end..]));
            }
        }
        from = close + 2;
    }
}

impl VariableScopes {
    /// Creates empty scopes.
    ///
    /// `permitted` lists the process variables that the caller permits. The resolver calls
    /// `lookup` only for these names.
    pub fn new(
        permitted: Vec<String>,
        lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            permitted,
            lookup: Some(Arc::new(lookup)),
            ..Self::default()
        }
    }

    /// Stores a captured value. It replaces an earlier value of the same name.
    pub fn capture(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.captured.insert(name.into(), value.into());
    }

    fn is_permitted(&self, name: &str) -> bool {
        self.permitted.iter().any(|permitted| permitted == name)
    }

    fn process_value(&self, name: &str) -> Option<String> {
        if !self.is_permitted(name) {
            return None;
        }
        self.lookup.as_ref().and_then(|lookup| lookup(name))
    }

    /// The value of a secret environment variable: the process, and then `.env`.
    fn secret_value(&self, name: &str, mode: ResolveMode) -> Result<Option<Found>, CoreError> {
        let value = self
            .process_value(name)
            .or_else(|| self.dotenv.get(name).map(str::to_owned));
        if value.is_none() && mode == ResolveMode::Strict && !self.is_permitted(name) {
            return Err(CoreError::ProcessVariableNotPermitted {
                name: name.to_owned(),
            });
        }
        Ok(value.map(Found::Plain))
    }

    fn lookup_name(&self, name: &str, mode: ResolveMode) -> Result<Option<Found>, CoreError> {
        if let Some(process) = name.strip_prefix(PROCESS_PREFIX) {
            if find(&self.environment, process).is_some_and(|variable| variable.secret) {
                return self.secret_value(process, mode);
            }
            return Ok(self
                .dotenv
                .get(process)
                .map(|value| Found::Plain(value.to_owned())));
        }
        if let Some(value) = self.captured.get(name).or_else(|| self.overrides.get(name)) {
            return Ok(Some(Found::Plain(value.clone())));
        }
        let template = |variables: &[Variable]| {
            find(variables, name)
                .and_then(|variable| variable.value.clone())
                .map(Found::Template)
        };
        let folders = self.folders.iter().map(Vec::as_slice);
        if let Some(found) = std::iter::once(self.request.as_slice())
            .chain(folders)
            .find_map(template)
        {
            return Ok(Some(found));
        }
        if let Some(variable) = find(&self.environment, name) {
            if let Some(value) = &variable.value {
                return Ok(Some(Found::Template(value.clone())));
            }
            // A secret without a value does not use the lower scopes.
            if variable.secret {
                return self.secret_value(name, mode);
            }
        }
        if let Some(value) = self.dotenv.get(name) {
            return Ok(Some(Found::Plain(value.to_owned())));
        }
        Ok(template(&self.collection))
    }

    fn expand(
        &self,
        text: &str,
        mode: ResolveMode,
        state: &mut Expansion,
    ) -> Result<(), CoreError> {
        let mut rest = text;
        while let Some((before, token, name, after)) = next_token(rest) {
            state.push(before)?;
            rest = after;
            if state.active.iter().any(|active| active == name) {
                let mut names = state.active.clone();
                names.push(name.to_owned());
                return Err(CoreError::VariableLoop { names });
            }
            match self.lookup_name(name, mode)? {
                None if mode == ResolveMode::KeepUndefined => state.push(token)?,
                None => {
                    return Err(CoreError::UndefinedVariable {
                        name: name.to_owned(),
                    });
                }
                Some(found) => {
                    state.count += 1;
                    if state.count > MAX_EXPANSIONS_PER_TEXT {
                        return Err(state.limit(ExpansionKind::Expansions));
                    }
                    match found {
                        Found::Plain(value) => state.push(&value)?,
                        Found::Template(value) => {
                            if state.active.len() >= MAX_EXPANSION_DEPTH {
                                return Err(state.limit(ExpansionKind::Depth));
                            }
                            state.active.push(name.to_owned());
                            self.expand(&value, mode, state)?;
                            state.active.pop();
                        }
                    }
                }
            }
        }
        state.push(rest)
    }

    /// Replaces each `{{name}}` token. The resolver does not examine its own output.
    pub fn resolve(&self, text: &str, mode: ResolveMode) -> Result<String, CoreError> {
        let mut state = Expansion::default();
        self.expand(text, mode, &mut state)?;
        Ok(state.output)
    }

    /// Replaces the tokens of a request.
    ///
    /// It does not change mapping keys, expressions, or disabled items. Of a list of
    /// variants, it changes the selected one.
    pub fn resolve_request(
        &self,
        request: &RequestModel,
        mode: ResolveMode,
    ) -> Result<RequestModel, CoreError> {
        let mut resolved = request.clone();
        let text = |text: &mut String| -> Result<(), CoreError> {
            *text = self.resolve(text, mode)?;
            Ok(())
        };
        for header in resolved.headers.iter_mut().filter(|h| !h.disabled) {
            text(&mut header.name)?;
            text(&mut header.value)?;
        }
        self.resolve_node(&mut resolved.payload, mode)?;
        for assertion in resolved.assertions.iter_mut().filter(|a| !a.disabled) {
            if let Some(value) = &mut assertion.value {
                text(value)?;
            }
        }
        let path = |path: &mut PathBuf| -> Result<(), CoreError> {
            if let Some(value) = Path::to_str(path) {
                *path = self.resolve(value, mode)?.into();
            }
            Ok(())
        };
        for certificate in &mut resolved.options.client_certificates {
            if let Some(passphrase) = &mut certificate.passphrase {
                text(passphrase)?;
            }
            match &mut certificate.files {
                CertificateFiles::Pem {
                    certificate,
                    private_key,
                } => {
                    path(certificate)?;
                    path(private_key)?;
                }
                CertificateFiles::Pkcs12 { file } => path(file)?,
            }
        }
        Ok(resolved)
    }

    /// Replaces the tokens of one section of a file, with the rules of `resolve_request`.
    pub fn resolve_section(&self, section: &Node, mode: ResolveMode) -> Result<Node, CoreError> {
        let mut resolved = section.clone();
        self.resolve_node(&mut resolved, mode)?;
        Ok(resolved)
    }

    fn resolve_node(&self, node: &mut Node, mode: ResolveMode) -> Result<(), CoreError> {
        let is_true = |node: &Node, key| node.get(key).and_then(Node::as_bool) == Some(true);
        match node {
            Node::Scalar(Scalar { text, quoted }) => {
                if next_token(text).is_some() {
                    *text = self.resolve(text, mode)?;
                    // The result of a token is always a string.
                    *quoted = true;
                }
            }
            Node::Sequence(items) => {
                // Variants have a title. Only the selected one is in use.
                let variants =
                    !items.is_empty() && items.iter().all(|item| item.get("title").is_some());
                let selected = crate::yaml::view::selected_variant(items);
                for (index, item) in items.iter_mut().enumerate() {
                    if !variants || index == selected {
                        self.resolve_node(item, mode)?;
                    }
                }
            }
            Node::Mapping(_) if is_true(node, "disabled") => {}
            Node::Mapping(entries) => {
                for (_, value) in entries {
                    self.resolve_node(value, mode)?;
                }
            }
        }
        Ok(())
    }

    /// The values that the redactor must mask, with the captured values until now.
    pub fn redaction_values(&self) -> RedactionValues {
        let all = || {
            self.request
                .iter()
                .chain(self.folders.iter().flatten())
                .chain(&self.environment)
                .chain(&self.collection)
        };
        let mut values = RedactionValues::default();
        for variable in all().filter(|variable| variable.secret) {
            let name = variable.name.as_str();
            if let Some(value) = &variable.value {
                values.secrets.push(value.clone());
                // A value with tokens also appears in its resolved form.
                if let Ok(resolved) = self.resolve(value, ResolveMode::KeepUndefined) {
                    values.secrets.push(resolved);
                }
            }
            let sources = [
                self.process_value(name),
                self.dotenv.get(name).map(str::to_owned),
                self.overrides.get(name).cloned(),
                self.captured.get(name).cloned(),
            ];
            values.secrets.extend(sources.into_iter().flatten());
        }
        values.secrets.retain(|value| !value.is_empty());
        values.limited = self
            .overrides
            .values()
            .chain(self.captured.values())
            .map(String::as_str)
            .chain(self.dotenv.values())
            .map(str::to_owned)
            .collect();
        values
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_innermost_token() {
        let token = |text| next_token(text).map(|(before, _, name, after)| (before, name, after));
        assert_eq!(token("a{{ b }}c"), Some(("a", "b", "c")));
        assert_eq!(token("{{a{{b}}}}"), Some(("{{a", "b", "}}")));
        assert_eq!(token("x}} {{}} {{y}}"), Some(("x}} {{}} ", "y", "")));
        assert_eq!(token(r#"{"a":{"b":1}}"#), None);
        assert_eq!(token("{{open"), None);
    }
}
