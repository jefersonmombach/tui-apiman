//! Atomic writes, conflicts, comments, and secrets (SC-007, SC-008).

use std::fs;
use std::path::{Path, PathBuf};

use apiman_core::collection::write::{Fingerprint, prepare};
use apiman_core::collection::{
    Collection, PathAccess, RequestDocument, WriteOptions, WriteOutcome,
};
use apiman_core::protocol::ProtocolKind;
use apiman_core::request::{Header, RequestModel};
use apiman_core::variables::environment::Variable;

const FILE: &str = "info:\n  name: a\n  type: http\n\nhttp:\n  method: GET\n  url: u\n";
const ALLOW_COMMENT_LOSS: WriteOptions = WriteOptions {
    allow_comment_loss: true,
    allow_overwrite: false,
};
const ALLOW_OVERWRITE: WriteOptions = WriteOptions {
    allow_comment_loss: false,
    allow_overwrite: true,
};

fn collection_with(text: &str) -> (tempfile::TempDir, RequestDocument) {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("a.yml"), text).unwrap();
    let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
    let document = collection.open(collection.items()[0].id).unwrap();
    (directory, (*document).clone())
}

fn edit(document: &mut RequestDocument, change: impl FnOnce(&mut RequestModel)) {
    let mut model = document.model().clone();
    change(&mut model);
    document.set_model(model);
}

fn add_header(document: &mut RequestDocument) {
    edit(document, |model| {
        model.headers.push(Header {
            name: "X".into(),
            value: "1".into(),
            disabled: false,
        });
    });
}

fn entries(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[test]
fn equal_models_give_equal_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let mut model = RequestModel::new("n", ProtocolKind::HTTP);
    model.headers.push(Header {
        name: "a".into(),
        value: "true".into(),
        disabled: true,
    });
    let mut outputs = Vec::new();
    for name in ["a.yml", "b.yml", "c.yml"] {
        let path = directory.path().join(name);
        let mut document = RequestDocument::new(path.clone(), model.clone());
        document.save(WriteOptions::default()).unwrap();
        outputs.push(fs::read(path).unwrap());
    }
    assert!(outputs.windows(2).all(|pair| pair[0] == pair[1]));
    assert_eq!(
        String::from_utf8(outputs.remove(0)).unwrap(),
        "info:\n  name: n\n  type: http\n\nhttp:\n  headers:\n    - name: a\n      value: \"true\"\n      disabled: true\n"
    );
}

#[test]
fn a_dropped_write_keeps_the_directory_clean() {
    let (directory, _) = collection_with(FILE);
    let target = directory.path().join("a.yml");
    let prepared = prepare(&target, b"new: content\n").unwrap();
    assert_eq!(entries(directory.path()).len(), 2);
    drop(prepared);
    assert_eq!(entries(directory.path()), std::slice::from_ref(&target));
    assert_eq!(fs::read_to_string(target).unwrap(), FILE);
}

#[test]
fn a_failed_commit_keeps_the_directory_clean() {
    let (directory, _) = collection_with(FILE);
    let target = directory.path().join("a.yml");
    let prepared = prepare(&target, b"new: content\n").unwrap();
    let error = prepared
        .commit(Fingerprint::of(b"other"), WriteOptions::default())
        .unwrap_err();
    assert_eq!(error.key(), "error.write.conflict");
    assert_eq!(entries(directory.path()), std::slice::from_ref(&target));
    assert_eq!(fs::read_to_string(target).unwrap(), FILE);
}

#[test]
fn an_unchanged_model_needs_no_file() {
    let (directory, mut document) = collection_with(FILE);
    fs::remove_file(directory.path().join("a.yml")).unwrap();
    edit(&mut document, |_| {});
    let outcome = document.save(WriteOptions::default()).unwrap();
    assert_eq!(outcome, WriteOutcome::Unchanged);
    assert!(entries(directory.path()).is_empty());
}

#[test]
fn comments_need_permission() {
    let text = format!("# keep\n{FILE}");
    let (_directory, mut document) = collection_with(&text);
    add_header(&mut document);
    let error = document.save(WriteOptions::default()).unwrap_err();
    assert_eq!(error.key(), "error.write.comment_loss");
    assert_eq!(error.args()[1], ("count", "1".to_owned()));
    assert_eq!(fs::read_to_string(document.path()).unwrap(), text);

    let outcome = document.save(ALLOW_COMMENT_LOSS).unwrap();
    assert_eq!(outcome, WriteOutcome::Written);
    let written = fs::read_to_string(document.path()).unwrap();
    assert!(!written.contains("# keep") && written.contains("name: X"));
}

#[test]
fn a_changed_target_is_a_conflict() {
    let (_directory, mut document) = collection_with(FILE);
    add_header(&mut document);
    let changed = FILE.replace("GET", "PUT");
    fs::write(document.path(), &changed).unwrap();
    let error = document.save(WriteOptions::default()).unwrap_err();
    assert_eq!(error.key(), "error.write.conflict");
    assert_eq!(fs::read_to_string(document.path()).unwrap(), changed);
    document.save(ALLOW_OVERWRITE).unwrap();
    assert!(fs::read_to_string(document.path()).unwrap().contains("GET"));
}

