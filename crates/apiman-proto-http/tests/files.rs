//! SC-013: upload files follow the path rules, and a rejected file sends no request.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use apiman_core::protocol::ProtocolExecutor;
use apiman_proto_http::HttpExecutor;
use support::{Canned, block_on, context, request, start};

/// A collection folder with a file, and a file next to it.
struct Tree {
    base: tempfile::TempDir,
}

impl Tree {
    fn new() -> Self {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir(base.path().join("collection")).unwrap();
        fs::write(base.path().join("collection/data.txt"), b"inside").unwrap();
        fs::write(base.path().join("outside.txt"), b"outside").unwrap();
        Self { base }
    }

    fn collection(&self) -> PathBuf {
        self.base.path().join("collection")
    }

    fn outside(&self) -> PathBuf {
        self.base.path().join("outside.txt")
    }
}

/// Sends a POST whose body is the given file, and returns the outcome.
async fn upload(
    executor: &HttpExecutor,
    url: &str,
    file: &str,
    collection: Option<&Path>,
) -> Result<u32, apiman_core::error::CoreError> {
    let text = format!(
        "method: POST\nurl: \"{url}\"\nbody:\n  type: file\n  data:\n    - filePath: {file}\n      contentType: text/plain\n      selected: true\n"
    );
    let model = request(&text);
    let response = executor.execute(&model, &context(collection)).await?;
    Ok(response.status)
}

#[test]
fn a_file_inside_the_collection_is_sent() {
    let tree = Tree::new();
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let status = upload(
            &HttpExecutor::new(),
            &mock.url("/"),
            "data.txt",
            Some(&tree.collection()),
        )
        .await
        .unwrap();
        assert_eq!(status, 200);
        let recorded = mock.requests().remove(0);
        assert_eq!(recorded.body, b"inside");
        assert_eq!(recorded.header("content-type"), Some("text/plain"));
    });
}

#[test]
fn parent_segments_and_outside_files_need_permission() {
    let tree = Tree::new();
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let error = upload(
            &HttpExecutor::new(),
            &mock.url("/"),
            "../outside.txt",
            Some(&tree.collection()),
        )
        .await
        .unwrap_err();
        assert_eq!(error.key(), "error.file.outside_collection");
        assert!(mock.requests().is_empty());

        let permitted = HttpExecutor::with_permitted_paths([tree.outside()]);
        let status = upload(
            &permitted,
            &mock.url("/"),
            "../outside.txt",
            Some(&tree.collection()),
        )
        .await
        .unwrap();
        assert_eq!(status, 200);
        assert_eq!(mock.requests()[0].body, b"outside");
    });
}

#[cfg(unix)]
#[test]
fn a_link_that_leaves_the_collection_is_refused() {
    let tree = Tree::new();
    std::os::unix::fs::symlink(tree.outside(), tree.collection().join("link.txt")).unwrap();
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let error = upload(
            &HttpExecutor::new(),
            &mock.url("/"),
            "link.txt",
            Some(&tree.collection()),
        )
        .await
        .unwrap_err();
        assert_eq!(error.key(), "error.file.outside_collection");
        assert!(mock.requests().is_empty());
    });
}

#[test]
fn a_missing_file_and_a_directory_send_no_request() {
    let tree = Tree::new();
    fs::create_dir(tree.collection().join("folder")).unwrap();
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let missing = upload(
            &HttpExecutor::new(),
            &mock.url("/"),
            "none.txt",
            Some(&tree.collection()),
        )
        .await
        .unwrap_err();
        assert_eq!(missing.key(), "error.file.not_found");

        let folder = upload(
            &HttpExecutor::new(),
            &mock.url("/"),
            "folder",
            Some(&tree.collection()),
        )
        .await
        .unwrap_err();
        assert_eq!(folder.key(), "error.http.not_a_file");
        assert!(mock.requests().is_empty());
    });
}

#[cfg(unix)]
#[test]
fn an_unreadable_file_sends_no_request() {
    use std::os::unix::fs::PermissionsExt;
    let tree = Tree::new();
    let locked = tree.collection().join("locked.txt");
    fs::write(&locked, b"secret").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // A process with root rights can still read the file, so the test does not apply then.
    if fs::File::open(&locked).is_ok() {
        return;
    }
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let error = upload(
            &HttpExecutor::new(),
            &mock.url("/"),
            "locked.txt",
            Some(&tree.collection()),
        )
        .await
        .unwrap_err();
        assert_eq!(error.key(), "error.io");
        assert!(mock.requests().is_empty());
    });
}

#[test]
fn without_a_collection_only_permitted_files_are_sent() {
    let tree = Tree::new();
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let error = upload(
            &HttpExecutor::new(),
            &mock.url("/"),
            &tree.outside().display().to_string(),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.key(), "error.file.outside_collection");
        assert!(mock.requests().is_empty());

        let permitted = HttpExecutor::with_permitted_paths([tree.base.path().to_path_buf()]);
        let status = upload(
            &permitted,
            &mock.url("/"),
            &tree.outside().display().to_string(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(status, 200);
    });
}

#[test]
fn a_file_in_the_working_directory_needs_permission_without_a_collection() {
    // Cargo runs the tests in the crate folder, which contains Cargo.toml.
    block_on(async {
        let mock = start(|_| Canned::new(200, "ok")).await;
        let error = upload(&HttpExecutor::new(), &mock.url("/"), "Cargo.toml", None)
            .await
            .unwrap_err();
        assert_eq!(error.key(), "error.file.outside_collection");
        assert!(mock.requests().is_empty());
    });
}
