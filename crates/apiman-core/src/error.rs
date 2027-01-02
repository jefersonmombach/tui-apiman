//! Structured errors with i18n keys.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::auth::AuthError;
use crate::git::GitError;

/// Arguments of a translated message, as name and value pairs.
pub type MessageArgs = Vec<(&'static str, String)>;

/// The input limit that a file exceeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    FileSize,
    Nodes,
    TextBytes,
    Anchors,
    NestingDepth,
    DirectoryDepth,
}

impl Limit {
    fn key(self) -> &'static str {
        match self {
            Self::FileSize => "error.limit.file_size",
            Self::Nodes => "error.limit.nodes",
            Self::TextBytes => "error.limit.text_bytes",
            Self::Anchors => "error.limit.anchors",
            Self::NestingDepth => "error.limit.nesting_depth",
            Self::DirectoryDepth => "error.limit.directory_depth",
        }
    }
}

/// The limit that the expansion of a variable exceeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpansionKind {
    TextBytes,
    Expansions,
    Depth,
}

impl ExpansionKind {
    fn key(self) -> &'static str {
        match self {
            Self::TextBytes => "error.variable.limit.text_bytes",
            Self::Expansions => "error.variable.limit.expansions",
            Self::Depth => "error.variable.limit.depth",
        }
    }
}

/// A structured error of `apiman-core`.
///
/// `Display` shows only the translation key.
#[derive(Clone, PartialEq, Eq)]
pub enum CoreError {
    /// A file system operation failed.
    Io { path: PathBuf, detail: String },
    /// A file does not exist.
    NotFound { path: PathBuf },
    /// A path leaves the collection directory without permission.
    OutsideCollection { path: PathBuf },
    /// The YAML text is not valid or uses an unsupported construct.
    YamlSyntax {
        path: PathBuf,
        line: usize,
        column: usize,
    },
    /// A known field has an incorrect type or value.
    InvalidField { path: PathBuf, field: String },
    /// An input exceeds a limit.
    LimitExceeded { path: PathBuf, limit: Limit },
    /// A write would delete comments.
    CommentLoss { path: PathBuf, count: usize },
    /// The target file changed after it was loaded.
    WriteConflict { path: PathBuf },
    /// A new or renamed item would use a name that another item in the same folder has.
    NameInUse { name: String },
    /// The name has no usable file name.
    InvalidName,
    /// A write would store a secret value.
    SecretValue { path: PathBuf, name: String },
    /// The file format has no section for this protocol.
    UnsupportedProtocol { protocol: String },
    /// A custom token prefix has no collection file to go to.
    PrefixNeedsCollection,
    /// A response body has more bytes than the caller permits.
    BodyTooLarge { limit: u64 },
    /// An OAuth 2.0 configuration, token call, or sign-in failed.
    Auth(AuthError),
    /// A `.env` line is not valid. The line text is never stored.
    DotenvSyntax { path: PathBuf, line: usize },
    /// The environment does not exist.
    UnknownEnvironment { name: String },
    /// A variable of an environment has no name.
    EmptyVariableName,
    /// Two enabled variables of an environment have the same name.
    DuplicateVariable { name: String },
    /// The value of a variable has variants, so it is read-only.
    VariableHasVariants { name: String },
    /// A `.env` file cannot contain this name.
    SecretNameNotSupported { name: String },
    /// Git tracks the secret file, so a write would show a secret value to Git.
    SecretFileTracked { path: PathBuf },
    /// Git does not ignore the secret file. The path is relative to the collection root if a
    /// line in `.gitignore` can correct this. Otherwise, it is absolute.
    SecretFileNotIgnored { path: PathBuf },
    /// Git gives no status for the secret file.
    SecretFileUnchecked { path: PathBuf },
    /// An environment file contains a secret value that cannot move to the secret file.
    LiteralSecret { name: String },
    /// The secret file exists already, or a different environment uses it.
    SecretFileInUse { path: PathBuf },
    /// A variable has no value.
    UndefinedVariable { name: String },
    /// The caller did not permit a process environment variable.
    ProcessVariableNotPermitted { name: String },
    /// Variables refer to each other.
    VariableLoop { names: Vec<String> },
    /// The expansion of a variable exceeds a limit.
    ExpansionLimit { name: String, limit: ExpansionKind },
    /// A custom protocol identifier is not valid.
    InvalidProtocolKind { kind: String },
    /// A protocol executor failed.
    Protocol {
        key: &'static str,
        args: MessageArgs,
    },
    /// A Git operation failed.
    Git(GitError),
}

