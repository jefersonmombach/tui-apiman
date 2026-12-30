//! Variables and environments.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, FileWarning};
use crate::request::ClientCertificate;
use crate::yaml::Node;
use crate::yaml::schema::{self, FileKind};
use crate::yaml::view::View;

/// A named value. A secret variable has no value in its file.
#[derive(Clone, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: Option<String>,
    pub secret: bool,
    pub disabled: bool,
}

impl fmt::Debug for Variable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Variable")
            .field("name", &self.name)
            .field("value", &self.value.as_ref().map(|_| "[REDACTED]"))
            .field("secret", &self.secret)
            .field("disabled", &self.disabled)
            .finish()
    }
}

/// A named set of variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    pub name: String,
    pub variables: Vec<Variable>,
    /// The `.env` file that this environment selects.
    pub dotenv_path: Option<PathBuf>,
    pub client_certificates: Vec<ClientCertificate>,
}

impl Environment {
    /// Reads the tree of an environment file. The file name is the default name.
    ///
    /// The warnings list unknown fields and the options that have no effect.
    pub fn from_node(node: &Node, path: &Path) -> Result<(Self, Vec<FileWarning>), CoreError> {
        let view = View::root(node, path);
        let name = match view.optional_text("name")? {
            Some(name) => name,
            None => path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let environment = Self {
            name,
            variables: view.variables("variables")?,
            dotenv_path: view.optional_text("dotEnvFilePath")?.map(PathBuf::from),
            client_certificates: view.certificates("clientCertificates")?,
        };
        let mut warnings = schema::unknown_fields(node, FileKind::Environment, path);
        for option in ["extends", "externalSecrets"] {
            if view.get(option)?.is_some() {
                warnings.push(FileWarning::new(
                    "warning.environment_option_unsupported",
                    vec![
                        ("option", option.to_owned()),
                        ("path", path.display().to_string()),
                    ],
                ));
            }
        }
        Ok((environment, warnings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_values() {
        let variable = Variable {
            name: "token".into(),
            value: Some("hunter2".into()),
            secret: true,
            disabled: false,
        };
        assert!(!format!("{variable:?}").contains("hunter2"));
    }

    fn read(text: &str) -> Result<(Environment, Vec<FileWarning>), CoreError> {
        let path = Path::new("environments/dev.yml");
        Environment::from_node(&crate::yaml::parse::parse(text, path)?.node, path)
    }

    #[test]
    fn reads_variants_secrets_and_certificates() {
        let (environment, warnings) = read(concat!(
            "variables:\n",
            "  - {name: a, value: [{title: x, value: 1}, {title: y, selected: true, value: 2}]}\n",
            "  - {name: b, value: [{title: x, value: {type: number, data: '3'}}]}\n",
            "  - {secret: true, name: c}\n",
            "clientCertificates:\n",
            "  - {domain: h, type: pkcs12, pkcs12FilePath: c.p12}\n",
            "  - {domain: i, type: pkcs12, pkcs12FilePath: d.p12, disabled: true}\n",
            "dotEnvFilePath: .env.dev\n",
        ))
        .unwrap();
        assert_eq!(environment.name, "dev");
        let values: Vec<_> = environment
            .variables
            .iter()
            .map(|variable| variable.value.as_deref())
            .collect();
        assert_eq!(values, [Some("2"), Some("3"), None]);
        assert!(environment.variables[2].secret);
        assert_eq!(environment.client_certificates.len(), 1);
        assert_eq!(environment.dotenv_path, Some(".env.dev".into()));
        assert!(warnings.is_empty());
    }

    #[test]
    fn warns_for_unsupported_options() {
        let (_, warnings) = read("extends: base\nexternalSecrets: {type: one-password}\n").unwrap();
        let keys: Vec<_> = warnings.iter().map(FileWarning::key).collect();
        assert_eq!(keys, ["warning.environment_option_unsupported"; 2]);
    }

    #[test]
    fn reports_the_invalid_field() {
        let error = read("variables: [{name: a, disabled: 3}]\n").unwrap_err();
        assert_eq!(
            error.args()[1],
            ("field", "variables[0].disabled".to_owned())
        );
    }
}
