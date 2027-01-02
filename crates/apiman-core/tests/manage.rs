//! Create, rename, and delete of requests and folders (FR-095 to FR-100, R6).

use std::fs;
use std::path::{Path, PathBuf};

use apiman_core::collection::{
    Collection, ItemKind, PathAccess, RequestDocument, WriteOptions, file_stem,
};
use apiman_core::error::CoreError;
use apiman_core::protocol::ProtocolKind;
use apiman_core::request::RequestModel;
use apiman_core::yaml::Node;

const REQUEST: &str = "\
info:
  name: Get user
  type: http
  seq: 2
  owner: team-a

http:
  method: GET
  url: https://example.test/users/1
";

fn root_with(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Sample\n",
    )
    .unwrap();
    for (path, text) in files {
        let full = dir.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }
    dir
}

fn scan(root: &Path) -> Collection {
    Collection::scan(root, &PathAccess::default()).unwrap()
}

/// Every file of a tree, with its content, sorted by path.
fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push((path.clone(), fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out.sort();
    out
}

fn id_of(collection: &Collection, path: &str) -> apiman_core::collection::ItemId {
    fn find(
        items: &[apiman_core::collection::IndexItem],
        path: &Path,
    ) -> Option<apiman_core::collection::ItemId> {
        items.iter().find_map(|item| {
            if item.path == path {
                Some(item.id)
            } else {
                find(&item.children, path)
            }
        })
    }
    find(collection.items(), Path::new(path)).unwrap()
}

fn seq_of(collection: &Collection, path: &str) -> Option<f64> {
    let id = id_of(collection, path);
    fn find(
        items: &[apiman_core::collection::IndexItem],
        id: apiman_core::collection::ItemId,
    ) -> Option<Option<f64>> {
        items.iter().find_map(|item| {
            if item.id == id {
                Some(item.seq)
            } else {
                find(&item.children, id)
            }
        })
    }
    find(collection.items(), id).unwrap()
}

#[test]
fn file_stems_follow_the_naming_rules() {
    assert_eq!(file_stem("Get user").unwrap(), "Get user");
    assert_eq!(file_stem("a/b:c*d").unwrap(), "a-b-c-d");
    assert_eq!(file_stem("  spaced  ").unwrap(), "spaced");
    assert_eq!(file_stem("trailing dots..").unwrap(), "trailing dots");
    assert_eq!(file_stem("CON").unwrap(), "CON-");
    assert_eq!(file_stem("nul.txt").unwrap(), "nul.txt-");
    assert_eq!(file_stem("folder").unwrap(), "folder-");
    assert_eq!(file_stem("environments").unwrap(), "environments-");
    assert_eq!(file_stem("日本語").unwrap(), "日本語");
    assert_eq!(file_stem("tab\tname").unwrap(), "tab-name");
    for bad in ["", "   ", ".", "..", "..."] {
        assert_eq!(file_stem(bad), Err(CoreError::InvalidName), "{bad:?}");
    }
}

#[test]
fn a_new_request_in_the_root_gets_the_next_sequence_number() {
    let dir = root_with(&[
        ("a.yml", REQUEST),
        ("b.yml", &REQUEST.replace("seq: 2", "seq: 7")),
    ]);
    let collection = scan(dir.path());
    let before = snapshot(dir.path());
    let path = collection
        .create_request(None, "New one", &ProtocolKind::HTTP)
        .unwrap();
    assert_eq!(path, PathBuf::from("New one.yml"));

    let after = snapshot(dir.path());
    let changed: Vec<_> = after
        .iter()
        .filter(|entry| !before.contains(entry))
        .collect();
    assert_eq!(changed.len(), 1, "only the new file changes");
    let scanned = scan(dir.path());
    assert_eq!(seq_of(&scanned, "New one.yml"), Some(8.0));
}

#[test]
fn a_new_request_without_sequence_numbers_in_a_mixed_folder_has_none() {
    let no_seq = REQUEST.replace("  seq: 2\n", "");
    let dir = root_with(&[
        ("folder/a.yml", REQUEST),
        ("folder/b.yml", &no_seq),
        ("folder/folder.yml", "info:\n  name: F\n"),
    ]);
    let collection = scan(dir.path());
    let folder = id_of(&collection, "folder");
    let path = collection
        .create_request(Some(folder), "Fresh", &ProtocolKind::HTTP)
        .unwrap();
    assert_eq!(path, PathBuf::from("folder/Fresh.yml"));
    assert_eq!(seq_of(&scan(dir.path()), "folder/Fresh.yml"), None);
}

#[test]
fn an_empty_folder_gives_the_first_request_sequence_one() {
    let dir = root_with(&[("empty/folder.yml", "info:\n  name: E\n")]);
    let collection = scan(dir.path());
    let folder = id_of(&collection, "empty");
    collection
        .create_request(Some(folder), "First", &ProtocolKind::HTTP)
        .unwrap();
    assert_eq!(seq_of(&scan(dir.path()), "empty/First.yml"), Some(1.0));
}

#[test]
fn a_new_request_is_accepted_by_the_loader_and_keeps_its_name() {
    let dir = root_with(&[]);
    let collection = scan(dir.path());
    collection
        .create_request(None, "Name / with slash", &ProtocolKind::HTTP)
        .unwrap();
    let scanned = scan(dir.path());
    let item = scanned
        .items()
        .iter()
        .find(|item| item.kind == ItemKind::Request)
        .unwrap();
    assert_eq!(item.name, "Name / with slash");
    assert!(item.error.is_none());
    assert!(scanned.open(item.id).is_ok());
}

#[test]
fn a_name_in_use_is_refused_in_any_letter_case() {
    let dir = root_with(&[("Users.yml", REQUEST), ("folder/x.yml", REQUEST)]);
    let collection = scan(dir.path());
    let error = collection
        .create_request(None, "users", &ProtocolKind::HTTP)
        .unwrap_err();
    assert!(matches!(error, CoreError::NameInUse { .. }), "{error:?}");
    let folder = collection.create_folder(None, "Docs").unwrap();
    assert_eq!(folder, PathBuf::from("Docs"));
    let error = collection.create_folder(None, "docs").unwrap_err();
    assert!(matches!(error, CoreError::NameInUse { .. }));
}

#[test]
fn a_folder_gets_its_name_file_and_is_never_replaced() {
    let dir = root_with(&[]);
    let collection = scan(dir.path());
    collection.create_folder(None, "Auth").unwrap();
    let text = fs::read_to_string(dir.path().join("Auth/folder.yml")).unwrap();
    assert!(text.contains("name: Auth"), "{text}");
    let error = collection.create_folder(None, "Auth").unwrap_err();
    assert!(matches!(error, CoreError::NameInUse { .. }));
    assert_eq!(
        fs::read_to_string(dir.path().join("Auth/folder.yml")).unwrap(),
        text
    );
}

#[test]
fn an_invalid_name_is_refused_before_any_write() {
    let dir = root_with(&[]);
    let before = snapshot(dir.path());
    let collection = scan(dir.path());
    assert_eq!(
        collection.create_request(None, "  ", &ProtocolKind::HTTP),
        Err(CoreError::InvalidName)
    );
    assert_eq!(
        collection.create_folder(None, ""),
        Err(CoreError::InvalidName)
    );
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn a_rename_keeps_unknown_fields_and_updates_the_name() {
    let dir = root_with(&[("get.yml", REQUEST)]);
    let collection = scan(dir.path());
    let id = id_of(&collection, "get.yml");
    let new_path = collection
        .rename(
            id,
            "Fetch user",
            WriteOptions::default(),
            WriteOptions::default(),
        )
        .unwrap();
    assert_eq!(new_path, PathBuf::from("Fetch user.yml"));
    assert!(!dir.path().join("get.yml").exists());
    let text = fs::read_to_string(dir.path().join("Fetch user.yml")).unwrap();
    assert!(text.contains("name: Fetch user"), "{text}");
    assert!(
        text.contains("owner: team-a"),
        "unknown field lost:\n{text}"
    );
}

#[test]
fn a_rename_with_comments_needs_the_comment_permission() {
    let with_comment = REQUEST.replace("  seq: 2", "  seq: 2 # keep me");
    let dir = root_with(&[("get.yml", &with_comment)]);
    let collection = scan(dir.path());
    let id = id_of(&collection, "get.yml");
    let error = collection
        .rename(
            id,
            "Other",
            WriteOptions::default(),
            WriteOptions::default(),
        )
        .unwrap_err();
    assert!(matches!(error, CoreError::CommentLoss { .. }), "{error:?}");
    assert!(dir.path().join("get.yml").exists());
    let allowed = WriteOptions {
        allow_comment_loss: true,
        allow_overwrite: false,
    };
    collection
        .rename(id, "Other", allowed, WriteOptions::default())
        .unwrap();
    assert!(dir.path().join("Other.yml").exists());
}

#[test]
fn a_rename_to_a_name_in_use_is_refused_and_the_old_item_stays() {
    let dir = root_with(&[("a.yml", REQUEST), ("b.yml", REQUEST)]);
    let collection = scan(dir.path());
    let id = id_of(&collection, "a.yml");
    let error = collection
        .rename(
            id,
            "B",
            WriteOptions {
                allow_overwrite: true,
                allow_comment_loss: false,
            },
            WriteOptions::default(),
        )
        .unwrap_err();
    assert!(matches!(error, CoreError::NameInUse { .. }), "{error:?}");
    assert_eq!(
        fs::read_to_string(dir.path().join("a.yml")).unwrap(),
        REQUEST
    );
}

#[test]
fn a_case_only_rename_is_one_change() {
    let dir = root_with(&[("notes.yml", REQUEST)]);
    let collection = scan(dir.path());
    let id = id_of(&collection, "notes.yml");
    collection
        .rename(
            id,
            "Notes",
            WriteOptions::default(),
            WriteOptions::default(),
        )
        .unwrap();
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".yml"))
        .collect();
    assert!(names.contains(&"Notes.yml".to_owned()), "{names:?}");
    assert!(!names.contains(&"notes.yml".to_owned()), "{names:?}");
}

