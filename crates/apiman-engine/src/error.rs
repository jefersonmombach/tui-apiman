//! Engine errors.

use std::fmt;

use apiman_core::auth::AuthError;
use apiman_core::error::{CoreError, MessageArgs};

/// A structured error of `apiman-engine`. `Display` shows only the translation key.
#[derive(Clone, PartialEq, Eq)]
pub enum EngineError {
    Core(CoreError),
    UnregisteredProtocol {
        protocol: String,
    },
    DuplicateProtocol {
        protocol: String,
    },
    UnknownTarget {
        target: String,
    },
    Timeout {
        timeout_ms: u64,
    },
    AssertionFailed {
        expression: String,
        operator: String,
    },
    UnknownOperator {
        operator: String,
    },
    InvalidExpression {
        expression: String,
    },
    InvalidPattern {
        pattern: String,
    },
    ValueNotFound {
        expression: String,
    },
    BodyNotJson {
        expression: String,
    },
    BodyExceedsRamLimit {
        expression: String,
    },
    /// The draft is not a request, or the run target is not the request of the draft.
    InvalidDraft,
}

impl EngineError {
    /// All static translation keys of the engine. `Core` uses the keys of `CoreError`.
    pub const KEYS: &'static [&'static str] = &[
        "error.engine.unregistered_protocol",
        "error.engine.duplicate_protocol",
        "error.engine.unknown_target",
        "error.engine.timeout",
        "error.assertion.failed",
        "error.assertion.unknown_operator",
        "error.expression.invalid",
        "error.assertion.invalid_pattern",
        "error.expression.not_found",
        "error.expression.body_not_json",
        "error.expression.body_exceeds_ram_limit",
        "error.engine.invalid_draft",
    ];

    /// The translation key.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Core(error) => error.key(),
            Self::UnregisteredProtocol { .. } => "error.engine.unregistered_protocol",
            Self::DuplicateProtocol { .. } => "error.engine.duplicate_protocol",
            Self::UnknownTarget { .. } => "error.engine.unknown_target",
            Self::InvalidDraft => "error.engine.invalid_draft",
            Self::Timeout { .. } => "error.engine.timeout",
            Self::AssertionFailed { .. } => "error.assertion.failed",
            Self::UnknownOperator { .. } => "error.assertion.unknown_operator",
            Self::InvalidExpression { .. } => "error.expression.invalid",
            Self::InvalidPattern { .. } => "error.assertion.invalid_pattern",
            Self::ValueNotFound { .. } => "error.expression.not_found",
            Self::BodyNotJson { .. } => "error.expression.body_not_json",
            Self::BodyExceedsRamLimit { .. } => "error.expression.body_exceeds_ram_limit",
        }
    }

    /// The arguments of the translated message.
    pub fn args(&self) -> MessageArgs {
        match self {
            Self::Core(error) => error.args(),
            Self::UnregisteredProtocol { protocol } | Self::DuplicateProtocol { protocol } => {
                vec![("protocol", protocol.clone())]
            }
            Self::UnknownTarget { target } => vec![("target", target.clone())],
            Self::Timeout { timeout_ms } => vec![("timeout_ms", timeout_ms.to_string())],
            Self::AssertionFailed {
                expression,
                operator,
            } => vec![
                ("expression", expression.clone()),
                ("operator", operator.clone()),
            ],
            Self::UnknownOperator { operator } => vec![("operator", operator.clone())],
            Self::InvalidPattern { pattern } => vec![("pattern", pattern.clone())],
            Self::InvalidExpression { expression }
            | Self::ValueNotFound { expression }
            | Self::BodyNotJson { expression }
            | Self::BodyExceedsRamLimit { expression } => {
                vec![("expression", expression.clone())]
            }
            Self::InvalidDraft => Vec::new(),
        }
    }
}

impl From<CoreError> for EngineError {
    fn from(error: CoreError) -> Self {
        Self::Core(error)
    }
}

impl From<AuthError> for EngineError {
    fn from(error: AuthError) -> Self {
        Self::Core(error.into())
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl fmt::Debug for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Argument values can contain resolved variables, so only their names appear.
        let names: Vec<&str> = self.args().iter().map(|(name, _)| *name).collect();
        f.debug_struct("EngineError")
            .field("key", &self.key())
            .field("args", &names)
            .finish()
    }
}

impl std::error::Error for EngineError {}

#[cfg(test)]
mod tests {
    use apiman_core::i18n::I18nCatalog;

    use super::*;

    #[test]
    fn the_english_catalog_has_each_engine_key() {
        let catalog = I18nCatalog::english();
        for key in EngineError::KEYS {
            assert_ne!(catalog.get(key), *key, "{key}");
        }
        for key in ["report.step.cancelled", "report.step.skipped"] {
            assert_ne!(catalog.get(key), key, "{key}");
        }
    }

    #[test]
    fn display_shows_the_key() {
        let error = EngineError::Timeout { timeout_ms: 5 };
        assert_eq!(error.to_string(), "error.engine.timeout");
        assert!(EngineError::KEYS.contains(&error.key()));
    }

    #[test]
    fn core_errors_keep_their_key() {
        let error = EngineError::from(CoreError::UndefinedVariable { name: "a".into() });
        assert_eq!(error.key(), "error.variable.undefined");
    }

    #[test]
    fn debug_hides_argument_values() {
        let error = EngineError::InvalidPattern {
            pattern: "s3cret".into(),
        };
        assert!(!format!("{error:?}").contains("s3cret"));
    }
}
