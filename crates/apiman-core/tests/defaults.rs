//! The settings of a folder and a collection as a document (006, FR-001, FR-007, FR-008).

use std::fs;
use std::path::Path;

use apiman_core::collection::{
    Collection, DefaultsDocument, DefaultsOwner, PathAccess, WriteOptions, WriteOutcome,
};
use apiman_core::error::CoreError;
use apiman_core::yaml::Node;
use apiman_core::yaml::parse::parse;

const COLLECTION: &str = "\
opencollection: 1.0.0

info:
  name: Sample

request:
  headers:
    - name: X-A
      value: \"1\"

extensions:
  other:
    key: kept
";

const ALLOWED: WriteOptions = WriteOptions {
    allow_comment_loss: true,
    allow_overwrite: false,
};

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn scan(root: &Path) -> Collection {
    Collection::scan(root, &PathAccess::default()).unwrap()
}

fn auth() -> Node {
    let text = "type: oauth2\nflow: client_credentials\naccessTokenUrl: https://id.example/t\n\
        credentials: {clientId: app}\n";
    parse(text, Path::new("auth.yml")).unwrap().node
}

const AUTH_TEXT: &str = "  auth:
    type: oauth2
    flow: client_credentials
    accessTokenUrl: https://id.example/t
    credentials:
      clientId: app
";

fn folder(collection: &Collection) -> DefaultsDocument {
    let id = collection.items()[0].id;
    collection.open_defaults(DefaultsOwner::Folder(id)).unwrap()
}

fn read(root: &Path, name: &str) -> String {
    fs::read_to_string(root.join(name)).unwrap()
}

#[test]
fn a_save_changes_only_the_edited_section() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "opencollection.yml", COLLECTION);
    let collection = scan(directory.path());
    let mut document = collection.open_defaults(DefaultsOwner::Collection).unwrap();
    assert_eq!(document.name(), "Sample");
    assert_eq!(document.item(), Path::new(""));
    assert!(!document.is_modified());
    document.set_field("auth", Some(auth())).unwrap();
    assert!(document.is_modified());
    assert!(document.saved_field("auth").is_none());
    assert_eq!(
        document.field("auth.credentials.clientId"),
        Some(&Node::string("app"))
    );
    assert_eq!(document.defaults().unwrap().auth, Some(auth()));
    let outcome = document.save(WriteOptions::default()).unwrap();
    assert_eq!(outcome, WriteOutcome::Written);
    assert!(!document.is_modified());
    let expected = COLLECTION.replace("\nextensions:", &format!("{AUTH_TEXT}\nextensions:"));
    assert_eq!(read(directory.path(), "opencollection.yml"), expected);
    // A second save without a change does not access the file.
    let outcome = document.save(WriteOptions::default()).unwrap();
    assert_eq!(outcome, WriteOutcome::Unchanged);
}

#[test]
fn a_collection_prefix_and_the_section_are_one_write() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "opencollection.yml", COLLECTION);
    let collection = scan(directory.path());
    let mut document = collection.open_defaults(DefaultsOwner::Collection).unwrap();
    document.set_field("auth", Some(auth())).unwrap();
    document.set_token_prefix(Some("Token".into()));
    let none = WriteOptions::default();
    collection
        .save_with_prefix(Path::new(""), &mut document, none, none)
        .unwrap();
    assert!(!document.is_modified());
    let defaults = scan(directory.path()).defaults().unwrap();
    assert_eq!(defaults.token_prefixes["."], "Token");
    assert_eq!(defaults.auth, Some(auth()));
    assert!(read(directory.path(), "opencollection.yml").contains("key: kept"));
    // The fingerprint is the one of the new content.
    document.set_token_prefix(Some("Bearer".into()));
    document.save(none).unwrap();
    assert!(
        scan(directory.path())
            .defaults()
            .unwrap()
            .token_prefixes
            .is_empty()
    );
}

#[test]
fn a_missing_file_is_created_at_the_first_save() {
    let directory = tempfile::tempdir().unwrap();
    write(
        directory.path(),
        "users/a.yml",
        "info: {name: a, type: http}\n",
    );
    let collection = scan(directory.path());

    let mut document = folder(&collection);
    assert!(!document.is_modified());
    assert_eq!(
        document.save(WriteOptions::default()).unwrap(),
        WriteOutcome::Unchanged
    );
    assert!(!directory.path().join("users/folder.yml").exists());
    document.set_field("auth", Some(auth())).unwrap();
    document.save(WriteOptions::default()).unwrap();
    assert_eq!(
        read(directory.path(), "users/folder.yml"),
        format!("info:\n  name: users\n\nrequest:\n{AUTH_TEXT}")
    );

    let mut document = collection.open_defaults(DefaultsOwner::Collection).unwrap();
    document
        .set_field("auth", Some(Node::string("inherit")))
        .unwrap();
    // The settings of the collection create the file, so a prefix is possible.
    document.set_token_prefix(Some(String::new()));
    document.save(WriteOptions::default()).unwrap();
    let text = read(directory.path(), "opencollection.yml");
    assert!(
        text.starts_with("opencollection: 1.0.0\n\ninfo:\n  name: "),
        "{text}"
    );
    assert!(text.contains("request:\n  auth: inherit\n"), "{text}");
    assert!(text.contains("tokenPrefixes:\n        .: \"\"\n"), "{text}");
}