#[test]
fn a_folder_rename_without_a_name_file_keeps_the_name() {
    let dir = root_with(&[("old/a.yml", REQUEST)]);
    let collection = scan(dir.path());
    let id = id_of(&collection, "old");
    let new_path = collection
        .rename(
            id,
            "Renamed folder",
            WriteOptions::default(),
            WriteOptions::default(),
        )
        .unwrap();
    assert_eq!(new_path, PathBuf::from("Renamed folder"));
    assert!(dir.path().join("Renamed folder/a.yml").exists());
    // The directory name is the name, so no name file is created.
    assert!(!dir.path().join("Renamed folder/folder.yml").exists());
}

#[test]
fn a_folder_rename_with_a_name_file_updates_it() {
    let dir = root_with(&[
        ("old/folder.yml", "info:\n  name: Old\n  owner: x\n"),
        ("old/a.yml", REQUEST),
    ]);
    let collection = scan(dir.path());
    let id = id_of(&collection, "old");
    collection
        .rename(id, "New", WriteOptions::default(), WriteOptions::default())
        .unwrap();
    let text = fs::read_to_string(dir.path().join("New/folder.yml")).unwrap();
    assert!(
        text.contains("name: New") && text.contains("owner: x"),
        "{text}"
    );
}

#[test]
fn a_delete_preview_counts_requests_and_other_files() {
    let dir = root_with(&[
        ("tree/folder.yml", "info:\n  name: T\n"),
        ("tree/a.yml", REQUEST),
        ("tree/sub/b.yml", REQUEST),
        ("tree/sub/readme.txt", "text"),
    ]);
    let collection = scan(dir.path());
    let id = id_of(&collection, "tree");
    let preview = collection.delete_preview(id).unwrap();
    assert_eq!(preview.requests, 2);
    assert_eq!(preview.other_files, 2);
    collection.delete(id, WriteOptions::default()).unwrap();
    assert!(!dir.path().join("tree").exists());
}

