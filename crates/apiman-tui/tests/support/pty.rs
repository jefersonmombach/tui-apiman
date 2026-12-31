//! A pseudo-terminal for a program that a test starts (Unix only). A reader thread takes the
//! output, and it answers the device attributes query as a real terminal does, because the
//! workspace waits for that answer when it starts.

use std::fs::File;
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{Mode, OFlags};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Termios, Winsize, tcgetattr, tcsetwinsize};

/// A running program with one pseudo-terminal for its standard input, output, and error.
pub struct Terminal {
    pub child: Child,
    master: File,
    /// The other end, for the mode of the terminal. Only Linux gives the mode through the master.
    /// An open copy hides the end of the output, so Linux keeps none.
    slave: Option<File>,
    output: Receiver<Vec<u8>>,
    /// The mode of the terminal before the program started.
    pub initial_mode: Termios,
}

impl Terminal {
    /// Starts the command with a new pseudo-terminal of 80 columns and 24 rows.
    pub fn spawn(mut command: Command) -> Terminal {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let slave = File::from(
            rustix::fs::open(
                name.as_c_str(),
                OFlags::RDWR | OFlags::NOCTTY,
                Mode::empty(),
            )
            .unwrap(),
        );
        let initial_mode = tcgetattr(&slave).unwrap();
        tcsetwinsize(
            &slave,
            Winsize {
                ws_row: 24,
                ws_col: 80,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .unwrap();
        let kept = (!cfg!(target_os = "linux")).then(|| slave.try_clone().unwrap());
        command.stdin(Stdio::from(slave.try_clone().unwrap()));
        command.stdout(Stdio::from(slave.try_clone().unwrap()));
        command.stderr(Stdio::from(slave));
        let child = command.spawn().unwrap();
        drop(command);
        let master = File::from(master);
        let mut reader = master.try_clone().unwrap();
        let mut answers = master.try_clone().unwrap();
        let (sender, output) = mpsc::channel();
        thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        if buffer[..count].windows(3).any(|window| window == b"\x1b[c") {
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

    /// Writes the bytes to the program, as keys typed at the terminal.
    pub fn type_bytes(&mut self, bytes: &[u8]) {
        self.master.write_all(bytes).unwrap();
    }

    /// The mode of the terminal now. After the program ends, it is the mode before the start.
    pub fn current_mode(&self) -> Termios {
        tcgetattr(self.slave.as_ref().unwrap_or(&self.master)).unwrap()
    }

    /// Reads output until the text appears, and returns all the bytes read. It fails after the
    /// time limit.
    pub fn wait_for_text(&mut self, text: &str, limit: Duration) -> Vec<u8> {
        let started = Instant::now();
        let mut seen = Vec::new();
        while !String::from_utf8_lossy(&seen).contains(text) {
            assert!(
                started.elapsed() < limit,
                "no {text:?} on the screen: {}",
                String::from_utf8_lossy(&seen)
            );
            match self.output.recv_timeout(Duration::from_millis(50)) {
                Ok(chunk) => seen.extend(chunk),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        seen
    }

    /// Waits for the program to end. It kills the program after the time limit, and then returns
    /// `None`.
    pub fn wait_for_exit(&mut self, limit: Duration) -> Option<ExitStatus> {
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return Some(status);
            }
            if started.elapsed() > limit {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return None;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The bytes that the program wrote and that have not been read yet, until the terminal is
    /// quiet.
    pub fn read_all(&mut self) -> Vec<u8> {
        let mut bytes = Vec::new();
        while let Ok(chunk) = self.output.recv_timeout(Duration::from_secs(2)) {
            bytes.extend(chunk);
        }
        bytes
    }
}
