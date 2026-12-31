//! The external editor with small editor scripts, for Unix only (R12, FR-016, FR-017, SC-005). Each
//! script takes the file as its argument, as an editor does.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

use apiman_tui::external_editor::{EditorError, edit};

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
        let back = edit(sample, "txt", &command, &tmp).unwrap();
        assert_eq!(back, sample);
    }
    assert_eq!(entries(&tmp), 0, "every directory is removed");
}

#[test]
fn a_change_of_the_editor_comes_back() {
    let work = tempfile::tempdir().unwrap();
    let tmp = work.path().join("tmp");
    let command = script(work.path(), "upper.sh", "printf 'changed' > \"$1\"");
    assert_eq!(edit("before", "txt", &command, &tmp).unwrap(), "changed");
    assert_eq!(entries(&tmp), 0);
}

#[test]
fn an_error_code_gives_an_error_and_the_directory_is_removed() {
    let work = tempfile::tempdir().unwrap();
    let tmp = work.path().join("tmp");
    let command = script(work.path(), "fail.sh", "printf 'x' > \"$1\"; exit 3");
    assert_eq!(
        edit("old", "txt", &command, &tmp),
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
        edit("old", "txt", &command, &tmp),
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
    let error = edit("old", "txt", &command, &tmp).unwrap_err();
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
    assert_eq!(edit("{}", "json", &command, &tmp).unwrap(), "json");
    assert_eq!(edit("{}", "txt", &command, &tmp).unwrap(), "other");
}