#[test]
fn a_folder_prefix_needs_the_collection_file() {
    let directory = tempfile::tempdir().unwrap();
    write(
        directory.path(),
        "users/a.yml",
        "info: {name: a, type: http}\n",
    );
    let collection = scan(directory.path());
    let mut document = folder(&collection);
    document.set_field("auth", Some(auth())).unwrap();
    document.set_token_prefix(Some("JWT".into()));
    let none = WriteOptions::default();
    let item = document.item().to_path_buf();
    let error = collection
        .save_with_prefix(&item, &mut document, none, none)
        .unwrap_err();
    assert_eq!(error, CoreError::PrefixNeedsCollection);
    assert!(!directory.path().join("users/folder.yml").exists());

    write(directory.path(), "opencollection.yml", COLLECTION);
    collection
        .save_with_prefix(&item, &mut document, none, none)
        .unwrap();
    let defaults = scan(directory.path()).defaults().unwrap();
    assert_eq!(defaults.token_prefixes["users"], "JWT");
    assert!(read(directory.path(), "users/folder.yml").contains("clientId: app"));
}

#[test]
fn comments_and_conflicts_stop_the_save() {
    let directory = tempfile::tempdir().unwrap();
    let text = "# a comment\ninfo:\n  name: Users\n";
    write(directory.path(), "users/folder.yml", text);
    write(
        directory.path(),
        "users/a.yml",
        "info: {name: a, type: http}\n",
    );
    let collection = scan(directory.path());
    let mut document = folder(&collection);
    assert_eq!(document.name(), "Users");
    document.set_field("auth", Some(auth())).unwrap();
    let error = document.save(WriteOptions::default()).unwrap_err();
    assert!(
        matches!(error, CoreError::CommentLoss { count: 1, .. }),
        "{error:?}"
    );
    assert_eq!(read(directory.path(), "users/folder.yml"), text);

    write(
        directory.path(),
        "users/folder.yml",
        "info:\n  name: Other\n",
    );
    let error = document.save(ALLOWED).unwrap_err();
    assert!(
        matches!(error, CoreError::WriteConflict { .. }),
        "{error:?}"
    );
    assert!(document.is_modified());
    document.discard_edits().unwrap();
    assert!(!document.is_modified());
    assert!(document.field("auth").is_none());
}

#[test]
fn an_incorrect_edit_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "opencollection.yml", COLLECTION);
    let collection = scan(directory.path());
    let mut document = collection.open_defaults(DefaultsOwner::Collection).unwrap();
    let error = document
        .set_field("headers", Some(Node::string("x")))
        .unwrap_err();
    assert_eq!(error.key(), "error.yaml.invalid_field");
    assert!(!document.is_modified());
    assert!(!format!("{document:?}").contains("X-A"));
}

#[test]
fn a_rebase_keeps_the_edits_on_the_new_content() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let file = root.join("f/folder.yml");
    std::fs::create_dir_all(root.join("f")).unwrap();
    std::fs::write(&file, "info: {name: Old}\nrequest: {auth: inherit}\n").unwrap();
    let open = || {
        let collection = Collection::scan(root, &PathAccess::default()).unwrap();
        let id = collection.items()[0].id;
        collection.open_defaults(DefaultsOwner::Folder(id)).unwrap()
    };
    let mut document = open();
    let auth = Node::Mapping(vec![("type".to_owned(), Node::string("bearer"))]);
    document.set_field("auth", Some(auth)).unwrap();
    document.set_token_prefix(Some("Token".to_owned()));
    std::fs::write(&file, "info: {name: New}\nrequest: {auth: inherit}\n").unwrap();
    document.rebase(open());
    assert_eq!(document.name(), "New");
    assert_eq!(document.token_prefix(), Some("Token"));
    assert!(document.is_modified());
    let kind = |document: &apiman_core::collection::DefaultsDocument| {
        document
            .field("auth.type")
            .and_then(|n| n.as_str().map(str::to_owned))
    };
    assert_eq!(kind(&document).as_deref(), Some("bearer"));
    document.discard_edits().unwrap();
    assert_eq!(
        document.field("auth").and_then(Node::as_str),
        Some("inherit")
    );
}
