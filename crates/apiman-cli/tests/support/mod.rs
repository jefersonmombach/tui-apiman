//! Starts the real `apiman` binary with a clean environment, and writes test collections.

// Each test binary uses a part of this module.
#![allow(dead_code)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// The mock HTTP server of `apiman-proto-http`. The copy is shared, so it is not written twice (R15).
#[cfg(feature = "http")]
#[path = "../../../apiman-proto-http/tests/support/mod.rs"]
pub mod mock;

/// Environment variables that change the output or the network use of the binary.
const CLEARED: &[&str] = &[
    "NO_COLOR",
    "TERM",
    "APIMAN_LOCALE",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
];

/// The variables of the user directories, on Unix and on Windows.
const USER_DIRECTORIES: &[&str] = &[
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "APPDATA",
    "LOCALAPPDATA",
];

/// A command for the binary. The standard input is null, and the proxy variables are removed. The
/// user directories are in the build directory, so the preferences of the user have no effect.
pub fn apiman() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_apiman"));
    for name in CLEARED {
        command.env_remove(name);
    }
    for name in USER_DIRECTORIES {
        command.env(name, concat!(env!("CARGO_TARGET_TMPDIR"), "/user"));
    }
    command.stdin(Stdio::null());
    command
}

/// Runs the binary with the arguments and returns its output.
pub fn run(args: &[&str]) -> Output {
    apiman().args(args).output().unwrap()
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Writes files under a new temporary directory. The directory ends with the test.
pub fn collection(files: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    directory
}

/// A collection file with a name.
pub const COLLECTION: &str = "opencollection: 1.0.0\ninfo:\n  name: Sample\n";

/// A request file that calls `url`.
pub fn request(name: &str, seq: u32, url: &str) -> String {
    format!(
        "info: {{name: {name}, type: http, seq: {seq}}}\nhttp:\n  method: GET\n  url: \"{url}\"\n"
    )
}

/// Writes one file, and creates its parent directories.
pub fn write_file(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// The directory of a test collection path, as text.
pub fn path_text(path: &Path) -> String {
    path.display().to_string()
}

/// Runs the binary with a pseudo-terminal for each stream that is `true`. Other streams are
/// pipes. It returns the exit code and the bytes of each stream.
#[cfg(unix)]
pub fn run_with_terminals(
    args: &[&str],
    env: &[(&str, &str)],
    stdout_terminal: bool,
    stderr_terminal: bool,
) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    use std::fs::File;
    use std::io::Read;
    use std::process::Stdio;
    use std::thread;

    use rustix::fs::{Mode, OFlags};
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

    // Opens one pseudo-terminal. It returns the master and the slave.
    let pair = || {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let slave = rustix::fs::open(
            name.as_c_str(),
            OFlags::RDWR | OFlags::NOCTTY,
            Mode::empty(),
        )
        .unwrap();
        (master, File::from(slave))
    };
    let mut command = apiman();
    command.args(args);
    for (name, value) in env {
        command.env(name, value);
    }
    let out_pair = stdout_terminal.then(pair);
    let err_pair = stderr_terminal.then(pair);
    match &out_pair {
        Some((_, slave)) => command.stdout(Stdio::from(slave.try_clone().unwrap())),
        None => command.stdout(Stdio::piped()),
    };
    match &err_pair {
        Some((_, slave)) => command.stderr(Stdio::from(slave.try_clone().unwrap())),
        None => command.stderr(Stdio::piped()),
    };
    let mut child = command.spawn().unwrap();
    // The command holds copies of the slave ends. Drop it so that the masters see EOF.
    drop(command);
    // The parent drops the slave ends, so each master reads EOF after the child ends.
    let read_master = |master: Option<rustix::fd::OwnedFd>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(master) = master {
                let mut file = File::from(master);
                let _ = file.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let out_master = out_pair.map(|(master, _)| master);
    let err_master = err_pair.map(|(master, _)| master);
    let out_reader = read_master(out_master);
    let err_reader = read_master(err_master);
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let pipe_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let mut other = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut other);
        }
        (bytes, other)
    });
    let status = child.wait().unwrap();
    let (pipe_out, pipe_err) = pipe_reader.join().unwrap();
    let out_bytes = out_reader.join().unwrap();
    let err_bytes = err_reader.join().unwrap();
    let stdout = if stdout_terminal { out_bytes } else { pipe_out };
    let stderr = if stderr_terminal { err_bytes } else { pipe_err };
    (status.code(), stdout, stderr)
}

#[cfg(unix)]
pub fn has_escape(bytes: &[u8]) -> bool {
    bytes.contains(&0x1b)
}

/// A running binary with one pseudo-terminal for its standard input, output, and error. A thread
/// reads the master end, and the bytes come through a channel (Unix only).
#[cfg(unix)]
pub struct Terminal {
    pub child: std::process::Child,
    master: std::fs::File,
    /// The other end, for the mode of the terminal. Only Linux gives the mode through the master.
    /// An open copy hides the end of the output, so Linux keeps none.
    slave: Option<std::fs::File>,
    output: std::sync::mpsc::Receiver<Vec<u8>>,
    /// The mode of the terminal before the program started.
    pub initial_mode: rustix::termios::Termios,
}

