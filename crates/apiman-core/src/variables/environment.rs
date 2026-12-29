//! Variables and environments.

use std::fmt;
use std::path::PathBuf;

use crate::request::ClientCertificate;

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
}
