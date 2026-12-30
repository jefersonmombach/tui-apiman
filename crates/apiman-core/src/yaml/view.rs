//! Typed reads of the node tree. An incorrect type gives `CoreError::InvalidField`.
//!
//! A missing key and a null value are equal.

use std::path::{Path, PathBuf};

use super::Node;
use crate::error::CoreError;
use crate::request::{CertificateFiles, ClientCertificate, Header};
use crate::variables::environment::Variable;

/// A node with its file and field path.
#[derive(Clone)]
pub(crate) struct View<'a> {
    pub(crate) node: &'a Node,
    path: &'a Path,
    field: String,
}

impl<'a> View<'a> {
    pub(crate) fn root(node: &'a Node, path: &'a Path) -> Self {
        Self {
            node,
            path,
            field: String::new(),
        }
    }

    pub(crate) fn invalid(&self) -> CoreError {
        CoreError::InvalidField {
            path: self.path.to_path_buf(),
            field: self.field.clone(),
        }
    }

    fn child(&self, node: &'a Node, name: &str) -> Self {
        let field = if self.field.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{name}", self.field)
        };
        Self {
            node,
            path: self.path,
            field,
        }
    }

    /// The value of a key. The node must be a mapping or null.
    pub(crate) fn get(&self, key: &str) -> Result<Option<Self>, CoreError> {
        if self.node.is_null() {
            return Ok(None);
        }
        if self.node.as_mapping().is_none() {
            return Err(self.invalid());
        }
        Ok(self
            .node
            .get(key)
            .filter(|node| !node.is_null())
            .map(|node| self.child(node, key)))
    }

    /// The items of the list at a key. A missing key gives no items.
    pub(crate) fn list(&self, key: &str) -> Result<Vec<Self>, CoreError> {
        let Some(list) = self.get(key)? else {
            return Ok(Vec::new());
        };
        let items = list.node.as_sequence().ok_or_else(|| list.invalid())?;
        Ok(items
            .iter()
            .enumerate()
            .map(|(index, node)| Self {
                node,
                path: list.path,
                field: format!("{}[{index}]", list.field),
            })
            .collect())
    }

    pub(crate) fn text(&self) -> Result<String, CoreError> {
        let text = self.node.as_str().ok_or_else(|| self.invalid())?;
        Ok(text.to_owned())
    }

    pub(crate) fn optional_text(&self, key: &str) -> Result<Option<String>, CoreError> {
        self.get(key)?.map(|value| value.text()).transpose()
    }

    pub(crate) fn required_text(&self, key: &str) -> Result<String, CoreError> {
        // A null value of a required field is an empty text.
        match self.node.get(key) {
            Some(node) if node.is_null() => Ok(String::new()),
            Some(node) => self.child(node, key).text(),
            None => Err(self.child(self.node, key).invalid()),
        }
    }

    /// A boolean field. A missing field is false.
    pub(crate) fn flag(&self, key: &str) -> Result<bool, CoreError> {
        match self.get(key)? {
            Some(value) => value.node.as_bool().ok_or_else(|| value.invalid()),
            None => Ok(false),
        }
    }

    pub(crate) fn headers(&self, key: &str) -> Result<Vec<Header>, CoreError> {
        self.list(key)?.iter().map(View::header).collect()
    }

    pub(crate) fn header(&self) -> Result<Header, CoreError> {
        Ok(Header {
            name: self.required_text("name")?,
            value: self.required_text("value")?,
            disabled: self.flag("disabled")?,
        })
    }

    pub(crate) fn variables(&self, key: &str) -> Result<Vec<Variable>, CoreError> {
        self.list(key)?.iter().map(View::variable).collect()
    }

    /// One variable. A value with variants gives the selected variant, or the first one.
    pub(crate) fn variable(&self) -> Result<Variable, CoreError> {
        let value = match self.get("value")? {
            None => None,
            Some(value) => value.variable_value()?,
        };
        Ok(Variable {
            name: self.required_text("name")?,
            value,
            secret: self.flag("secret")?,
            disabled: self.flag("disabled")?,
        })
    }

    fn variable_value(&self) -> Result<Option<String>, CoreError> {
        match self.node {
            Node::Scalar(_) => self.text().map(Some),
            Node::Mapping(_) => self.required_text("data").map(Some),
            Node::Sequence(items) => {
                let selected = selected_variant(items);
                let Some(node) = items.get(selected) else {
                    return Ok(None);
                };
                let variant = self.child(node, &selected.to_string());
                match variant.get("value")? {
                    // A variant cannot contain more variants.
                    Some(value) if value.node.as_sequence().is_none() => value.variable_value(),
                    Some(value) => Err(value.invalid()),
                    None => Ok(None),
                }
            }
        }
    }

    /// The client certificates that are not disabled.
    pub(crate) fn certificates(&self, key: &str) -> Result<Vec<ClientCertificate>, CoreError> {
        let mut certificates = Vec::new();
        for item in self.list(key)? {
            if item.flag("disabled")? {
                continue;
            }
            let file = |key| item.required_text(key).map(PathBuf::from);
            let files = match item.required_text("type")?.as_str() {
                "pem" => CertificateFiles::Pem {
                    certificate: file("certificateFilePath")?,
                    private_key: file("privateKeyFilePath")?,
                },
                "pkcs12" => CertificateFiles::Pkcs12 {
                    file: file("pkcs12FilePath")?,
                },
                _ => return Err(item.child(item.node, "type").invalid()),
            };
            certificates.push(ClientCertificate {
                domain: item.required_text("domain")?,
                passphrase: item.optional_text("passphrase")?,
                files,
            });
        }
        Ok(certificates)
    }
}

/// The index of the selected variant. Without a selection, it is the first one.
pub(crate) fn selected_variant(items: &[Node]) -> usize {
    items
        .iter()
        .position(|item| item.get("selected").and_then(Node::as_bool) == Some(true))
        .unwrap_or(0)
}
