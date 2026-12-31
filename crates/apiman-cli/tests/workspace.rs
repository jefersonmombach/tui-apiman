//! The workspace command on a real terminal, for Unix only (T037, R4, SC-006, FR-057, FR-058).
//! Each test starts the binary with a pseudo-terminal and types the keys of the workspace.

#![cfg(all(unix, feature = "tui", feature = "http"))]

mod support;

use std::time::Duration;

use support::mock::{Canned, start, start_raw};
use support::{COLLECTION, Terminal, apiman, collection, request, text};

/// The escape that the workspace writes when it enters the alternate screen.
const ENTER_ALTERNATE: &[u8] = b"\x1b[?1049h";
/// The escape that the workspace writes when it leaves the alternate screen.
const LEAVE_ALTERNATE: &[u8] = b"\x1b[?1049l";
/// Ctrl+Q, the key that ends the workspace.
const CTRL_Q: &[u8] = b"\x11";

fn one_request() -> tempfile::TempDir {
    collection(&[
        ("opencollection.yml", "info:\n  name: Workspace\n"),
        (
            "one.yml",
            "info:\n  name: One\n  type: http\n\nhttp:\n  method: GET\n  url: https://w.test\n",
        ),
    ])
}

/// Waits until the workspace has drawn its first screen. The collection panel has a title. It returns the bytes read so far.
fn wait_for_screen(terminal: &mut Terminal) -> Vec<u8> {
    wait_for_text(terminal, "Collection")
}

/// Waits until the workspace shows a text. It returns the bytes read so far.
fn wait_for_text(terminal: &mut Terminal, expected: &str) -> Vec<u8> {
    let started = std::time::Instant::now();
    let mut seen = Vec::new();
    while !(seen
        .windows(ENTER_ALTERNATE.len())
        .any(|window| window == ENTER_ALTERNATE)
        && String::from_utf8_lossy(&seen).contains(expected))
    {
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "no screen: {}",
            text(&seen)
        );
        std::thread::sleep(Duration::from_millis(50));
        seen.extend(terminal.read_nonblocking());
    }
    seen
}

/// True when the bytes have a color code: an SGR sequence with a foreground or background color.
/// Styles such as reverse video are not colors, and the selected row uses one even without color.
fn has_sgr(bytes: &[u8]) -> bool {
    let mut index = 0;
    while index + 1 < bytes.len() {
        if bytes[index] == 0x1b && bytes[index + 1] == b'[' {
            let start = index + 2;
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b';') {
                end += 1;
            }
            if end < bytes.len() && bytes[end] == b'm' {
                let parameters = String::from_utf8_lossy(&bytes[start..end]).into_owned();
                let colored = parameters.split(';').any(|value| {
                    matches!(
                        value.parse::<u32>(),
                        Ok(30..=38 | 40..=48 | 90..=97 | 100..=107)
                    )
                });
                if colored {
                    return true;
                }
            }
        }
        index += 1;
    }
    false
}

/// The output of a workspace that starts with the environment and the arguments, then ends.
fn workspace_output(env: &[(&str, &str)], args: &[&str]) -> Vec<u8> {
    let directory = one_request();
    let mut terminal = Terminal::spawn_with(directory.path(), args, env);
    let mut seen = wait_for_screen(&mut terminal);
    std::thread::sleep(Duration::from_millis(300));
    terminal.type_bytes(CTRL_Q);
    assert!(terminal.wait_for_exit(Duration::from_secs(15)).is_some());
    seen.extend(terminal.read_all());
    seen
}

#[test]
fn ctrl_q_ends_the_workspace_with_exit_code_zero_and_restores_the_screen() {
    let directory = one_request();
    let mut terminal = Terminal::spawn(directory.path(), &[]);
    let mut seen = wait_for_screen(&mut terminal);
    terminal.type_bytes(CTRL_Q);
    let status = terminal
        .wait_for_exit(Duration::from_secs(15))
        .expect("the workspace ends after Ctrl+Q");
    assert_eq!(status.code(), Some(0));
    seen.extend(terminal.read_all());
    assert!(
        seen.windows(LEAVE_ALTERNATE.len())
            .any(|window| window == LEAVE_ALTERNATE),
        "the alternate screen is not left"
    );
    // The mode of the terminal is the one from before the start.
    let after = terminal.current_mode();
    assert_eq!(after.local_modes, terminal.initial_mode.local_modes);
    assert_eq!(after.input_modes, terminal.initial_mode.input_modes);
    assert_eq!(after.output_modes, terminal.initial_mode.output_modes);
}

#[test]
fn a_pipe_for_standard_input_is_refused_with_exit_code_one_and_no_escape_codes() {
    let directory = one_request();
    let output = apiman().current_dir(directory.path()).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(!output.stderr.contains(&0x1b), "{}", text(&output.stderr));
    assert!(output.stdout.is_empty());
    assert!(!text(&output.stderr).is_empty());
}

