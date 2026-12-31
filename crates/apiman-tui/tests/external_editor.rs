//! The external editor with small editor scripts, for Unix only (R12, FR-016, FR-017, SC-005). Each
//! script takes the file as its argument, as an editor does.

#![cfg(unix)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use std::sync::Arc;
use std::time::Duration;

use apiman_core::collection::{Collection, PathAccess};
use apiman_tui::app::{Action, Effect, update};
use apiman_tui::external_editor::{EditorError, ExternalEdit, edit};
use apiman_tui::preferences::Preferences;
use support::fake;
use support::places::{self, requests};
use support::pty::Terminal;

/// A script that does what its body says, with the file in `$1`.
fn script(dir: &Path, name: &str, body: &str) -> Vec<String> {
    let path: PathBuf = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    vec!["sh".to_owned(), path.display().to_string()]
}

fn entries(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().count()
}

#[test]
fn a_text_that_the_editor_does_not_change_comes_back_unchanged() {
    let work = tempfile::tempdir().unwrap();
    let tmp = work.path().join("tmp");
    let command = script(work.path(), "keep.sh", "exit 0");
    let samples = [
        "",
        "line one\r\nline two\r\n",
        "héllo, 世界 🌍",
        "no final line end",
        "\n\n\n",
    ];
    for sample in samples {
        let back = edit(sample, "txt", &command, &tmp, &AtomicBool::new(false)).unwrap();
        assert_eq!(back, sample);
    }
    assert_eq!(entries(&tmp), 0, "every directory is removed");
}

#[test]
fn a_change_of_the_editor_comes_back() {
    let work = tempfile::tempdir().unwrap();
    let tmp = work.path().join("tmp");
    let command = script(work.path(), "upper.sh", "printf 'changed' > \"$1\"");
    assert_eq!(
        edit("before", "txt", &command, &tmp, &AtomicBool::new(false)).unwrap(),
        "changed"
    );
    assert_eq!(entries(&tmp), 0);
}

#[test]
fn an_error_code_gives_an_error_and_the_directory_is_removed() {
    let work = tempfile::tempdir().unwrap();
    let tmp = work.path().join("tmp");
    let command = script(work.path(), "fail.sh", "printf 'x' > \"$1\"; exit 3");
    assert_eq!(
        edit("old", "txt", &command, &tmp, &AtomicBool::new(false)),
        Err(EditorError::Failed(Some(3)))
    );
    assert_eq!(entries(&tmp), 0);
}

#[test]
fn text_that_is_not_utf8_gives_an_error() {
    let work = tempfile::tempdir().unwrap();
    let tmp = work.path().join("tmp");
    let command = script(work.path(), "bytes.sh", "printf '\\377\\376' > \"$1\"");
    assert_eq!(
        edit("old", "txt", &command, &tmp, &AtomicBool::new(false)),
        Err(EditorError::NotUtf8)
    );
    assert_eq!(entries(&tmp), 0);
}

#[test]
fn a_directory_that_refuses_new_files_ends_with_an_error() {
    let work = tempfile::tempdir().unwrap();
    // The temporary directory is a file, so no private directory can be made in it.
    let tmp = work.path().join("not-a-directory");
    fs::write(&tmp, "x").unwrap();
    let command = script(work.path(), "keep.sh", "exit 0");
    let error = edit("old", "txt", &command, &tmp, &AtomicBool::new(false)).unwrap_err();
    assert!(matches!(error, EditorError::Io(_)), "{error:?}");
    assert_eq!(error.key(), "tui.error.editor_io");
}

#[test]
fn the_file_has_the_suffix_of_the_hint() {
    let work = tempfile::tempdir().unwrap();
    let tmp = work.path().join("tmp");
    let command = script(
        work.path(),
        "suffix.sh",
        "case \"$1\" in *.json) printf 'json' > \"$1\" ;; *) printf 'other' > \"$1\" ;; esac",
    );
    assert_eq!(
        edit("{}", "json", &command, &tmp, &AtomicBool::new(false)).unwrap(),
        "json"
    );
    assert_eq!(
        edit("{}", "txt", &command, &tmp, &AtomicBool::new(false)).unwrap(),
        "other"
    );
}

