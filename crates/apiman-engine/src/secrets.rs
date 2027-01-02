//! All secret values that one operation knows.

use std::collections::BTreeSet;

use apiman_core::redact::Redactor;
use apiman_core::variables::VariableScopes;

use crate::oauth2::TokenStore;
use crate::options::RunOptions;
use crate::session::RunSession;

/// The values that the redactor masks. The values of the token store are always a part of them.
#[derive(Default)]
pub(crate) struct Secrets {
    pub(crate) headers: Vec<String>,
    pub(crate) secrets: BTreeSet<String>,
    pub(crate) limited: BTreeSet<String>,
    pub(crate) tokens: TokenStore,
}

impl Secrets {
    pub(crate) fn new(options: &RunOptions, tokens: TokenStore) -> Self {
        Self {
            headers: options.sensitive_headers.clone(),
            tokens,
            ..Self::default()
        }
    }

    /// The secrets that a session already knows.
    pub(crate) fn of_session(options: &RunOptions, session: &RunSession) -> Self {
        Self {
            secrets: session.secrets.clone(),
            limited: session.limited.clone(),
            ..Self::new(options, session.tokens.clone())
        }
    }

    pub(crate) fn add(&mut self, scopes: &VariableScopes) {
        let values = scopes.redaction_values();
        self.secrets.extend(values.secrets);
        self.limited.extend(values.limited);
    }

    pub(crate) fn redactor(&self) -> Redactor {
        let tokens = self.tokens.secrets();
        Redactor::new(
            &self.headers,
            self.secrets.iter().chain(&tokens),
            &self.limited,
        )
    }

    /// A mask for the secrets only. It shows the other values, for example a client identifier
    /// of a `.env` file (FR-047).
    pub(crate) fn secret_mask(&self) -> Redactor {
        let tokens = self.tokens.secrets();
        Redactor::new([""; 0], self.secrets.iter().chain(&tokens), [""; 0])
    }
}