#[test]
fn each_termination_signal_ends_the_workspace_with_exit_code_one() {
    // SIGINT, SIGTERM, and SIGHUP are the signals of R4. Each one uses the normal exit path.
    for signal in ["-INT", "-TERM", "-HUP"] {
        let directory = one_request();
        let mut terminal = Terminal::spawn(directory.path(), &[]);
        wait_for_screen(&mut terminal);
        let pid = terminal.child.id().to_string();
        let sent = std::process::Command::new("kill")
            .args([signal, pid.as_str()])
            .status()
            .unwrap();
        assert!(sent.success());
        let status = terminal
            .wait_for_exit(Duration::from_secs(15))
            .unwrap_or_else(|| panic!("the workspace does not end after {signal}"));
        assert_eq!(status.code(), Some(1), "{signal}");
    }
}

#[test]
fn colors_follow_the_terminal_the_variables_and_the_flag() {
    // The TLS warning of `--insecure` is the one colored text of the workspace (FR-054).
    let insecure = ["--insecure"];
    let with_flag = ["--insecure", "--no-color"];
    assert!(
        has_sgr(&workspace_output(&[("TERM", "xterm")], &insecure)),
        "colors expected"
    );
    assert!(!has_sgr(&workspace_output(&[("TERM", "dumb")], &insecure)));
    assert!(!has_sgr(&workspace_output(
        &[("TERM", "xterm"), ("NO_COLOR", "1")],
        &insecure
    )));
    assert!(!has_sgr(&workspace_output(
        &[("TERM", "xterm")],
        &with_flag
    )));
}

#[test]
fn a_missing_env_file_ends_before_the_workspace_opens() {
    let directory = one_request();
    let output = apiman()
        .current_dir(directory.path())
        .args(["--env-file", "missing.env"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        !output
            .stdout
            .windows(ENTER_ALTERNATE.len())
            .any(|window| window == ENTER_ALTERNATE)
    );
    assert!(!text(&output.stderr).is_empty());
}

#[test]
fn a_damaged_preference_file_gives_a_warning_and_the_workspace_still_opens() {
    let directory = one_request();
    let config = tempfile::tempdir().unwrap();
    let preferences = config.path().join("tui-apiman");
    std::fs::create_dir_all(&preferences).unwrap();
    std::fs::write(preferences.join("preferences.yml"), "{{{ not: [valid\n").unwrap();
    let config_path = config.path().to_str().unwrap().to_owned();
    let mut terminal = Terminal::spawn_with(
        directory.path(),
        &[],
        &[("XDG_CONFIG_HOME", config_path.as_str())],
    );
    wait_for_screen(&mut terminal);
    terminal.type_bytes(CTRL_Q);
    let status = terminal
        .wait_for_exit(Duration::from_secs(15))
        .expect("the workspace ends after Ctrl+Q");
    assert_eq!(status.code(), Some(0));
}

/// Presses the keys one at a time, with a short pause, so the loop handles each key.
fn press(terminal: &mut Terminal, keys: &[u8]) {
    terminal.type_bytes(keys);
    std::thread::sleep(Duration::from_millis(150));
}

/// Reads the output until it has the text, and returns all of it.
fn wait_for(terminal: &mut Terminal, wanted: &str) -> String {
    let started = std::time::Instant::now();
    let mut seen = Vec::new();
    while !text(&seen).contains(wanted) {
        let limit = Duration::from_secs(15);
        assert!(started.elapsed() < limit, "no {wanted}: {}", text(&seen));
        std::thread::sleep(Duration::from_millis(10));
        seen.extend(terminal.read_nonblocking());
    }
    text(&seen).to_string()
}

/// Opens the selected request, waits for its fields, and sends it with F5.
fn send_selected(terminal: &mut Terminal) {
    terminal.type_bytes(b"\r");
    wait_for(terminal, "Method");
    terminal.type_bytes(b"\x1b[15~");
}

#[test]
fn a_request_is_edited_and_saved_with_the_keys() {
    let directory = one_request();
    let mut terminal = Terminal::spawn(directory.path(), &[]);
    wait_for_screen(&mut terminal);
    // Enter opens the selected request, and the focus moves to the editor. The file is read in the
    // background, so the next key must wait for the fields.
    press(&mut terminal, b"\r");
    wait_for(&mut terminal, "Method");
    press(&mut terminal, b"\x1b[B"); // Down moves from the method to the URL.
    press(&mut terminal, b"\r"); // Enter starts the edit of the URL.
    press(&mut terminal, b"\x1b[F"); // End moves the cursor after the text.
    press(&mut terminal, &[0x7f; 40]); // Backspace clears the old URL.
    press(&mut terminal, b"https://edited.test");
    press(&mut terminal, b"\r"); // Enter ends the edit.
    press(&mut terminal, b"\x13"); // Ctrl+S saves the request.

    let file = directory.path().join("one.yml");
    let started = std::time::Instant::now();
    loop {
        let text = std::fs::read_to_string(&file).unwrap();
        if text.contains("https://edited.test") {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the request is not saved: {text}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    terminal.type_bytes(CTRL_Q);
    let status = terminal
        .wait_for_exit(Duration::from_secs(15))
        .expect("the workspace ends after Ctrl+Q");
    assert_eq!(status.code(), Some(0));
}

/// A collection of 500 request files. The workspace shows its first screen in less than 200 ms
/// (SC-001). The test runs only with `--ignored`, because the timing depends on the machine.
#[test]
#[ignore = "timing test: run with --ignored on a quiet machine"]
fn a_collection_of_500_requests_shows_the_first_screen_in_time() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("opencollection.yml"),
        "info:\n  name: Many\n",
    )
    .unwrap();
    for index in 0..500 {
        let text = format!(
            "info:\n  name: R{index}\n  type: http\n  seq: {index}\n\nhttp:\n  method: GET\n  url: https://many.test/{index}\n"
        );
        std::fs::write(directory.path().join(format!("r{index:03}.yml")), text).unwrap();
    }
    let started = std::time::Instant::now();
    let mut terminal = Terminal::spawn(directory.path(), &[]);
    wait_for_screen(&mut terminal);
    let elapsed = started.elapsed();
    terminal.type_bytes(CTRL_Q);
    let _ = terminal.wait_for_exit(Duration::from_secs(15));
    assert!(
        elapsed < Duration::from_millis(200),
        "the first screen took {elapsed:?}"
    );
}

#[test]
fn a_saved_language_applies_at_the_next_start_and_the_flag_has_priority() {
    let directory = one_request();
    let config = tempfile::tempdir().unwrap();
    std::fs::create_dir(config.path().join("tui-apiman")).unwrap();
    std::fs::write(
        config.path().join("tui-apiman/preferences.yml"),
        "language: pt-BR\n",
    )
    .unwrap();
    let config = config.path().to_str().unwrap();
    let env = [("XDG_CONFIG_HOME", config), ("APIMAN_LOCALE", "")];
    for (args, title) in [
        (vec![], "Requisição"),
        (vec!["--locale", "es"], "Solicitud"),
    ] {
        let mut terminal = Terminal::spawn_with(directory.path(), &args, &env);
        wait_for_text(&mut terminal, title);
        terminal.type_bytes(CTRL_Q);
        let status = terminal.wait_for_exit(Duration::from_secs(15));
        assert_eq!(status.unwrap().code(), Some(0));
    }
}

/// The files in the directory of the response bodies.
fn temporary_files(cache: &tempfile::TempDir) -> usize {
    let tmp = cache.path().join("tui-apiman").join("tmp");
    std::fs::read_dir(tmp).map_or(0, Iterator::count)
}

#[test]
fn a_request_is_sent_and_its_response_is_on_the_screen() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = runtime.block_on(start(|_| Canned::new(201, "#@#@#@#@#@#@")));
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("Hello", 1, &mock.url("/hello"))),
    ]);
    let mut terminal = Terminal::spawn(directory.path(), &[]);
    wait_for_screen(&mut terminal);
    assert!(mock.requests().is_empty(), "nothing is sent before F5");
    send_selected(&mut terminal);
    let seen = wait_for(&mut terminal, "#@#@#@#@#@#@");
    assert!(seen.contains("201"));
    assert_eq!(mock.requests().len(), 1);
    terminal.type_bytes(CTRL_Q);
    let status = terminal.wait_for_exit(Duration::from_secs(15));
    assert_eq!(status.unwrap().code(), Some(0));
}

