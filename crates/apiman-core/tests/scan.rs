//! The lazy scan and the access to single files (SC-006).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use apiman_core::collection::{Collection, IndexItem, ItemKind, PathAccess};
use apiman_core::protocol::ProtocolKind;

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn request(name: &str, seq: Option<u32>) -> String {
    let seq = seq.map_or(String::new(), |seq| format!("  seq: {seq}\n"));
    format!("info:\n  name: {name}\n  type: http\n{seq}\nhttp:\n  url: u\n")
}

fn scan(root: &Path) -> Collection {
    Collection::scan(root, &PathAccess::default()).unwrap()
}

fn names(items: &[IndexItem]) -> Vec<&str> {
    items.iter().map(|item| item.name.as_str()).collect()
}

#[test]
fn reads_no_bodies() {
    let directory = tempfile::tempdir().unwrap();
    let body = "      0123456789012345678901234567890123456789\n".repeat(400);
    for index in 0..500 {
        let text = format!(
            "info:\n  name: r{index}\n  type: http\n\nhttp:\n  body:\n    data: |\n{body}  : [ {{ not yaml\n"
        );
        write(directory.path(), &format!("r{index}.yml"), &text);
    }
    let collection = scan(directory.path());
    assert_eq!(collection.items().len(), 500);
    assert!(collection.items().iter().all(|item| item.error.is_none()));
    let error = collection.open(collection.items()[0].id).unwrap_err();
    assert_eq!(error.key(), "error.yaml.syntax");
}

/// The performance goal of the plan. Run it in a release build:
/// `cargo test --release -p apiman-core --test scan -- --ignored`
#[test]
#[ignore = "timing test for a release build"]
fn scans_500_large_files_in_less_than_100_ms() {
    let directory = tempfile::tempdir().unwrap();
    let line = "      0123456789012345678901234567890123456789\n";
    let body = line.repeat(200 * 1024 / line.len() + 1);
    for index in 0..500 {
        let text =
            format!("info:\n  name: r{index}\n  type: http\n\nhttp:\n  body:\n    data: |\n{body}");
        assert!(text.len() >= 200 * 1024);
        write(directory.path(), &format!("r{index}.yml"), &text);
    }
    let start = Instant::now();
    let collection = scan(directory.path());
    let elapsed = start.elapsed();
    assert_eq!(collection.items().len(), 500);
    assert!(elapsed < Duration::from_millis(100), "{elapsed:?}");
}

#[test]
fn scans_an_empty_directory() {
    let directory = tempfile::tempdir().unwrap();
    let collection = scan(directory.path());
    assert!(collection.items().is_empty());
    assert!(collection.warnings().is_empty());
    assert!(collection.defaults().unwrap().headers.is_empty());
    let missing = directory.path().join("none");
    assert!(Collection::scan(&missing, &PathAccess::default()).is_err());
}

#[test]
fn keeps_damaged_files_and_ignores_other_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "opencollection.yml",
        "opencollection: 1.0.0\ninfo:\n  name: Name\n",
    );
    write(root, "damaged.yml", "info: [\n");
    write(root, "no-type.yml", "info: {name: x}\n");
    write(root, "old.bru", "meta {}\n");
    write(root, ".apiman-abc.tmp", "info: {}\n");
    write(root, ".hidden.yml", &request("hidden", None));
    write(root, "node_modules/a.yml", &request("module", None));
    write(root, "environments/dev.yml", "name: dev\n");
    write(root, "sub/environments/a.yml", &request("nested", None));
    let collection = scan(root);
    assert_eq!(collection.name(), "Name");
    assert_eq!(names(collection.items()), ["damaged", "x", "sub"]);
    let damaged = &collection.items()[0];
    assert_eq!(damaged.error.as_ref().unwrap().key(), "error.yaml.syntax");
    assert!(collection.open(damaged.id).is_err());
    assert_eq!(
        collection.items()[1].error.as_ref().unwrap().key(),
        "error.yaml.invalid_field"
    );
    let nested = &collection.items()[2].children[0].children[0];
    assert_eq!(nested.path, Path::new("sub/environments/a.yml"));
}

#[test]
fn sorts_by_seq_and_then_by_file_name() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "a.yml", &request("none", None));
    write(root, "b.yml", &request("two-b", Some(2)));
    write(root, "c.yml", &request("one", Some(1)));
    write(root, "0.yml", &request("two-0", Some(2)));
    write(root, "z/folder.yml", "info:\n  name: first\n  seq: 0\n");
    write(root, "plain/r.yml", &request("in-plain", None));
    let collection = scan(root);
    let items = collection.items();
    assert_eq!(
        names(items),
        ["first", "one", "two-0", "two-b", "none", "plain"]
    );
    assert_eq!(items[0].kind, ItemKind::Folder);
    assert_eq!(items[1].protocol, Some(ProtocolKind::HTTP));
}