impl CoreError {
    /// All static translation keys. Executors supply their own keys, and the keys of `Auth` are
    /// in [`AuthError::KEYS`].
    pub const KEYS: &'static [&'static str] = &[
        "error.io",
        "error.file.not_found",
        "error.file.outside_collection",
        "error.file.name_in_use",
        "error.file.invalid_name",
        "error.yaml.syntax",
        "error.yaml.invalid_field",
        "error.limit.file_size",
        "error.limit.nodes",
        "error.limit.text_bytes",
        "error.limit.anchors",
        "error.limit.nesting_depth",
        "error.limit.directory_depth",
        "error.write.comment_loss",
        "error.write.conflict",
        "error.write.secret_value",
        "error.write.unsupported_protocol",
        "error.write.prefix_needs_collection",
        "error.response.too_large",
        "error.dotenv.syntax",
        "error.environment.unknown",
        "error.environment.empty_variable_name",
        "error.environment.duplicate_variable",
        "error.environment.variants",
        "error.environment.secret_name",
        "error.environment.secret_file_tracked",
        "error.environment.secret_file_not_ignored",
        "error.environment.secret_file_unchecked",
        "error.environment.literal_secret",
        "error.environment.secret_file_in_use",
        "error.variable.undefined",
        "error.variable.process_not_permitted",
        "error.variable.loop",
        "error.variable.limit.text_bytes",
        "error.variable.limit.expansions",
        "error.variable.limit.depth",
        "error.protocol.invalid_kind",
        "error.git.program_not_found",
        "error.git.not_a_repository",
        "error.git.timeout",
        "error.git.conflict",
        "error.git.empty_message",
        "error.git.nothing_staged",
        "error.git.detached_head",
        "error.git.no_upstream",
        "error.git.output_limit",
        "error.git.unexpected_output",
        "error.git.command_failed",
    ];

    /// Creates an error from a failed file operation.
    pub fn io(path: &Path, error: &io::Error) -> Self {
        let path = path.to_path_buf();
        if error.kind() == io::ErrorKind::NotFound {
            Self::NotFound { path }
        } else {
            Self::Io {
                path,
                detail: error.to_string(),
            }
        }
    }

    /// The translation key.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Io { .. } => "error.io",
            Self::NotFound { .. } => "error.file.not_found",
            Self::OutsideCollection { .. } => "error.file.outside_collection",
            Self::YamlSyntax { .. } => "error.yaml.syntax",
            Self::InvalidField { .. } => "error.yaml.invalid_field",
            Self::LimitExceeded { limit, .. } => limit.key(),
            Self::CommentLoss { .. } => "error.write.comment_loss",
            Self::WriteConflict { .. } => "error.write.conflict",
            Self::NameInUse { .. } => "error.file.name_in_use",
            Self::InvalidName => "error.file.invalid_name",
            Self::SecretValue { .. } => "error.write.secret_value",
            Self::UnsupportedProtocol { .. } => "error.write.unsupported_protocol",
            Self::PrefixNeedsCollection => "error.write.prefix_needs_collection",
            Self::BodyTooLarge { .. } => "error.response.too_large",
            Self::Auth(error) => error.key(),
            Self::DotenvSyntax { .. } => "error.dotenv.syntax",
            Self::UnknownEnvironment { .. } => "error.environment.unknown",
            Self::EmptyVariableName => "error.environment.empty_variable_name",
            Self::DuplicateVariable { .. } => "error.environment.duplicate_variable",
            Self::VariableHasVariants { .. } => "error.environment.variants",
            Self::SecretNameNotSupported { .. } => "error.environment.secret_name",
            Self::SecretFileTracked { .. } => "error.environment.secret_file_tracked",
            Self::SecretFileNotIgnored { .. } => "error.environment.secret_file_not_ignored",
            Self::SecretFileUnchecked { .. } => "error.environment.secret_file_unchecked",
            Self::LiteralSecret { .. } => "error.environment.literal_secret",
            Self::SecretFileInUse { .. } => "error.environment.secret_file_in_use",
            Self::UndefinedVariable { .. } => "error.variable.undefined",
            Self::ProcessVariableNotPermitted { .. } => "error.variable.process_not_permitted",
            Self::VariableLoop { .. } => "error.variable.loop",
            Self::ExpansionLimit { limit, .. } => limit.key(),
            Self::InvalidProtocolKind { .. } => "error.protocol.invalid_kind",
            Self::Protocol { key, .. } => key,
            Self::Git(error) => error.key(),
        }
    }

    /// The arguments of the translated message.
    pub fn args(&self) -> MessageArgs {
        let show = |path: &Path| path.display().to_string();
        match self {
            Self::NameInUse { name } => vec![("name", name.clone())],
            Self::InvalidName | Self::PrefixNeedsCollection | Self::EmptyVariableName => Vec::new(),
            Self::BodyTooLarge { limit } => vec![("limit", limit.to_string())],
            Self::Auth(error) => error.args(),
            Self::Io { path, detail } => vec![("path", show(path)), ("detail", detail.clone())],
            Self::NotFound { path }
            | Self::OutsideCollection { path }
            | Self::WriteConflict { path }
            | Self::SecretFileTracked { path }
            | Self::SecretFileNotIgnored { path }
            | Self::SecretFileUnchecked { path }
            | Self::SecretFileInUse { path }
            | Self::LimitExceeded { path, .. } => vec![("path", show(path))],
            Self::YamlSyntax { path, line, column } => vec![
                ("path", show(path)),
                ("line", line.to_string()),
                ("column", column.to_string()),
            ],
            Self::InvalidField { path, field } => {
                vec![("path", show(path)), ("field", field.clone())]
            }

            Self::CommentLoss { path, count } => {
                vec![("path", show(path)), ("count", count.to_string())]
            }
            Self::SecretValue { path, name } => {
                vec![("path", show(path)), ("name", name.clone())]
            }
            Self::UnsupportedProtocol { protocol } => vec![("protocol", protocol.clone())],
            Self::DotenvSyntax { path, line } => {
                vec![("path", show(path)), ("line", line.to_string())]
            }
            Self::UnknownEnvironment { name }
            | Self::DuplicateVariable { name }
            | Self::VariableHasVariants { name }
            | Self::SecretNameNotSupported { name }
            | Self::LiteralSecret { name }
            | Self::UndefinedVariable { name }
            | Self::ExpansionLimit { name, .. }
            | Self::ProcessVariableNotPermitted { name } => vec![("name", name.clone())],
            Self::VariableLoop { names } => vec![("names", names.join(", "))],

            Self::InvalidProtocolKind { kind } => vec![("kind", kind.clone())],
            Self::Protocol { args, .. } => args.clone(),
            Self::Git(error) => error.args(),
        }
    }
}

