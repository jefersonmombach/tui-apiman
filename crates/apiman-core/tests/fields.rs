//! Field access of a request document (R5, FR-062, FR-111).

use std::fs;

use apiman_core::collection::{Collection, PathAccess, RequestDocument, WriteOptions};
use apiman_core::protocol::ProtocolKind;
use apiman_core::request::RequestModel;
use apiman_core::yaml::Node;

const FILE: &str = "\
info:
  name: a
  type: http

http:
  method: GET
  url: https://example.test
  headers:
    - name: X-Trace
      value: one
settings:
  timeout: 5
";

const VARIANTS: &str = "\
info:
  name: b
  type: http

http:
  method: POST
  url: https://example.test
  body:
    - body:
        type: json
        data: '{}'
    - selected: true
      body:
        type: text
        data: hello
";

fn open(text: &str) -> (tempfile::TempDir, RequestDocument) {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("a.yml"), text).unwrap();
    let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
    let document = collection.open(collection.items()[0].id).unwrap();
    (directory, (*document).clone())
}

fn text(value: &str) -> Option<Node> {
    Some(Node::string(value))
}

#[test]
fn reads_protocol_header_and_settings_values() {
    let (_directory, document) = open(FILE);
    assert_eq!(document.field("method"), Some(&Node::plain("GET")));
    assert_eq!(document.field("timeout"), None);
    assert_eq!(document.field("settings.timeout"), Some(&Node::plain("5")));
    assert_eq!(
        document
            .field("headers")
            .and_then(Node::as_sequence)
            .map(<[Node]>::len),
        Some(1)
    );
    assert!(!document.is_modified());
}

#[test]
fn changes_adds_and_removes_values() {
    let (_directory, mut document) = open(FILE);
    document.set_field("method", text("PUT")).unwrap();
    assert_eq!(document.field("method"), Some(&Node::string("PUT")));
    assert_eq!(document.model().protocol, ProtocolKind::HTTP);

    document.set_field("auth.type", text("basic")).unwrap();
    assert_eq!(document.field("auth.type"), Some(&Node::string("basic")));

    document.set_field("auth.type", None).unwrap();
    assert_eq!(document.field("auth.type"), None);

    document
        .set_field("settings.timeout", Some(Node::plain("9")))
        .unwrap();
    assert_eq!(document.field("settings.timeout"), Some(&Node::plain("9")));
    assert!(document.is_modified());
}

#[test]
fn a_list_of_variants_uses_the_selected_variant() {
    let (_directory, mut document) = open(VARIANTS);
    assert_eq!(document.field("body.type"), Some(&Node::plain("text")));

    document.set_field("body.data", text("changed")).unwrap();
    assert_eq!(document.field("body.data"), Some(&Node::string("changed")));
    let body = document.tree().get("http").unwrap().get("body").unwrap();
    let variants = body.as_sequence().unwrap();
    assert_eq!(
        variants[0].get("body").unwrap().get("data"),
        Some(&Node::string("{}")),
        "the unselected variant keeps its value"
    );
}

#[test]
fn a_list_of_variants_without_selection_uses_the_first_variant() {
    let text = VARIANTS.replace("    - selected: true\n      body:", "    - body:");
    let (_directory, document) = open(&text);
    assert_eq!(document.field("body.type"), Some(&Node::plain("json")));
}

#[test]
fn an_invalid_value_gives_an_error_and_changes_nothing() {
    let (_directory, mut document) = open(FILE);
    let before = document.tree().clone();
    let result = document.set_field("settings.timeout", Some(Node::mapping()));
    assert!(result.is_err());
    assert_eq!(*document.tree(), before);
    assert!(!document.is_modified());
}

#[test]
fn a_second_change_back_to_the_saved_value_is_not_a_modification() {
    let (_directory, mut document) = open(FILE);
    document.set_field("method", text("PUT")).unwrap();
    assert!(document.is_modified());
    document.set_field("method", text("GET")).unwrap();
    assert!(!document.is_modified());
}

#[test]
fn saved_field_reads_the_saved_file() {
    let (_directory, mut document) = open(FILE);
    assert_eq!(document.saved_field("method"), Some(&Node::plain("GET")));
    document.set_field("method", text("PUT")).unwrap();
    assert_eq!(document.saved_field("method"), Some(&Node::plain("GET")));
    assert_eq!(document.field("method"), Some(&Node::string("PUT")));
}

#[test]
fn a_new_document_has_no_saved_field() {
    let model = RequestModel::new("fresh", ProtocolKind::HTTP);
    let mut document = RequestDocument::new("fresh.yml".into(), model);
    assert_eq!(document.saved_field("method"), None);
    assert!(document.is_modified());
    document.set_field("method", text("GET")).unwrap();
    assert_eq!(document.saved_field("method"), None);
}

#[test]
fn a_save_after_one_change_keeps_every_other_line() {
    let file = format!("custom: keep\n{FILE}");
    let (directory, mut document) = open(&file);
    let path = directory.path().join("a.yml");

    // The first save writes the canonical form of the file. Later saves keep its lines.
    document
        .set_field("url", text("https://example.test/a"))
        .unwrap();
    document.save(WriteOptions::default()).unwrap();
    let canonical = fs::read_to_string(&path).unwrap();
    assert!(canonical.contains("custom: keep"));

    document.set_field("method", text("PUT")).unwrap();
    document.save(WriteOptions::default()).unwrap();
    let written = fs::read_to_string(&path).unwrap();
    assert_eq!(written, canonical.replacen("method: GET", "method: PUT", 1));
    assert!(!document.is_modified());
    assert_eq!(document.saved_field("method"), Some(&Node::string("PUT")));
}
