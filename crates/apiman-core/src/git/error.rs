//! The errors of the Git wrapper, and the masks of the Git text that an error can show.

use std::path::PathBuf;

use crate::error::MessageArgs;
use crate::sanitize::sanitize_multiline;

/// The most characters of Git text that an error keeps.
const DETAIL_CHARS: usize = 4096;

/// The text that replaces a secret.
const MASK: &str = "***";

/// A failure of a Git operation. Each variant has a translation key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitError {
    /// The `git` program does not exist or is not on the `PATH`.
    ProgramNotFound,
    /// The target directory is not inside a repository.
    NotARepository { path: PathBuf },
    /// A subprocess did not end in time.
    Timeout {
        command: &'static str,
        timeout_ms: u64,
    },
    /// The user cancelled the command. The process group was stopped, so no lock file stays.
    Cancelled { command: &'static str },
    /// Files of the repository have merge conflicts.
    Conflict { count: usize },
    /// The commit message is empty after trimming.
    EmptyMessage,
    /// No change is staged, and no merge is active.
    NothingStaged,
    /// The repository has no branch.
    DetachedHead,
    /// The branch has no remote branch to push to or pull from.
    NoUpstream { branch: String },
    /// A stream of a subprocess is above the output limit.
    OutputLimit { command: &'static str, limit: u64 },
    /// The output of a subprocess has no known form.
    UnexpectedOutput { command: &'static str },
    /// The subprocess ended with an error. `code` is `None` when no exit code exists.
    CommandFailed {
        command: &'static str,
        code: Option<i32>,
        detail: String,
    },
}

impl GitError {
    /// The translation key.
    pub fn key(&self) -> &'static str {
        match self {
            Self::ProgramNotFound => "error.git.program_not_found",
            Self::NotARepository { .. } => "error.git.not_a_repository",
            Self::Timeout { .. } => "error.git.timeout",
            Self::Cancelled { .. } => "error.git.cancelled",
            Self::Conflict { .. } => "error.git.conflict",
            Self::EmptyMessage => "error.git.empty_message",
            Self::NothingStaged => "error.git.nothing_staged",
            Self::DetachedHead => "error.git.detached_head",
            Self::NoUpstream { .. } => "error.git.no_upstream",
            Self::OutputLimit { .. } => "error.git.output_limit",
            Self::UnexpectedOutput { .. } => "error.git.unexpected_output",
            Self::CommandFailed { .. } => "error.git.command_failed",
        }
    }

    /// The arguments of the translated message.
    pub fn args(&self) -> MessageArgs {
        match self {
            Self::ProgramNotFound
            | Self::EmptyMessage
            | Self::NothingStaged
            | Self::DetachedHead => Vec::new(),
            Self::NotARepository { path } => vec![("path", path.display().to_string())],
            Self::Timeout {
                command,
                timeout_ms,
            } => vec![
                ("command", (*command).to_owned()),
                ("timeout_ms", timeout_ms.to_string()),
            ],
            Self::Cancelled { command } => vec![("command", (*command).to_owned())],
            Self::Conflict { count } => vec![("count", count.to_string())],
            Self::NoUpstream { branch } => vec![("branch", branch.clone())],
            Self::OutputLimit { command, limit } => vec![
                ("command", (*command).to_owned()),
                ("limit", limit.to_string()),
            ],
            Self::UnexpectedOutput { command } => vec![("command", (*command).to_owned())],
            Self::CommandFailed {
                command,
                code,
                detail,
            } => vec![
                ("command", (*command).to_owned()),
                (
                    "code",
                    code.map_or_else(|| "none".to_owned(), |code| code.to_string()),
                ),
                ("detail", detail.clone()),
            ],
        }
    }
}

/// Makes Git text safe for an error. The masks run on the full text, and the escape step runs
/// before the text is shortened. So no part of a secret remains (FR-023, FR-113).
pub fn detail(text: &str) -> String {
    let escaped = sanitize_multiline(&mask(text)).into_owned();
    let count = escaped.chars().count();
    if count <= DETAIL_CHARS {
        escaped
    } else {
        escaped.chars().skip(count - DETAIL_CHARS).collect()
    }
}

/// Masks the secrets of the text. Each token is one run of non-space characters.
fn mask(text: &str) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|piece| {
            let body = piece.trim_end();
            let tail = &piece[body.len()..];
            format!("{}{tail}", mask_token(body))
        })
        .collect()
}