#[cfg(unix)]
impl Terminal {
    /// Starts the binary on a new pseudo-terminal.
    pub fn spawn(directory: &std::path::Path, args: &[&str]) -> Terminal {
        Self::spawn_with(directory, args, &[])
    }

    /// Starts the binary on a new pseudo-terminal, with more environment variables.
    pub fn spawn_with(
        directory: &std::path::Path,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> Terminal {
        use rustix::fs::{Mode, OFlags};
        use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let slave = std::fs::File::from(
            rustix::fs::open(
                name.as_c_str(),
                OFlags::RDWR | OFlags::NOCTTY,
                Mode::empty(),
            )
            .unwrap(),
        );
        let initial_mode = rustix::termios::tcgetattr(&slave).unwrap();
        // A new terminal has no size, and the workspace draws nothing in it. The size is 80x24.
        rustix::termios::tcsetwinsize(
            &slave,
            rustix::termios::Winsize {
                ws_row: 24,
                ws_col: 80,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .unwrap();
        let kept = (!cfg!(target_os = "linux")).then(|| slave.try_clone().unwrap());
        let mut command = apiman();
        command.args(args);
        command.current_dir(directory);
        for (name, value) in env {
            command.env(name, value);
        }
        command.stdin(Stdio::from(slave.try_clone().unwrap()));
        command.stdout(Stdio::from(slave.try_clone().unwrap()));
        command.stderr(Stdio::from(slave));
        let child = command.spawn().unwrap();
        drop(command);
        let master = std::fs::File::from(master);
        let mut reader = master.try_clone().unwrap();
        let mut answers = master.try_clone().unwrap();
        let (sender, output) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buffer = [0u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        // A real terminal answers the device attributes query at once. crossterm
                        // waits for that answer at start, so the pseudo-terminal gives it too.
                        if buffer[..count].windows(3).any(|window| window == b"\x1b[c") {
                            use std::io::Write;
                            let _ = answers.write_all(b"\x1b[?62;c");
                        }
                        if sender.send(buffer[..count].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Terminal {
            child,
            master,
            slave: kept,
            output,
            initial_mode,
        }
    }

    /// The mode of the terminal now. After the program ends, it is the mode before the start.
    pub fn current_mode(&self) -> rustix::termios::Termios {
        rustix::termios::tcgetattr(self.slave.as_ref().unwrap_or(&self.master)).unwrap()
    }

    /// Writes the bytes to the program, as keys typed at the terminal.
    pub fn type_bytes(&mut self, bytes: &[u8]) {
        use std::io::Write;
        self.master.write_all(bytes).unwrap();
    }

    /// The bytes that the program wrote and that have not been read yet. It does not wait.
    pub fn read_nonblocking(&mut self) -> Vec<u8> {
        let mut bytes = Vec::new();
        while let Ok(chunk) = self.output.try_recv() {
            bytes.extend(chunk);
        }
        bytes
    }

    /// Waits for the program to end, for at most the time. It kills the program after that.
    pub fn wait_for_exit(
        &mut self,
        limit: std::time::Duration,
    ) -> Option<std::process::ExitStatus> {
        let started = std::time::Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return Some(status);
            }
            if started.elapsed() > limit {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// The rest of the bytes that the program wrote, until the terminal closes or it is quiet.
    pub fn read_all(&mut self) -> Vec<u8> {
        let mut bytes = self.read_nonblocking();
        while let Ok(chunk) = self.output.recv_timeout(std::time::Duration::from_secs(2)) {
            bytes.extend(chunk);
        }
        bytes
    }
}

/// The access token of the identity provider. No part of an output contains it.
#[cfg(feature = "http")]
pub const ACCESS_TOKEN: &str = "access-5e1f7b";

/// Answers as an identity provider at `/token`, and as an API that needs the token at each
/// other path. The API sends the credentials of the request back.
#[cfg(feature = "http")]
pub fn identity(recorded: &mock::Recorded) -> mock::Canned {
    let sent = recorded.header("authorization").unwrap_or_default();
    if recorded.target.starts_with("/token") {
        let body = format!(
            r#"{{"access_token":"{ACCESS_TOKEN}","refresh_token":"refresh-5e1f7b","expires_in":3600}}"#
        );
        return mock::Canned::new(200, body);
    }
    let status = if sent == format!("Bearer {ACCESS_TOKEN}") {
        200
    } else {
        401
    };
    mock::Canned {
        status,
        headers: vec![("X-Echo".into(), sent.to_owned())],
        body: format!(r#"{{"sent": "{sent}"}}"#).into_bytes(),
    }
}

/// A collection file with OAuth 2.0 for each request that inherits it.
pub fn oauth2_collection(token_url: &str, more: &str) -> String {
    format!(
        "{COLLECTION}request:\n  auth:\n    type: oauth2\n    \
         accessTokenUrl: \"{token_url}\"\n{more}"
    )
}

/// A request file that inherits the authentication.
pub fn inheriting(name: &str, seq: u32, url: &str) -> String {
    format!("{}  auth: inherit\n", request(name, seq, url))
}