#[test]
fn a_delete_of_a_request_removes_only_that_file() {
    let dir = root_with(&[("a.yml", REQUEST), ("b.yml", REQUEST)]);
    let collection = scan(dir.path());
    collection
        .delete(id_of(&collection, "a.yml"), WriteOptions::default())
        .unwrap();
    assert!(!dir.path().join("a.yml").exists());
    assert!(dir.path().join("b.yml").exists());
}

#[cfg(unix)]
mod links {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_delete_of_a_link_inside_keeps_its_target() {
        let dir = root_with(&[("target.yml", REQUEST)]);
        symlink(dir.path().join("target.yml"), dir.path().join("link.yml")).unwrap();
        let collection = scan(dir.path());
        let id = id_of(&collection, "link.yml");
        collection.delete(id, WriteOptions::default()).unwrap();
        assert!(!dir.path().join("link.yml").is_symlink());
        assert!(dir.path().join("target.yml").exists());
    }

    #[test]
    fn a_link_to_outside_is_not_indexed_so_no_operation_reaches_it() {
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("target.yml"), REQUEST).unwrap();
        let dir = root_with(&[]);
        symlink(
            outside.path().join("target.yml"),
            dir.path().join("link.yml"),
        )
        .unwrap();
        symlink(outside.path(), dir.path().join("escape")).unwrap();
        let collection = scan(dir.path());
        assert!(
            collection
                .items()
                .iter()
                .all(|item| item.path != Path::new("link.yml"))
        );
        assert!(
            collection
                .items()
                .iter()
                .all(|item| item.path != Path::new("escape"))
        );
        // Nothing was written or removed outside the collection.
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
        assert_eq!(
            fs::read_to_string(outside.path().join("target.yml")).unwrap(),
            REQUEST
        );
    }
}