/// Masks one token. A URL loses its user information and its query. The form `user@host:path`
/// loses its user name.
fn mask_token(token: &str) -> String {
    if let Some(scheme_end) = token.find("://") {
        let (head, rest) = token.split_at(scheme_end + 3);
        // A `?` before the last `@` is ambiguous. It can be a password character or the start of
        // a query. The rest of the URL is masked then, so that no user information stays.
        let ambiguous = matches!(
            (rest.find('?'), rest.rfind('@')),
            (Some(question), Some(at)) if question < at
        );
        if ambiguous {
            return format!("{head}{MASK}");
        }
        // The last `@` ends the user information, even when the password contains `@` or `/`.
        let tail = match rest.rfind('@') {
            Some(at) => format!("{MASK}{}", &rest[at..]),
            None => rest.to_owned(),
        };
        // The first `?` after the user information starts the query, and the query is masked.
        let tail = match tail.find('?') {
            Some(question) => format!("{}?{MASK}", &tail[..question]),
            None => tail,
        };
        return format!("{head}{tail}");
    }
    match token.rfind('@') {
        Some(at) if token[at + 1..].contains(':') => format!("{MASK}{}", &token[at..]),
        _ => token.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_password_with_a_slash_and_an_at_sign_is_masked() {
        let text = "fatal: unable to access 'https://user:p/w@ss@host.test/repo.git/': failed";
        let masked = detail(text);
        assert!(!masked.contains("p/w"), "{masked}");
        assert!(!masked.contains("user:"), "{masked}");
        assert!(masked.contains("host.test/repo.git/"), "{masked}");
    }

    #[test]
    fn a_query_text_is_masked() {
        let masked = detail("error: https://host.test/path?token=abc123 denied");
        assert!(!masked.contains("abc123"), "{masked}");
        assert!(masked.contains("https://host.test/path?***"), "{masked}");
    }

    #[test]
    fn the_scp_form_masks_the_user_name() {
        let masked = detail("ssh: Could not resolve secretuser@host.test:repo.git");
        assert!(!masked.contains("secretuser"), "{masked}");
        assert!(masked.contains("***@host.test:repo.git"), "{masked}");
    }

    #[test]
    fn a_question_mark_in_a_password_hides_the_user_name_and_the_password() {
        let masked = detail("fatal: https://user:pa?ss@host.test/repo.git denied");
        assert!(!masked.contains("user"), "{masked}");
        assert!(!masked.contains("pa?ss"), "{masked}");
        assert!(!masked.contains("ss@"), "{masked}");
    }

    #[test]
    fn a_question_mark_in_a_password_with_a_query_hides_the_user_name() {
        let masked = detail("https://user:pa?ss@host.test/repo.git?token=abc");
        assert!(!masked.contains("user"), "{masked}");
        assert!(!masked.contains("abc"), "{masked}");
    }

    #[test]
    fn control_characters_are_escaped_but_newlines_stay() {
        let masked = detail("\u{1b}[31mred\nnext\u{7}");
        assert_eq!(masked, "\\u{1b}[31mred\nnext\\u{7}");
    }

    #[test]
    fn long_text_keeps_the_end() {
        let text = format!("{}END", "a".repeat(5000));
        let masked = detail(&text);
        assert_eq!(masked.chars().count(), DETAIL_CHARS);
        assert!(masked.ends_with("END"));
    }

    #[test]
    fn every_key_has_its_arguments() {
        let error = GitError::CommandFailed {
            command: "push",
            code: None,
            detail: "text".into(),
        };
        assert_eq!(error.key(), "error.git.command_failed");
        assert_eq!(error.args()[1], ("code", "none".to_owned()));
    }
}