#[cfg(unix)]
#[test]
fn accepts_only_links_to_permitted_files() {
    use std::os::unix::fs::symlink;

    let base = tempfile::tempdir().unwrap();
    let root = base.path().join("collection");
    write(&root, "real.yml", &request("real", None));
    write(base.path(), "outside.yml", &request("outside", None));
    write(base.path(), "other/r.yml", &request("other", None));
    symlink(base.path().join("outside.yml"), root.join("out.yml")).unwrap();
    symlink(root.join("real.yml"), root.join("in.yml")).unwrap();
    symlink(base.path().join("other"), root.join("linked-dir")).unwrap();
    assert_eq!(names(scan(&root).items()), ["real", "real"]);

    let mut access = PathAccess::default();
    access.permit(base.path().join("outside.yml"));
    let collection = Collection::scan(&root, &access).unwrap();
    assert_eq!(names(collection.items()), ["real", "outside", "real"]);
}

#[test]
fn opens_and_unloads_documents() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "a.yml", &request("a", None));
    write(root, "b.yml", &request("b", None));
    let collection = scan(root);
    let [a, b] = [collection.items()[0].id, collection.items()[1].id];

    let first = collection.open(a).unwrap();
    assert!(Arc::ptr_eq(&first, &collection.open(a).unwrap()));
    collection.unload(a);
    assert!(!Arc::ptr_eq(&first, &collection.open(a).unwrap()));

    fs::remove_file(root.join("b.yml")).unwrap();
    assert_eq!(
        collection.open(b).unwrap_err().key(),
        "error.file.not_found"
    );
}

#[test]
fn reads_default_files_on_demand() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "opencollection.yml",
        "opencollection: 1.0.0\nconfig:\n  proxy:\n    disabled: true\n    config: {port: 1}\nrequest:\n  headers: [{name: a, value: b}]\n",
    );
    write(
        root,
        "one/folder.yml",
        "request:\n  variables: [{name: level, value: one}]\n",
    );
    write(root, "one/two/r.yml", &request("r", None));
    write(root, "bad/folder.yml", "info:\n  name: bad\nrequest: [\n");
    write(root, "bad/r.yml", &request("r", None));
    let collection = scan(root);
    assert!(collection.warnings().is_empty());

    let defaults = collection.defaults().unwrap();
    assert_eq!(defaults.headers[0].name, "a");
    assert!(!defaults.use_system_proxy);
    assert_eq!(
        collection.warnings()[0].key(),
        "warning.environment_option_unsupported"
    );

    let find = |name: &str| collection.items().iter().find(|i| i.name == name).unwrap();
    let nested = &find("one").children[0].children[0];
    let folders = collection.folder_defaults(nested.id).unwrap();
    // `two` has no `folder.yml`, so its defaults are empty.
    assert_eq!(folders.len(), 2);
    assert!(folders[0].variables.is_empty());
    assert_eq!(folders[1].variables[0].name, "level");

    let error = collection
        .folder_defaults(find("bad").children[0].id)
        .unwrap_err();
    assert_eq!(error.key(), "error.yaml.syntax");

    write(root, "opencollection.yml", "request: [\n");
    let error = scan(root).defaults().unwrap_err();
    assert_eq!(error.key(), "error.yaml.syntax");
}

#[test]
fn finds_environments_by_file_name() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(root, "environments/dev.yml", "name: Other\n");
    write(root, "environments/bad.yml", "variables: [\n");
    let collection = scan(root);
    assert_eq!(collection.environment("dev").unwrap().name, "Other");
    let key = |name: &str| collection.environment(name).unwrap_err().key();
    assert_eq!(key("bad"), "error.yaml.syntax");
    for name in ["Other", "none", "", "../environments/dev", "a\\b"] {
        assert_eq!(key(name), "error.environment.unknown", "{name}");
    }
}

#[test]
fn reads_files_with_a_byte_order_mark_and_windows_line_ends() {
    let directory = tempfile::tempdir().unwrap();
    let text = format!("\u{feff}{}", request("bom", Some(1)).replace('\n', "\r\n"));
    write(directory.path(), "a.yml", &text);
    let collection = scan(directory.path());
    let item = &collection.items()[0];
    assert_eq!((item.name.as_str(), &item.error), ("bom", &None));
    assert_eq!(collection.open(item.id).unwrap().model().name, "bom");
}
