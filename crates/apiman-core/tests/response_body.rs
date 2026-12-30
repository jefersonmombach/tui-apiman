//! SC-010: large bodies use a temporary file, and a drop deletes it.

use std::fs;
use std::io::Read;
use std::path::Path;

use apiman_core::response::{ResponseBody, ResponseBodyWriter};

const LIMIT: u64 = 1024;

fn body(directory: &Path, chunks: &[&[u8]]) -> ResponseBody {
    let mut writer = ResponseBodyWriter::new(LIMIT, Some(directory));
    for chunk in chunks {
        writer.write_chunk(chunk).unwrap();
    }
    writer.finish().unwrap()
}

fn read(body: &ResponseBody) -> Vec<u8> {
    let mut bytes = Vec::new();
    body.reader().unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}

fn files(directory: &Path) -> usize {
    fs::read_dir(directory).unwrap().count()
}

#[test]
fn a_body_at_the_limit_stays_in_ram() {
    let directory = tempfile::tempdir().unwrap();
    let body = body(directory.path(), &[&[7; LIMIT as usize]]);
    assert!(!body.is_on_disk());
    assert_eq!(body.len(), LIMIT);
    assert_eq!(body.bytes().unwrap().len() as u64, LIMIT);
    assert_eq!(read(&body), vec![7; LIMIT as usize]);
    assert_eq!(files(directory.path()), 0);
}

#[test]
fn one_byte_above_the_limit_moves_to_disk() {
    let directory = tempfile::tempdir().unwrap();
    let body = body(directory.path(), &[&[7; LIMIT as usize], &[8]]);
    assert!(body.is_on_disk());
    assert_eq!(body.len(), LIMIT + 1);
    assert!(body.bytes().is_none());
    assert_eq!(files(directory.path()), 1);
    let bytes = read(&body);
    assert_eq!(bytes.len() as u64, LIMIT + 1);
    assert_eq!(bytes.last(), Some(&8));
    // A second reader starts again at the first byte.
    assert_eq!(read(&body), bytes);
}

#[test]
fn many_chunks_keep_their_order() {
    let directory = tempfile::tempdir().unwrap();
    let chunks: Vec<Vec<u8>> = (0..=255).map(|n| vec![n; 100]).collect();
    let slices: Vec<&[u8]> = chunks.iter().map(Vec::as_slice).collect();
    let body = body(directory.path(), &slices);
    assert!(body.is_on_disk());
    assert_eq!(read(&body), chunks.concat());
}

#[test]
fn a_drop_deletes_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let body = body(directory.path(), &[&[0; 2 * LIMIT as usize]]);
    assert_eq!(files(directory.path()), 1);
    drop(body);
    assert_eq!(files(directory.path()), 0);
}

#[test]
fn a_dropped_writer_deletes_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let mut writer = ResponseBodyWriter::new(LIMIT, Some(directory.path()));
    writer.write_chunk(&[0; 2 * LIMIT as usize]).unwrap();
    drop(writer);
    assert_eq!(files(directory.path()), 0);
}

#[test]
fn a_missing_directory_gives_an_error() {
    let directory = tempfile::tempdir().unwrap();
    let mut writer = ResponseBodyWriter::new(0, Some(&directory.path().join("none")));
    let error = writer.write_chunk(b"x").unwrap_err();
    assert_eq!(error.key(), "error.file.not_found");
}

#[cfg(unix)]
#[test]
fn only_the_current_user_can_access_the_file() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let _body = body(directory.path(), &[&[0; 2 * LIMIT as usize]]);
    let file = fs::read_dir(directory.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
}