#[test]
fn a_rebase_keeps_the_unsaved_edits_and_the_new_location() {
    let dir = root_with(&[]);
    let model = RequestModel::new("Draft", ProtocolKind::HTTP);
    let mut document = RequestDocument::new(dir.path().join("Draft.yml"), model);
    document
        .set_field("settings.timeout", Some(Node::plain("9")))
        .unwrap();
    assert!(document.is_modified());
    document.rebase(
        dir.path().join("Renamed.yml"),
        "Renamed",
        apiman_core::collection::write::Fingerprint::Absent,
    );
    assert_eq!(document.path(), dir.path().join("Renamed.yml"));
    assert_eq!(document.model().name, "Renamed");
    assert!(document.is_modified(), "the unsaved edit stays");
}

#[test]
fn a_new_collection_has_the_name_of_its_directory() {
    let base = tempfile::tempdir().unwrap();
    for name in ["Sample", "123", "true", "a # b", "São Paulo", "- x"] {
        let directory = base.path().join(name);
        Collection::create(&directory).unwrap();
        let collection = scan(&directory);
        assert_eq!(collection.name(), name);
        assert!(collection.has_file());
        assert!(collection.items().is_empty());
        // The new collection accepts a request at once.
        collection
            .create_request(None, "One", &ProtocolKind::HTTP)
            .unwrap();
    }
}

#[test]
fn a_directory_with_files_becomes_a_collection_and_keeps_them() {
    let base = tempfile::tempdir().unwrap();
    fs::write(base.path().join("one.yml"), REQUEST).unwrap();
    assert!(!scan(base.path()).has_file());
    Collection::create(base.path()).unwrap();
    assert_eq!(scan(base.path()).items().len(), 1);
    assert_eq!(
        fs::read_to_string(base.path().join("one.yml")).unwrap(),
        REQUEST
    );
    let before = snapshot(base.path());
    let error = Collection::create(base.path()).unwrap_err();
    assert!(matches!(error, CoreError::NameInUse { .. }));
    assert_eq!(snapshot(base.path()), before);
}

#[test]
fn a_collection_below_a_missing_directory_is_refused() {
    let base = tempfile::tempdir().unwrap();
    let before = snapshot(base.path());
    let error = Collection::create(&base.path().join("no/such")).unwrap_err();
    assert!(matches!(error, CoreError::NotFound { .. }), "{error:?}");
    assert_eq!(snapshot(base.path()), before);
}

