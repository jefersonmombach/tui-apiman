//! Starts `git`, waits with a timeout, and reads both output streams.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use super::error::GitError;
use crate::error::CoreError;

/// Variables that select a repository or a pattern mode. The client removes them (R3).
const REMOVED: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_GRAFT_FILE",
    "GIT_REPLACE_REF_BASE",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

/// Variables that the client sets for every command (R3). A prompt or an editor would wait for
/// a user who is not there.
const SET: &[(&str, &str)] = &[
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_EDITOR", ":"),
    ("GIT_SEQUENCE_EDITOR", ":"),
];

/// The time that a process gets after `SIGTERM` before the group receives `SIGKILL`.
#[cfg(unix)]
const KILL_AFTER: Duration = Duration::from_secs(2);

/// The time that the streams can stay open after `git` has ended (R1). A background process of
/// the user can keep a stream open.
const STREAM_GRACE: Duration = Duration::from_secs(1);

/// The delay between two checks of the process state.
const POLL: Duration = Duration::from_millis(5);

/// One subprocess to run.
pub struct Spawn<'a> {
    /// The name of the Git command, for example `push`.
    pub command: &'static str,
    /// The directory of the process.
    pub cwd: &'a Path,
    /// The arguments after `git`.
    pub args: Vec<OsString>,
    /// Extra variables for this command only.
    pub env: &'a [(&'static str, &'static str)],
    /// The time limit of the process.
    pub timeout: Duration,
    /// The bytes that each output stream can keep.
    pub output_limit: u64,
    /// A cancel that stops the process with the same steps as the timeout (FR-085).
    pub cancel: Option<&'a super::GitCancel>,
}

/// The result of a process that ended in time.
pub struct Finished {
    /// The exit code, or `None` when a signal ended the process.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Runs `git` and returns its result. A timeout stops the process group. An output above the
/// limit gives an error after `git` has ended, because a forced stop could damage a pull (FR-110).
pub fn run(spawn: Spawn<'_>) -> Result<Finished, CoreError> {
    let command_name = spawn.command;
    if !spawn.cwd.is_dir() {
        return Err(CoreError::NotFound {
            path: spawn.cwd.to_path_buf(),
        });
    }
    let mut command = Command::new("git");
    command
        .args(&spawn.args)
        .current_dir(spawn.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in REMOVED {
        command.env_remove(name);
    }
    for (name, value) in SET.iter().chain(spawn.env) {
        command.env(name, value);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // The group lets the timeout stop `ssh` and other children too (FR-108).
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            CoreError::Git(GitError::ProgramNotFound)
        } else {
            CoreError::Git(GitError::CommandFailed {
                command: command_name,
                code: None,
                detail: error.to_string(),
            })
        }
    })?;
    let stdout = read_stream(child.stdout.take(), spawn.output_limit);
    let stderr = read_stream(child.stderr.take(), spawn.output_limit);

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                return Err(CoreError::Git(GitError::CommandFailed {
                    command: command_name,
                    code: None,
                    detail: error.to_string(),
                }));
            }
        }
        if spawn.cancel.is_some_and(super::GitCancel::is_cancelled) {
            stop(&mut child);
            return Err(CoreError::Git(GitError::Cancelled {
                command: command_name,
            }));
        }
        if started.elapsed() >= spawn.timeout {
            stop(&mut child);
            return Err(CoreError::Git(GitError::Timeout {
                command: command_name,
                timeout_ms: u64::try_from(spawn.timeout.as_millis()).unwrap_or(u64::MAX),
            }));
        }
        thread::sleep(POLL);
    };

    let deadline = Instant::now() + STREAM_GRACE;
    let (stdout, stdout_exceeded) = receive(command_name, &stdout, deadline)?;
    let (stderr, stderr_exceeded) = receive(command_name, &stderr, deadline)?;
    if stdout_exceeded || stderr_exceeded {
        return Err(CoreError::Git(GitError::OutputLimit {
            command: command_name,
            limit: spawn.output_limit,
        }));
    }
    Ok(Finished {
        code: status.code(),
        stdout,
        stderr,
    })
}

/// Reads a stream to its end in a thread. The thread keeps the bytes up to `limit`, and it
/// discards the rest, so that `git` never blocks on a full pipe. The result has the bytes and
/// a flag for an output above the limit.
fn read_stream<R: Read + Send + 'static>(
    stream: Option<R>,
    limit: u64,
) -> Receiver<(Vec<u8>, bool)> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut exceeded = false;
        if let Some(mut stream) = stream {
            let mut chunk = [0_u8; 8192];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(count) => {
                        let room = usize::try_from(limit.saturating_sub(bytes.len() as u64))
                            .unwrap_or(usize::MAX);
                        if count > room {
                            exceeded = true;
                        }
                        bytes.extend_from_slice(&chunk[..count.min(room)]);
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }
        // The receiver can be gone after a timeout. Then the bytes are not needed.
        let _ = sender.send((bytes, exceeded));
    });
    receiver
}

/// Waits for a stream until the deadline. A stream that is still open is an error. An empty
/// result would look like a successful command with no output, for example an empty diff.
fn receive(
    command: &'static str,
    stream: &Receiver<(Vec<u8>, bool)>,
    deadline: Instant,
) -> Result<(Vec<u8>, bool), CoreError> {
    stream
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| {
            CoreError::Git(GitError::CommandFailed {
                command,
                code: None,
                detail: "an output stream stayed open after the command ended".to_owned(),
            })
        })
}

/// Stops the process and its group after a timeout.
///
/// On Unix, `SIGTERM` comes first, then `SIGCONT`. A suspended process does not react to
/// `SIGTERM` before `SIGCONT` (R2). After 2 seconds, `SIGKILL` stops what is left. On Windows,
/// `taskkill` stops the tree.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        use rustix::process::{Pid, Signal, kill_process_group};
        let group = Pid::from_child(child);
        let _ = kill_process_group(group, Signal::TERM);
        let _ = kill_process_group(group, Signal::CONT);
        let deadline = Instant::now() + KILL_AFTER;
        while Instant::now() < deadline {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            thread::sleep(POLL);
        }
        // Stops the children too, even after the leader has ended.
        let _ = kill_process_group(group, Signal::KILL);
    }
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let taskkill = Path::new(&root).join("System32").join("taskkill.exe");
        let _ = Command::new(taskkill)
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
    }
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_that_stays_open_is_an_error_not_an_empty_output() {
        // The sender stays alive, so the stream never ends.
        let (_sender, receiver) = mpsc::channel::<(Vec<u8>, bool)>();
        let result = receive("diff", &receiver, Instant::now());
        assert!(matches!(
            result,
            Err(CoreError::Git(GitError::CommandFailed { .. }))
        ));
    }
}