// The tests below run the workspace in a pseudo-terminal. The workspace starts the script as the
// editor of the user.

/// The workspace of these tests. The test program starts itself again with this test only.
#[test]
fn child_workspace() {
    let Some(root) = std::env::var_os("APIMAN_PTY_DIR").map(PathBuf::from) else {
        return;
    };
    let launch = apiman_tui::Launch {
        registry: Arc::new(fake::registry()),
        catalog: apiman_core::i18n::I18nCatalog::english(),
        collection: Collection::scan(&root, &PathAccess::default()),
        collection_path: root.clone(),
        git: apiman_core::git::GitClient::new(root.clone()),
        options: apiman_engine::options::RunOptions::default(),
        preferences: Preferences::default(),
        dirs: apiman_tui::paths::UserDirs {
            cache: Some(root.join("cache")),
            logs: Some(root.join("logs")),
            ..Default::default()
        },
        allow_color: false,
        warnings: Vec::new(),
    };
    std::process::exit(match apiman_tui::run(launch) {
        Ok(()) => 0,
        Err(_) => 1,
    });
}

const LIMIT: Duration = Duration::from_secs(15);

/// A workspace with one open request, whose text field is selected.
struct Session {
    root: tempfile::TempDir,
    terminal: Terminal,
}

impl Session {
    fn start(editor: Option<&str>) -> Self {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("opencollection.yml"), "info:\n  name: E\n").unwrap();
        let text = fake::request_text("json").replace("payload: body", "payload: old-text");
        fs::write(dir.join("a.yml"), text).unwrap();
        fs::create_dir(dir.join("slow")).unwrap();
        fs::write(dir.join("slow/b.yml"), fake::request_text("wait-300")).unwrap();
        let editor = match editor {
            Some(body) => script(dir, "editor.sh", body).join(" "),
            None => "/no/such/editor".to_owned(),
        };
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "child_workspace", "--nocapture"])
            .env("APIMAN_PTY_DIR", dir)
            .env("ROOT", dir)
            .env("EDITOR", editor)
            .env_remove("VISUAL");
        let mut terminal = Terminal::spawn(command);
        terminal.wait_for_text("Collection", LIMIT);
        terminal.type_bytes(b"/fake\r\r");
        terminal.wait_for_text("tui.field.tok", LIMIT);
        terminal.type_bytes(b"]\x1b[B");
        terminal.wait_for_text("old-text", LIMIT);
        Self { root, terminal }
    }

    /// Ctrl+E.
    fn edit(&mut self) {
        self.terminal.type_bytes(b"\x05");
    }

    fn file(&self, name: &str) -> String {
        fs::read_to_string(self.root.path().join(name)).unwrap()
    }

    /// Waits for a file that the script writes.
    fn wait_for_file(&self, name: &str) {
        let started = std::time::Instant::now();
        while !self.root.path().join(name).exists() {
            assert!(started.elapsed() < LIMIT, "no file {name}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn signal(&self, name: &str) {
        let pid = self.terminal.child.id().to_string();
        let status = std::process::Command::new("kill")
            .args([name, &pid])
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// Quits without the edits, and checks the exit code, the terminal mode, and the files.
    fn quit(mut self) {
        self.terminal.type_bytes(b"\x11");
        std::thread::sleep(Duration::from_millis(200));
        // With unsaved edits, the prompt is open. Its second choice is Discard.
        self.terminal.type_bytes(b"\x1b[C\r");
        self.ends_with(0);
    }

    fn ends_with(&mut self, code: i32) {
        let status = self
            .terminal
            .wait_for_exit(LIMIT)
            .expect("the program ends");
        assert_eq!(status.code(), Some(code));
        let (now, before) = (self.terminal.current_mode(), &self.terminal.initial_mode);
        assert_eq!(now.local_modes, before.local_modes);
        assert_eq!(now.input_modes, before.input_modes);
        let tmp = self.root.path().join("cache").join("tmp");
        assert_eq!(fs::read_dir(tmp).map_or(0, Iterator::count), 0);
    }
}

#[test]
fn the_editor_gets_a_normal_terminal_and_a_private_file() {
    let mut session = Session::start(Some(
        "stty -a > \"$ROOT/stty\"\nls -l \"$1\" | cut -c1-10 > \"$ROOT/mode\"\n\
         cat \"$1\" > \"$ROOT/old\"\nprintf 'from-the-editor' > \"$1\"",
    ));
    session.edit();
    session.terminal.wait_for_text("from-the-editor", LIMIT);
    let stty = session.file("stty");
    assert!(
        stty.contains(" icanon") && stty.contains(" echo "),
        "{stty}"
    );
    assert_eq!(session.file("mode").trim(), "-rw-------");
    assert_eq!(session.file("old"), "old-text");
    // The keys work again after the edit.
    session.terminal.type_bytes(b"\x1bOP");
    session.terminal.wait_for_text("Everywhere", LIMIT);
    session.terminal.type_bytes(b"\x1b");
    std::thread::sleep(Duration::from_millis(100));
    session.quit();
}

#[test]
fn each_editor_error_keeps_the_text_and_the_workspace() {
    for (editor, message) in [
        (Some("printf 'new' > \"$1\"; exit 3"), "ended with an error"),
        (Some("printf '\\377' > \"$1\""), "not UTF-8"),
        (
            Some("dd if=/dev/zero of=\"$1\" bs=1048576 count=33 2>/dev/null"),
            "larger than 32 MiB",
        ),
        (None, "was not found"),
    ] {
        let mut session = Session::start(editor);
        session.edit();
        let seen = session.terminal.wait_for_text(message, LIMIT);
        let seen = String::from_utf8_lossy(&seen).into_owned();
        assert!(seen.contains("old-text"), "{message}: the text changed");
        let log = session.file("logs/apiman.log");
        assert!(log.contains("editor_failed"), "{log}");
        session.quit();
    }
}

#[test]
fn a_run_that_ends_during_the_edit_is_shown_after_it() {
    let mut session = Session::start(Some("sleep 1; printf 'slow-edit' > \"$1\""));
    session.terminal.type_bytes(b"\x1b[15~"); // F5
    session.edit();
    let seen = session.terminal.wait_for_text("slow-edit", LIMIT);
    let mut seen = String::from_utf8_lossy(&seen).into_owned();
    if !seen.contains("Assertions") {
        let more = session.terminal.wait_for_text("Assertions", LIMIT);
        seen.push_str(&String::from_utf8_lossy(&more));
    }
    assert!(seen.contains("Assertions"));
    session.quit();
}

#[test]
fn an_interrupt_belongs_to_the_editor_and_a_termination_ends_both() {
    let wait = "touch \"$ROOT/started\"; sleep 1; printf 'after-the-key' > \"$1\"";
    let mut session = Session::start(Some(wait));
    session.edit();
    session.wait_for_file("started");
    session.signal("-INT");
    session.terminal.wait_for_text("after-the-key", LIMIT);
    session.quit();

    let wait = "echo $$ > \"$ROOT/pid\"; touch \"$ROOT/started\"; exec sleep 30";
    let mut session = Session::start(Some(wait));
    session.edit();
    session.wait_for_file("started");
    session.signal("-TERM");
    session.ends_with(1);
    let alive = std::process::Command::new("kill")
        .args(["-0", session.file("pid").trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success(), "the editor still runs");
}

/// The effects of Ctrl+E for a request with this body mode and this selected field.
fn target_of(mode: &str, tab: usize, field: usize) -> Result<ExternalEdit, &'static str> {
    let (_dir, mut state) = requests(&[("fake.yml", mode)]);
    places::open(&mut state);
    let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    open.tab = tab;
    open.field = field;
    let effects = update(&mut state, Action::ExternalEdit).effects;
    match effects.into_iter().next() {
        Some(Effect::External(edit)) => Ok(edit),
        _ => Err(state.status.unwrap().message.key),
    }
}

#[test]
fn the_target_is_the_selected_text_or_the_first_visible_one() {
    let selected = target_of("json", 1, 1).unwrap();
    assert_eq!(selected.path, "payload");
    assert_eq!((selected.text.as_str(), selected.suffix), ("body", "json"));
    // A field with one line is selected on another tab.
    assert_eq!(target_of("json", 0, 0).unwrap().path, "payload");
    // The mode hides the text field.
    assert_eq!(target_of("none", 0, 0), Err("tui.error.editor_no_body"));
}
