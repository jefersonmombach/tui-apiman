//! The Git actions of the panel (R15, FR-035 to FR-041, FR-085). Each action runs on the blocking
//! pool with its own cancel. After the action, the status is read again, so the panel shows the
//! state of the repository and not a guess.

use std::path::PathBuf;

use apiman_core::error::CoreError;
use apiman_core::git::{GitCancel, GitClient, GitStatus};
use apiman_engine::report::Message;
use tokio::sync::mpsc::UnboundedSender;

use crate::app::{Action, Slot, TaskEvent, TaskKind};

/// One action of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitOp {
    /// Reads the status only.
    Refresh,
    /// The diff of one file. `untracked` selects the diff of a file that Git does not know.
    Diff {
        path: PathBuf,
        untracked: bool,
    },
    Stage(Vec<PathBuf>),
    Unstage(Vec<PathBuf>),
    /// Commits with this message.
    Commit(String),
    Push,
    Pull,
}

impl GitOp {
    /// The name of the command, for the log and the messages.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Refresh => "status",
            Self::Diff { .. } => "diff",
            Self::Stage(_) => "add",
            Self::Unstage(_) => "reset",
            Self::Commit(_) => "commit",
            Self::Push => "push",
            Self::Pull => "pull",
        }
    }
}

/// One action, with the directory of the collection and its cancel.
pub struct GitJob {
    pub generation: u64,
    pub root: PathBuf,
    pub op: GitOp,
    pub cancel: GitCancel,
}

/// The result of an action, with the status after it.
#[derive(Clone, Debug)]
pub struct GitOutcome {
    pub op: GitOp,
    /// The status, or the reason that it could not be read.
    pub status: Result<GitStatus, Message>,
    /// The text of a diff.
    pub diff: Option<String>,
    /// The error of the action. `None` when it succeeded.
    pub error: Option<Message>,
    /// The time of the action and of the status read, in milliseconds.
    pub duration_ms: u64,
}

impl GitOutcome {
    /// True when the commit was made, so the message can be cleared.
    pub fn committed(&self) -> bool {
        matches!(self.op, GitOp::Commit(_)) && self.error.is_none()
    }

    /// True when a pull succeeded, so the collection must be read again (FR-066).
    pub fn pulled(&self) -> bool {
        matches!(self.op, GitOp::Pull) && self.error.is_none()
    }
}

/// The message of a Git or core error.
pub fn message_of(error: &CoreError) -> Message {
    Message::new(error.key(), error.args().to_vec())
}

/// Runs one action on the blocking pool. Its answer is an `Action::Task`.
pub fn spawn(jobs: &UnboundedSender<Action>, slot: Slot<GitJob>) {
    let Some(job) = slot.take() else {
        return;
    };
    let generation = job.generation;
    let answers = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let outcome = run(job);
        let _ = answers.send(Action::Task {
            kind: TaskKind::Git,
            generation,
            event: TaskEvent::GitFinished(Box::new(outcome)),
        });
    });
}

/// Runs the action and reads the status again. A missing repository or a missing `git` program
/// gives the status error, and the panel shows it.
pub fn run(job: GitJob) -> GitOutcome {
    let started = std::time::Instant::now();
    let client = GitClient::new(job.root.clone()).with_cancel(job.cancel.clone());
    let mut diff = None;
    let action: Result<(), CoreError> = match &job.op {
        GitOp::Refresh => Ok(()),
        GitOp::Diff { path, untracked } => {
            let text = if *untracked {
                client.diff_untracked(path)
            } else {
                client.diff(std::slice::from_ref(path))
            };
            text.map(|text| diff = Some(text))
        }
        GitOp::Stage(paths) => client.add(paths),
        GitOp::Unstage(paths) => client.unstage(paths),
        GitOp::Commit(message) => client.commit(message),
        GitOp::Push => client.push(),
        GitOp::Pull => client.pull(),
    };
    let status = client.status();
    let status = match status {
        Ok(status) => Ok(status),
        Err(error) => Err(message_of(&error)),
    };
    let error = match action {
        Ok(()) => None,
        Err(error) => Some(message_of(&error)),
    };
    // A request that is cancelled says so, instead of the raw process message.
    let error = match (&job.op, error) {
        (_, Some(message)) if job.cancel.is_cancelled() && message.key != "error.git.cancelled" => {
            Some(Message::new(
                "error.git.cancelled",
                vec![("command", job.op.name().to_owned())],
            ))
        }
        (_, error) => error,
    };
    GitOutcome {
        op: job.op,
        status,
        diff,
        error,
        duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }
}