impl From<AuthError> for CoreError {
    fn from(error: AuthError) -> Self {
        Self::Auth(error)
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl fmt::Debug for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut args = self.args();
        // Executor arguments can contain request data, and provider text can contain anything.
        if matches!(
            self,
            Self::Protocol { .. } | Self::Auth(AuthError::Provider { .. })
        ) {
            for (_, value) in &mut args {
                "[REDACTED]".clone_into(value);
            }
        }
        f.debug_struct("CoreError")
            .field("key", &self.key())
            .field("args", &args)
            .finish()
    }
}

impl std::error::Error for CoreError {}

/// A warning about one file. A warning does not stop an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileWarning {
    key: &'static str,
    args: MessageArgs,
}

impl FileWarning {
    /// Creates a warning with a translation key and arguments.
    pub fn new(key: &'static str, args: MessageArgs) -> Self {
        Self { key, args }
    }

    /// A warning for a field that the official schema does not define.
    pub fn unknown_field(path: &Path, field: &str) -> Self {
        Self::new(
            "warning.unknown_field",
            vec![
                ("path", path.display().to_string()),
                ("field", field.to_owned()),
            ],
        )
    }

    /// The translation key.
    pub fn key(&self) -> &'static str {
        self.key
    }

    /// The arguments of the translated message.
    pub fn args(&self) -> &[(&'static str, String)] {
        &self.args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_shows_only_the_key() {
        let error = CoreError::UndefinedVariable {
            name: "token".into(),
        };
        assert_eq!(error.to_string(), "error.variable.undefined");
        assert!(CoreError::KEYS.contains(&error.key()));
        assert_eq!(error.args(), vec![("name", "token".to_owned())]);
    }

    #[test]
    fn each_environment_error_has_a_known_key_and_its_argument() {
        let name = || "a".to_owned();
        let path = || PathBuf::from(".env.dev");
        assert!(CoreError::KEYS.contains(&CoreError::EmptyVariableName.key()));
        assert!(CoreError::EmptyVariableName.args().is_empty());
        for (error, argument) in [
            (CoreError::DuplicateVariable { name: name() }, "name"),
            (CoreError::VariableHasVariants { name: name() }, "name"),
            (CoreError::SecretNameNotSupported { name: name() }, "name"),
            (CoreError::LiteralSecret { name: name() }, "name"),
            (CoreError::SecretFileTracked { path: path() }, "path"),
            (CoreError::SecretFileNotIgnored { path: path() }, "path"),
            (CoreError::SecretFileUnchecked { path: path() }, "path"),
            (CoreError::SecretFileInUse { path: path() }, "path"),
        ] {
            assert!(CoreError::KEYS.contains(&error.key()), "{error:?}");
            assert_eq!(error.args()[0].0, argument);
        }
    }

    #[test]
    fn debug_hides_executor_arguments() {
        let error = CoreError::Protocol {
            key: "error.http.failed",
            args: vec![("url", "http://user:pw@host".to_owned())],
        };
        assert!(!format!("{error:?}").contains("pw@host"));
    }

    #[test]
    fn missing_file_maps_to_not_found() {
        let source = io::Error::from(io::ErrorKind::NotFound);
        let error = CoreError::io(Path::new("a.yml"), &source);
        assert_eq!(error.key(), "error.file.not_found");
    }

    #[test]
    fn unknown_field_warning_has_path_and_field() {
        let warning = FileWarning::unknown_field(Path::new("a.yml"), "http.extra");
        assert_eq!(warning.key(), "warning.unknown_field");
        assert_eq!(warning.args()[1], ("field", "http.extra".to_owned()));
    }
}
