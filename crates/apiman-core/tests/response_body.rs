//! SC-010: large bodies use a temporary file, and a drop deletes it.

use std::fs;
use std::io::Read;
use std::path::Path;

use apiman_core::error::CoreError;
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

fn read_all_at(body: &ResponseBody, step: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut offset = 0u64;
    let mut buffer = vec![0u8; step];
    loop {
        let count = body.read_at(offset, &mut buffer).unwrap();
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..count]);
        offset += count as u64;
    }
    bytes
}

#[test]
fn read_at_gives_the_same_bytes_in_ram_and_on_disk() {
    let directory = tempfile::tempdir().unwrap();
    let data: Vec<u8> = (0..=255u8).cycle().take(LIMIT as usize).collect();
    let in_ram = body(directory.path(), &[&data]);
    assert!(!in_ram.is_on_disk());
    let on_disk = body(directory.path(), &[&data, &[1, 2, 3]]);
    assert!(on_disk.is_on_disk());

    assert_eq!(read_all_at(&in_ram, 100), data);
    let mut expected = data.clone();
    expected.extend([1, 2, 3]);
    assert_eq!(read_all_at(&on_disk, 100), expected);
    // A read that starts inside the body and crosses the end gives the rest.
    let mut buffer = [0u8; 10];
    assert_eq!(on_disk.read_at(LIMIT - 2, &mut buffer).unwrap(), 5);
    assert_eq!(
        &buffer[..5],
        &[(LIMIT - 2) as u8, (LIMIT - 1) as u8, 1, 2, 3]
    );
}

#[test]
fn read_at_at_the_end_and_after_it_gives_zero() {
    let directory = tempfile::tempdir().unwrap();
    let in_ram = body(directory.path(), &[b"abc"]);
    let on_disk = body(directory.path(), &[&[0; 2 * LIMIT as usize]]);
    let mut buffer = [0u8; 4];
    for body in [&in_ram, &on_disk] {
        assert_eq!(body.read_at(body.len(), &mut buffer).unwrap(), 0);
        assert_eq!(body.read_at(body.len() + 100, &mut buffer).unwrap(), 0);
    }
    assert_eq!(in_ram.read_at(2, &mut buffer).unwrap(), 1);
    assert_eq!(buffer[0], b'c');
}

#[test]
fn read_at_an_empty_body_and_an_empty_buffer_give_zero() {
    let directory = tempfile::tempdir().unwrap();
    let empty = body(directory.path(), &[]);
    assert!(empty.is_empty());
    assert_eq!(empty.read_at(0, &mut [0u8; 8]).unwrap(), 0);
    let text = body(directory.path(), &[b"abc"]);
    assert_eq!(text.read_at(0, &mut []).unwrap(), 0);
}

#[test]
fn read_at_reads_the_whole_body_in_small_steps() {
    let directory = tempfile::tempdir().unwrap();
    let chunks: Vec<Vec<u8>> = (0..40).map(|n| vec![n as u8; 97]).collect();
    let slices: Vec<&[u8]> = chunks.iter().map(Vec::as_slice).collect();
    let on_disk = body(directory.path(), &slices);
    assert!(on_disk.is_on_disk());
    assert_eq!(read_all_at(&on_disk, 1), chunks.concat());
    assert_eq!(read_all_at(&on_disk, 4096), chunks.concat());
}

#[test]
fn a_body_that_is_gone_gives_an_error() {
    let directory = tempfile::tempdir().unwrap();
    let on_disk = body(directory.path(), &[&[0; 2 * LIMIT as usize]]);
    fs::remove_dir_all(directory.path()).unwrap();
    let error = on_disk.read_at(0, &mut [0u8; 8]).unwrap_err();
    assert_eq!(error.key(), "error.file.not_found");
}

#[cfg(target_os = "linux")]
#[test]
fn a_hundred_bodies_on_disk_keep_no_open_file() {
    // Other tests run in parallel in this process, so only the descriptors that point into this
    // test's own directory are counted.
    fn open_files_in(directory: &Path) -> usize {
        fs::read_dir("/proc/self/fd")
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| fs::read_link(entry.path()).ok())
            .filter(|target| target.starts_with(directory))
            .count()
    }
    let directory = tempfile::tempdir().unwrap();
    let bodies: Vec<ResponseBody> = (0..100)
        .map(|_| body(directory.path(), &[&[0; 2 * LIMIT as usize]]))
        .collect();
    assert!(bodies.iter().all(ResponseBody::is_on_disk));
    assert_eq!(files(directory.path()), 100);
    assert_eq!(
        open_files_in(directory.path()),
        0,
        "a body on disk keeps a file open"
    );
    drop(bodies);
    assert_eq!(files(directory.path()), 0);
}

#[test]
fn a_body_above_the_body_limit_gives_an_error_and_no_file() {
    let directory = tempfile::tempdir().unwrap();
    // The RAM limit is lower than the body limit, and the chunk goes above both limits.
    for ram_limit in [10, LIMIT, LIMIT * 4] {
        let mut writer =
            ResponseBodyWriter::new(ram_limit, Some(directory.path())).with_body_limit(Some(LIMIT));
        writer.write_chunk(&[7; 10]).unwrap();
        let error = writer.write_chunk(&[7; LIMIT as usize]).unwrap_err();
        assert_eq!(error, CoreError::BodyTooLarge { limit: LIMIT });
        assert_eq!(files(directory.path()), 0, "{ram_limit}");
    }
}

#[test]
fn a_body_at_the_body_limit_is_complete() {
    let directory = tempfile::tempdir().unwrap();
    let mut writer =
        ResponseBodyWriter::new(LIMIT, Some(directory.path())).with_body_limit(Some(LIMIT));
    writer.write_chunk(&[7; LIMIT as usize]).unwrap();
    assert_eq!(writer.finish().unwrap().len(), LIMIT);
}