#[test]
fn a_deleted_target_is_a_conflict() {
    let (_directory, mut document) = collection_with(FILE);
    add_header(&mut document);
    fs::remove_file(document.path()).unwrap();
    let error = document.save(WriteOptions::default()).unwrap_err();
    assert_eq!(error.key(), "error.write.conflict");
    assert!(!document.path().exists());
    document.save(ALLOW_OVERWRITE).unwrap();
    assert!(document.path().exists());
}

#[test]
fn a_second_save_uses_the_new_fingerprint() {
    let (_directory, mut document) = collection_with(FILE);
    add_header(&mut document);
    document.save(WriteOptions::default()).unwrap();
    assert_eq!(
        document.save(WriteOptions::default()).unwrap(),
        WriteOutcome::Unchanged
    );
    add_header(&mut document);
    assert_eq!(
        document.save(WriteOptions::default()).unwrap(),
        WriteOutcome::Written
    );
}

#[test]
fn a_new_file_does_not_replace_a_target() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("a.yml");
    fs::write(&path, FILE).unwrap();
    let model = RequestModel::new("n", ProtocolKind::HTTP);
    let mut document = RequestDocument::new(path.clone(), model);
    let error = document.save(WriteOptions::default()).unwrap_err();
    assert_eq!(error.key(), "error.write.conflict");
    assert_eq!(fs::read_to_string(&path).unwrap(), FILE);
}

#[cfg(unix)]
#[test]
fn keeps_the_file_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let (_directory, mut document) = collection_with(FILE);
    fs::set_permissions(document.path(), fs::Permissions::from_mode(0o640)).unwrap();
    add_header(&mut document);
    document.save(WriteOptions::default()).unwrap();
    let mode = fs::metadata(document.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
}

#[test]
fn keeps_unknown_fields() {
    let text = "info:\n  name: a\n  type: http\n\nhttp:\n  url: u\n  headers:\n    - name: h\n      value: v\n      enabled: true\n  future: 1\n\nvendor:\n  b: 2\n  a: 1\n";
    let (_directory, mut document) = collection_with(text);
    assert_eq!(document.warnings().len(), 3);
    edit(&mut document, |model| model.headers[0].value = "w".into());
    document.save(WriteOptions::default()).unwrap();
    let written = fs::read_to_string(document.path()).unwrap();
    assert_eq!(written, text.replace("value: v", "value: w"));
}

#[test]
fn rejects_a_new_secret_value() {
    let text = "info:\n  name: a\n  type: http\n\nruntime:\n  variables:\n    - name: token\n      value: old-value\n";
    let (_directory, mut document) = collection_with(text);
    let secret = |name: &str| Variable {
        name: name.into(),
        value: Some("s3cret-value".into()),
        secret: true,
        disabled: false,
    };
    for change in [secret("token"), secret("other")] {
        let mut copy = document.clone();
        edit(&mut copy, |model| model.variables.push(change));
        let error = copy.save(ALLOW_OVERWRITE).unwrap_err();
        assert_eq!(error.key(), "error.write.secret_value");
        assert!(!format!("{error:?}{:?}", error.args()).contains("s3cret"));
        assert_eq!(fs::read_to_string(document.path()).unwrap(), text);
    }
    // A secret without a value is permitted.
    edit(&mut document, |model| {
        model.variables.push(Variable {
            value: None,
            ..secret("other")
        });
    });
    document.save(WriteOptions::default()).unwrap();
}

#[test]
fn rejects_a_custom_protocol() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("a.yml");
    let model = RequestModel::new("n", ProtocolKind::new("custom").unwrap());
    let error = RequestDocument::new(path.clone(), model)
        .save(WriteOptions::default())
        .unwrap_err();
    assert_eq!(error.key(), "error.write.unsupported_protocol");
    assert!(!path.exists());
}

#[test]
fn a_rename_keeps_the_other_keys() {
    let (_directory, mut document) = collection_with(concat!(
        "info: {name: r, type: http}\n",
        "http:\n",
        "  url: u\n",
        "  headers:\n",
        "    - {name: a, value: '1', description: header-note, extra: header-extra}\n",
        "runtime:\n",
        "  variables:\n",
        "    - {name: v, value: '2', description: variable-note}\n",
        "  assertions:\n",
        "    - {expression: res.status, operator: eq, value: '200', description: assertion-note}\n",
        "  actions:\n",
        "    - {type: set-variable, description: capture-note, phase: after-response, selector: {expression: res.body.id, method: jsonq}, variable: {name: id, scope: runtime}}\n",
    ));
    edit(&mut document, |model| {
        model.headers[0].name = "b".into();
        model.variables[0].name = "w".into();
        model.assertions[0].expression = "res.responseTime".into();
        model.captures[0].variable = "key".into();
    });
    document.save(WriteOptions::default()).unwrap();
    let text = fs::read_to_string(document.path()).unwrap();
    for kept in [
        "header-note",
        "header-extra",
        "variable-note",
        "assertion-note",
        "capture-note",
        "name: key",
    ] {
        assert!(text.contains(kept), "{kept} in {text}");
    }
}

#[test]
fn a_replaced_item_gets_no_other_keys() {
    let (_directory, mut document) = collection_with(
        "info: {name: r, type: http}\nhttp:\n  url: u\n  headers:\n    - {name: a, value: '1', description: old-note}\n",
    );
    edit(&mut document, |model| {
        model.headers[0].name = "b".into();
        model.headers[0].value = "2".into();
    });
    document.save(WriteOptions::default()).unwrap();
    let text = fs::read_to_string(document.path()).unwrap();
    assert!(!text.contains("old-note"), "{text}");
}
