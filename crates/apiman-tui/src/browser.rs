//! The start of the default browser (R13, FR-046, FR-048). The address is one argument of the
//! program, and no shell reads it, so an address of an untrusted collection cannot start a
//! different program.

use std::process::{Command, Stdio};

/// Opens an address for the user.
pub trait Browser: Send + Sync {
    /// Starts the browser and returns immediately. The sign-in dialog always shows the address,
    /// so a browser that does not start is no error.
    fn open(&self, address: &str);
}

/// The facts of this process that select the program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    /// The session is remote, so a browser would open on the wrong computer.
    pub remote: bool,
    /// A graphical display is available. Without one, `xdg-open` can start a text browser in the
    /// terminal of the workspace.
    pub display: bool,
}

impl Environment {
    pub fn from_process() -> Self {
        let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        Self {
            remote: set("SSH_CONNECTION") || set("SSH_TTY"),
            display: set("DISPLAY") || set("WAYLAND_DISPLAY"),
        }
    }
}

/// The program and its first arguments for a system. `system` is a value of `std::env::consts::OS`.
/// `None` means that the user must copy the address.
pub fn program(system: &str, environment: Environment) -> Option<&'static [&'static str]> {
    if environment.remote {
        return None;
    }
    match system {
        "linux" if environment.display => Some(&["xdg-open"]),
        "macos" => Some(&["open"]),
        // `cmd /C start` reads the character `&` as the end of a command.
        "windows" => Some(&["rundll32", "url.dll,FileProtocolHandler"]),
        _ => None,
    }
}

/// The browser of the system.
#[derive(Clone, Copy, Debug)]
pub struct System(pub Environment);

impl Browser for System {
    fn open(&self, address: &str) {
        let Some([name, arguments @ ..]) = program(std::env::consts::OS, self.0) else {
            return;
        };
        let child = Command::new(name)
            .args(arguments)
            .arg(address)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            // The program can run as long as the browser. The thread waits for its end, so that no
            // ended process stays, and the exit of the workspace does not wait for the thread.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: Environment = Environment {
        remote: false,
        display: true,
    };

    #[test]
    fn each_system_has_its_program() {
        assert_eq!(program("linux", LOCAL), Some(&["xdg-open"][..]));
        assert_eq!(program("macos", LOCAL), Some(&["open"][..]));
        let windows = &["rundll32", "url.dll,FileProtocolHandler"][..];
        assert_eq!(program("windows", LOCAL), Some(windows));
        assert_eq!(program("freebsd", LOCAL), None);
    }

    #[test]
    fn a_remote_session_and_a_linux_without_a_display_start_no_browser() {
        let remote = Environment {
            remote: true,
            ..LOCAL
        };
        for system in ["linux", "macos", "windows"] {
            assert_eq!(program(system, remote), None, "{system}");
        }
        let plain = Environment::default();
        assert_eq!(program("linux", plain), None);
        assert!(program("macos", plain).is_some());
    }
}