/// The server sends more bytes than the RAM limit, and then it waits. The exit must stop the
/// request and delete the file of the body (SC-014).
#[test]
fn an_exit_during_a_slow_request_leaves_no_file() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mock = runtime.block_on(start_raw(|mut stream| async move {
        let mut head = [0; 1024];
        let _ = stream.read(&mut head).await;
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 99999999\r\n\r\n")
            .await;
        let _ = stream.write_all(&vec![b'x'; 12 * 1024 * 1024]).await;
        tokio::time::sleep(Duration::from_secs(30)).await;
    }));
    let directory = collection(&[
        ("opencollection.yml", COLLECTION),
        ("a.yml", &request("Slow", 1, &mock.url("/slow"))),
    ]);
    for (signal, code) in [(None, 0), (Some("-TERM"), 1)] {
        let cache = tempfile::tempdir().unwrap();
        let path = cache.path().to_str().unwrap();
        let mut terminal = Terminal::spawn_with(directory.path(), &[], &[("XDG_CACHE_HOME", path)]);
        wait_for_screen(&mut terminal);
        send_selected(&mut terminal);
        let started = std::time::Instant::now();
        while temporary_files(&cache) == 0 {
            let screen = terminal.read_nonblocking();
            assert!(
                started.elapsed() < Duration::from_secs(15),
                "no body on disk: {}",
                text(&screen)
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        match signal {
            None => terminal.type_bytes(CTRL_Q),
            Some(name) => {
                let pid = terminal.child.id().to_string();
                let kill = std::process::Command::new("kill")
                    .args([name, &pid])
                    .status();
                assert!(kill.unwrap().success());
            }
        }
        let status = terminal
            .wait_for_exit(Duration::from_secs(5))
            .expect("the workspace ends during the request");
        assert_eq!(status.code(), Some(code));
        assert_eq!(temporary_files(&cache), 0);
        let after = terminal.current_mode();
        assert_eq!(after.local_modes, terminal.initial_mode.local_modes);
    }
}