const PREFIXES: &str = "\
info:
  name: Sample

extensions:
  tui-apiman:
    oauth2:
      tokenPrefixes:
        .: Top
        a.yml: One
        users: Two
        users/b.yml: Three
        users2: Four
";

fn prefixes(dir: &Path) -> Vec<(String, String)> {
    let defaults = scan(dir).defaults().unwrap();
    defaults.token_prefixes.clone().into_iter().collect()
}

fn with_prefixes() -> tempfile::TempDir {
    let dir = root_with(&[
        ("a.yml", REQUEST),
        ("users/b.yml", REQUEST),
        ("users2/c.yml", REQUEST),
    ]);
    fs::write(dir.path().join("opencollection.yml"), PREFIXES).unwrap();
    dir
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

/// The prefixes follow a renamed item and go with a deleted one (006, FR-008).
#[test]
fn token_prefixes_follow_a_rename_and_a_delete() {
    let options = WriteOptions::default();
    let dir = with_prefixes();
    let collection = scan(dir.path());
    let id = id_of(&collection, "a.yml");
    collection.rename(id, "z", options, options).unwrap();
    let id = id_of(&collection, "users");
    collection.rename(id, "people", options, options).unwrap();
    assert_eq!(
        prefixes(dir.path()),
        pairs(&[
            (".", "Top"),
            ("people", "Two"),
            ("people/b.yml", "Three"),
            ("users2", "Four"),
            ("z.yml", "One"),
        ])
    );

    let collection = scan(dir.path());
    let id = id_of(&collection, "people");
    collection.delete(id, options).unwrap();
    let id = id_of(&collection, "z.yml");
    collection.delete(id, options).unwrap();
    assert_eq!(
        prefixes(dir.path()),
        pairs(&[(".", "Top"), ("users2", "Four")])
    );
}

#[test]
fn a_rename_and_a_delete_without_a_prefix_do_not_write_the_collection_file() {
    // The comment would be lost in a write, and a write without permission would be an error.
    let text = format!("# a comment\n{PREFIXES}");
    let dir = with_prefixes();
    fs::write(dir.path().join("opencollection.yml"), &text).unwrap();
    let collection = scan(dir.path());
    let options = WriteOptions::default();
    let id = id_of(&collection, "users2/c.yml");
    collection.rename(id, "d", options, options).unwrap();
    let collection = scan(dir.path());
    let id = id_of(&collection, "users2/d.yml");
    collection.delete(id, options).unwrap();
    let after = fs::read_to_string(dir.path().join("opencollection.yml")).unwrap();
    assert_eq!(after, text);
}

#[test]
fn a_comment_in_the_collection_file_stops_a_rename_and_a_delete_first() {
    let dir = with_prefixes();
    let text = format!("# a comment\n{PREFIXES}");
    fs::write(dir.path().join("opencollection.yml"), text).unwrap();
    let before = snapshot(dir.path());
    let collection = scan(dir.path());
    let none = WriteOptions::default();
    let allowed = WriteOptions {
        allow_comment_loss: true,
        allow_overwrite: false,
    };
    for path in ["a.yml", "users"] {
        let id = id_of(&collection, path);
        // The permission for the file of the item is not a permission for the collection file.
        for error in [
            collection.rename(id, "new", allowed, none).unwrap_err(),
            collection.delete(id, none).unwrap_err(),
        ] {
            let CoreError::CommentLoss { path, count: 1 } = error else {
                panic!("{error:?}");
            };
            assert!(path.ends_with("opencollection.yml"));
        }
        assert_eq!(snapshot(dir.path()), before);
    }
    let id = id_of(&collection, "a.yml");
    collection.rename(id, "new", none, allowed).unwrap();
    let id = id_of(&collection, "users");
    collection.delete(id, allowed).unwrap();
    assert_eq!(
        prefixes(dir.path()),
        pairs(&[(".", "Top"), ("new.yml", "One"), ("users2", "Four")])
    );
}
