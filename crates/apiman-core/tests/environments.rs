//! Create, save, rename, and delete of environments (feature 007).

use std::fs;
use std::path::{Path, PathBuf};

use apiman_core::collection::{
    Collection, EnvironmentDocument, EnvironmentState, EnvironmentSummary, EnvironmentWriteOptions,
    PathAccess, SecretChange, WriteOptions, WriteOutcome,
};
use apiman_core::error::CoreError;
use apiman_core::variables::dotenv::load_dotenv;
use apiman_core::yaml::parse::parse;
use serde_json::{Value, json};

const OPTIONS: EnvironmentWriteOptions = EnvironmentWriteOptions {
    file: WriteOptions {
        allow_comment_loss: false,
        allow_overwrite: false,
    },
    add_to_gitignore: false,
};

const COLLECTION: &str = "info:\n  name: Sample\n";

/// A collection with files. The directory is not in a Git repository.
fn sample(files: &[(&str, &str)]) -> (tempfile::TempDir, Collection) {
    let directory = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
    (directory, collection)
}

/// All files with their content, and each link.
fn snapshot(root: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path.clone());
                files.push((path, String::new()));
            } else {
                let text = fs::read_to_string(&path).unwrap_or_default();
                files.push((path, text));
            }
        }
    }
    files.sort();
    files
}

fn read(directory: &tempfile::TempDir, name: &str) -> String {
    fs::read_to_string(directory.path().join(name)).unwrap()
}

fn change(name: &str, value: &str) -> SecretChange {
    SecretChange {
        name: name.into(),
        value: value.into(),
        replace: true,
    }
}

fn summary(collection: &Collection, name: &str) -> EnvironmentSummary {
    let entries = collection.environment_entries().unwrap();
    let entry = entries.into_iter().find(|entry| entry.name == name);
    match entry.unwrap().state {
        EnvironmentState::Read(summary) => summary,
        EnvironmentState::Damaged => panic!("{name} is damaged"),
    }
}

fn key<T: std::fmt::Debug>(result: Result<T, CoreError>) -> &'static str {
    result.unwrap_err().key()
}

/// The value that a run uses.
fn secret(collection: &Collection, environment: &str, name: &str) -> Option<String> {
    let environment = collection.environment(environment).unwrap();
    let values = load_dotenv(collection.root(), collection.access(), Some(&environment));
    values.unwrap().get(name).map(str::to_owned)
}

fn json_of(text: &str) -> Value {
    fn convert(node: &apiman_core::yaml::Node) -> Value {
        if let Some(entries) = node.as_mapping() {
            let entries = entries
                .iter()
                .map(|(key, node)| (key.clone(), convert(node)));
            return Value::Object(entries.collect());
        }
        if let Some(items) = node.as_sequence() {
            return Value::Array(items.iter().map(convert).collect());
        }
        match node.as_bool() {
            Some(flag) => json!(flag),
            None => json!(node.as_str().unwrap()),
        }
    }
    convert(&parse(text, Path::new("dev.yml")).unwrap().node)
}

/// The file is valid in the official schema.
fn assert_valid(text: &str) {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/opencollection.schema.json");
    let root: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let target = json!({ "$ref": "#/$defs/Environment", "$defs": root["$defs"] });
    let validator = jsonschema::validator_for(&target).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(&json_of(text))
        .map(|error| error.to_string())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{text}");
}

#[test]
fn a_new_environment_has_its_two_files() {
    // A folder without a collection file also accepts an environment.
    for files in [&[("opencollection.yml", COLLECTION)][..], &[]] {
        let (directory, collection) = sample(files);
        let before = snapshot(directory.path()).len();
        let created = collection.create_environment("dev").unwrap();
        assert_eq!(created.secret_file, Path::new(".env.dev"));
        assert!(!created.secret_file_existed);
        let text = read(&directory, "environments/dev.yml");
        assert_eq!(text, "name: dev\n\ndotEnvFilePath: .env.dev\n");
        assert_valid(&text);
        assert_eq!(read(&directory, ".env.dev"), "");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |name| {
                fs::metadata(directory.path().join(name))
                    .unwrap()
                    .permissions()
            };
            assert_eq!(mode(".env.dev").mode() & 0o777, 0o600);
        }
        assert_eq!(snapshot(directory.path()).len(), before + 3);
        assert_eq!(collection.environments().unwrap(), ["dev"]);
        let summary = summary(&collection, "dev");
        assert!(summary.own_secret_file && summary.secret_file_exists);
        assert!(!summary.secret_file_shared && !summary.has_secrets);
    }
}

#[test]
fn a_create_never_changes_an_existing_file() {
    let (directory, collection) = sample(&[
        ("environments/dev.yml", "name: dev\n"),
        (".env.test", "A=1\n"),
    ]);
    let before = snapshot(directory.path());
    for name in ["dev", "DEV", "Dev"] {
        assert_eq!(
            key(collection.create_environment(name)),
            "error.file.name_in_use"
        );
    }
    for name in ["", "a/b", "a:b", "CON", "a."] {
        assert_eq!(
            key(collection.create_environment(name)),
            "error.file.invalid_name"
        );
    }
    assert_eq!(snapshot(directory.path()), before);
    let created = collection.create_environment("test").unwrap();
    assert!(created.secret_file_existed);
    assert_eq!(read(&directory, ".env.test"), "A=1\n");
    assert_eq!(secret(&collection, "test", "A").as_deref(), Some("1"));
}

#[test]
fn a_failed_create_leaves_no_directory() {
    let (directory, collection) = sample(&[("opencollection.yml", COLLECTION)]);
    let before = snapshot(directory.path());
    let long = "x".repeat(300);
    assert!(collection.create_environment(&long).is_err());
    assert_eq!(snapshot(directory.path()), before);
}

#[test]
fn a_variable_goes_to_the_file_and_comes_back() {
    let (directory, collection) = sample(&[("opencollection.yml", COLLECTION)]);
    collection.create_environment("dev").unwrap();
    let mut document = collection.open_environment("dev").unwrap();
    let index = document.add();
    document.rename(index, "host");
    document.set_value(index, "a.test").unwrap();
    let outcome = collection
        .save_environment(&mut document, &[], OPTIONS)
        .unwrap();
    assert_eq!(outcome, WriteOutcome::Written);
    assert!(!document.is_modified());
    let text = read(&directory, "environments/dev.yml");
    assert_valid(&text);
    let environment = collection.environment("dev").unwrap();
    assert_eq!(environment.variables[0].name, "host");
    assert_eq!(environment.variables[0].value.as_deref(), Some("a.test"));
    // A second save has no change.
    let outcome = collection
        .save_environment(&mut document, &[], OPTIONS)
        .unwrap();
    assert_eq!(outcome, WriteOutcome::Unchanged);
    assert_eq!(read(&directory, "environments/dev.yml"), text);
}

#[test]
fn a_damaged_file_is_an_entry_and_no_error() {
    let (directory, collection) = sample(&[
        ("environments/bad.yml", "name: [\n"),
        (
            "environments/dev.yml",
            "name: dev\ndotEnvFilePath: .env.dev\n",
        ),
    ]);
    let entries = collection.environment_entries().unwrap();
    assert_eq!(entries[0].state, EnvironmentState::Damaged);
    assert_eq!(key(collection.open_environment("bad")), "error.yaml.syntax");
    assert_eq!(
        key(collection.open_environment("none")),
        "error.environment.unknown"
    );
    // The damaged file can use each secret file.
    assert!(summary(&collection, "dev").secret_file_shared);
    fs::remove_file(directory.path().join("environments/bad.yml")).unwrap();
    assert!(!summary(&collection, "dev").secret_file_shared);
}

#[test]
fn an_invalid_document_writes_no_file() {
    let (directory, collection) = sample(&[(
        "environments/dev.yml",
        "name: dev\nvariables:\n  - {name: a, value: b}\n  - {name: a, value: c, disabled: true}\n",
    )]);
    let before = snapshot(directory.path());
    let mut document = collection.open_environment("dev").unwrap();
    document.set_disabled(1, false);
    let error = collection
        .save_environment(&mut document, &[], OPTIONS)
        .unwrap_err();
    assert_eq!(error.key(), "error.environment.duplicate_variable");
    assert_eq!(error.args(), [("name", "a".to_owned())]);
    document.rename(1, "");
    let result = collection.save_environment(&mut document, &[], OPTIONS);
    assert_eq!(key(result), "error.environment.empty_variable_name");
    document.rename(1, "b c");
    document.mark_secret(1).unwrap();
    let result = collection.save_environment(&mut document, &[], OPTIONS);
    assert_eq!(key(result), "error.environment.secret_name");
    assert!(document.is_modified());
    assert_eq!(snapshot(directory.path()), before);
}

#[test]
fn a_conflict_and_comments_need_a_permission() {
    let file = "environments/dev.yml";
    let (directory, collection) =
        sample(&[(file, "name: dev\nvariables:\n  - {name: a, value: b}\n")]);
    let mut document = collection.open_environment("dev").unwrap();
    document.set_value(0, "c").unwrap();
    fs::write(directory.path().join(file), "# note\nname: dev\n").unwrap();
    let mut options = OPTIONS;
    let save = |document: &mut EnvironmentDocument, options| {
        // A secret value must also wait for the answer.
        collection.save_environment(document, &[change("t", "x")], options)
    };
    assert_eq!(key(save(&mut document, options)), "error.write.conflict");
    options.file.allow_overwrite = true;
    assert_eq!(
        key(save(&mut document, options)),
        "error.write.comment_loss"
    );
    assert!(!directory.path().join(".env").exists());
    options.file.allow_comment_loss = true;
    save(&mut document, options).unwrap();
    assert!(read(&directory, file).contains("value: c"));
    assert_eq!(read(&directory, ".env"), "t=x\n");
}

/// A file in the stable form, with each kind of content that the editor does not know.
const RICH: &str = "name: dev

extends: base

color: \"#fff\"

variables:
  - name: host
    value: a.test
    description: The server
  - name: port
    value:
      type: number
      data: \"5\"
  - name: mode
    value:
      - title: one
        value: \"1\"
      - title: two
        selected: true
        value: \"2\"
  - name: off
    value: x
    disabled: true
    custom: kept

clientCertificates:
  - domain: a.test
    type: pkcs12
    pkcs12FilePath: c.p12

future: kept
";

/// SC-005: each edit changes only the lines of its variable.
#[test]
fn an_edit_changes_only_its_own_lines() {
    type Edit = fn(&mut EnvironmentDocument);
    let edits: [(Edit, &str, &str); 8] = [
        (
            |d| d.set_value(0, "b.test").unwrap(),
            "value: a.test",
            "value: b.test",
        ),
        (
            |d| d.set_value(1, "6").unwrap(),
            "data: \"5\"",
            "data: \"6\"",
        ),
        (|d| d.rename(2, "level"), "name: mode", "name: level"),
        (|d| d.set_disabled(3, false), "    disabled: true\n", ""),
        (
            |d| d.set_disabled(0, true),
            "description: The server\n",
            "description: The server\n    disabled: true\n",
        ),
        (
            |d| {
                d.rename(0, "server");
                d.set_value(0, "c.test").unwrap();
            },
            "  - name: host\n    value: a.test\n",
            "  - name: server\n    value: c.test\n",
        ),
        (
            |d| d.remove(3),
            "  - name: off\n    value: x\n    disabled: true\n    custom: kept\n",
            "",
        ),
        (
            |d| {
                let index = d.add();
                d.rename(index, "new");
                d.set_value(index, "{{host}}/v1").unwrap();
            },
            "    custom: kept\n",
            "    custom: kept\n  - name: new\n    value: \"{{host}}/v1\"\n",
        ),
    ];
    for (edit, old, new) in edits {
        let (directory, collection) = sample(&[("environments/dev.yml", RICH)]);
        let mut document = collection.open_environment("dev").unwrap();
        edit(&mut document);
        collection
            .save_environment(&mut document, &[], OPTIONS)
            .unwrap();
        let text = read(&directory, "environments/dev.yml");
        assert!(RICH.contains(old), "{old}");
        assert_eq!(text, RICH.replacen(old, new, 1));
    }
}

#[test]
fn a_secret_value_goes_only_to_the_secret_file() {
    let (directory, collection) = sample(&[("opencollection.yml", COLLECTION)]);
    for name in ["dev", "prod"] {
        collection.create_environment(name).unwrap();
        let mut document = collection.open_environment(name).unwrap();
        let index = document.add();
        document.rename(index, "token");
        document.mark_secret(index).unwrap();
        let value = format!("value of {name}");
        let changes = [change("token", &value)];
        collection
            .save_environment(&mut document, &changes, OPTIONS)
            .unwrap();
        let text = read(&directory, &format!("environments/{name}.yml"));
        assert_valid(&text);
        assert!(
            text.contains("  - secret: true\n    name: token\n"),
            "{text}"
        );
        assert!(!text.contains("value"), "{text}");
    }
    assert_eq!(
        secret(&collection, "dev", "token").as_deref(),
        Some("value of dev")
    );
    assert_eq!(
        secret(&collection, "prod", "token").as_deref(),
        Some("value of prod")
    );

    // A copy after a rename keeps an existing entry.
    let mut document = collection.open_environment("dev").unwrap();
    let copy = |name: &str| SecretChange {
        replace: false,
        ..change(name, "copy")
    };
    let changes = [copy("token"), copy("other")];
    collection
        .save_environment(&mut document, &changes, OPTIONS)
        .unwrap();
    assert_eq!(
        read(&directory, ".env.dev"),
        "token='value of dev'\nother=copy\n"
    );
}

/// FR-051. The workspace prepares both files before it writes the first one, so an error in one of
/// the directories changes neither file, and the document keeps its edits.
#[cfg(unix)]
#[test]
fn an_error_in_one_of_the_two_writes_loses_no_value() {
    use std::os::unix::fs::PermissionsExt;
    let (directory, collection) = sample(&[("opencollection.yml", COLLECTION)]);
    collection.create_environment("dev").unwrap();
    let before = snapshot(directory.path());
    let mut document = collection.open_environment("dev").unwrap();
    let index = document.add();
    document.rename(index, "token");
    document.mark_secret(index).unwrap();
    let changes = [change("token", "abc")];
    let environments = directory.path().join("environments");
    for path in [directory.path(), &environments] {
        let mode = |mode| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o500);
        // The superuser can always write.
        let superuser = fs::write(path.join("probe"), "").is_ok();
        let failed = collection.save_environment(&mut document, &changes, OPTIONS);
        mode(0o700);
        if superuser {
            return;
        }
        assert!(failed.is_err());
        assert!(document.is_modified());
        assert_eq!(snapshot(directory.path()), before);
    }
    collection
        .save_environment(&mut document, &changes, OPTIONS)
        .unwrap();
    assert_eq!(read(&directory, ".env.dev"), "token=abc\n");
}

/// R17: the next save of a different variable moves the value.
#[test]
fn a_secret_value_in_the_environment_file_moves() {
    let file = "name: dev
variables:
  - {name: host, value: a}
  - {secret: true, name: token, value: abc}
  - {secret: true, name: old, value: same, disabled: true}
  - {secret: true, name: empty, value: ''}
dotEnvFilePath: .env.dev
";
    let (directory, collection) = sample(&[
        ("environments/dev.yml", file),
        (".env.dev", "token=entry # note\nold=same\nempty=kept\n"),
    ]);
    let mut document = collection.open_environment("dev").unwrap();
    document.set_value(0, "b").unwrap();
    collection
        .save_environment(&mut document, &[], OPTIONS)
        .unwrap();
    let text = read(&directory, "environments/dev.yml");
    assert_valid(&text);
    assert!(text.contains("value: b") && !text.contains("abc"), "{text}");
    assert!(!text.contains("same") && !text.contains("''"), "{text}");
    assert_eq!(
        read(&directory, ".env.dev"),
        "token=abc # note\nold=same\nempty=kept\n"
    );
}

#[test]
fn a_new_value_has_priority_over_the_value_in_the_file() {
    let (directory, collection) = sample(&[(
        "environments/dev.yml",
        "name: dev\nvariables: [{secret: true, name: token, value: abc}]\n",
    )]);
    let mut document = collection.open_environment("dev").unwrap();
    document.drop_literal(0);
    let changes = [change("token", "typed")];
    collection
        .save_environment(&mut document, &changes, OPTIONS)
        .unwrap();
    assert_eq!(read(&directory, ".env"), "token=typed\n");
}

#[test]
fn a_secret_value_that_cannot_move_stops_the_save() {
    let variants = "{secret: true, name: token, value: [{title: a, value: abc}]}";
    let disabled = "{secret: true, name: token, value: abc, disabled: true}";
    for variable in [variants, disabled] {
        let file = format!("name: dev\nvariables: [{{name: h, value: a}}, {variable}]\n");
        let (directory, collection) =
            sample(&[("environments/dev.yml", &file), (".env", "token=other\n")]);
        let before = snapshot(directory.path());
        let mut document = collection.open_environment("dev").unwrap();
        document.set_value(0, "b").unwrap();
        let error = collection
            .save_environment(&mut document, &[], OPTIONS)
            .unwrap_err();
        assert_eq!(error.key(), "error.environment.literal_secret");
        assert_eq!(error.args(), [("name", "token".to_owned())]);
        assert_eq!(snapshot(directory.path()), before);
    }
}

#[test]
fn two_values_for_one_entry_stop_the_save() {
    let (_directory, collection) = sample(&[("environments/dev.yml", "name: dev\n")]);
    let mut document = collection.open_environment("dev").unwrap();
    let changes = [change("t", "a"), change("t", "b")];
    let result = collection.save_environment(&mut document, &changes, OPTIONS);
    assert_eq!(key(result), "error.environment.literal_secret");
}

#[test]
fn a_secret_file_has_its_size_limit() {
    let (directory, collection) = sample(&[("environments/dev.yml", "name: dev\n")]);
    let mut document = collection.open_environment("dev").unwrap();
    let changes = [change("t", &"x".repeat(1024 * 1024))];
    let result = collection.save_environment(&mut document, &changes, OPTIONS);
    assert_eq!(key(result), "error.limit.file_size");
    assert!(!directory.path().join(".env").exists());
}

#[test]
fn a_secret_file_outside_the_collection_needs_a_permission() {
    let base = tempfile::tempdir().unwrap();
    let root = base.path().join("c");
    fs::create_dir_all(root.join("environments")).unwrap();
    fs::write(base.path().join("team.env"), "A=1\n").unwrap();
    let text = "name: dev\ndotEnvFilePath: ../team.env\n";
    fs::write(root.join("environments/dev.yml"), text).unwrap();
    let save = |access: &PathAccess| {
        let collection = Collection::scan(&root, access).unwrap();
        let mut document = collection.open_environment("dev").unwrap();
        collection.save_environment(&mut document, &[change("A", "2")], OPTIONS)
    };
    let mut access = PathAccess::default();
    assert_eq!(key(save(&access)), "error.file.outside_collection");
    access.permit(base.path().join("team.env"));
    save(&access).unwrap();
    assert_eq!(
        fs::read_to_string(base.path().join("team.env")).unwrap(),
        "A=2\n"
    );
}

#[test]
fn a_missing_secret_file_is_created_one_time() {
    let (directory, collection) = sample(&[
        (
            "environments/dev.yml",
            "name: dev\ndotEnvFilePath: .env.dev\n",
        ),
        (
            "environments/far.yml",
            "name: far\ndotEnvFilePath: none/.env\n",
        ),
    ]);
    assert!(!summary(&collection, "dev").secret_file_exists);
    assert_eq!(
        collection.create_secret_file("dev").unwrap(),
        Path::new(".env.dev")
    );
    fs::write(directory.path().join(".env.dev"), "A=1\n").unwrap();
    let result = collection.create_secret_file("dev");
    assert_eq!(key(result), "error.environment.secret_file_in_use");
    assert_eq!(read(&directory, ".env.dev"), "A=1\n");
    assert_eq!(
        key(collection.create_secret_file("far")),
        "error.file.not_found"
    );
}

#[test]
fn the_shared_entries_name_the_other_environments() {
    let shared = "variables: [{secret: true, name: t}, {name: p, value: x}]\n";
    let (_directory, collection) = sample(&[
        ("environments/a.yml", shared),
        ("environments/b.yml", shared),
        (
            "environments/c.yml",
            &format!("{shared}dotEnvFilePath: ./.env\n"),
        ),
        (
            "environments/d.yml",
            &format!("{shared}dotEnvFilePath: .env.d\n"),
        ),
    ]);
    let users = collection.shared_secrets("a").unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users["t"], ["b", "c"]);
    assert!(collection.shared_secrets("d").unwrap().is_empty());
    assert!(summary(&collection, "a").secret_file_shared);
    assert!(!summary(&collection, "d").secret_file_shared);
}

const OWN: &str = "name: dev\n\ncolor: red\n\nvariables:\n  - secret: true\n    name: t\n\ndotEnvFilePath: .env.dev\n";

#[test]
fn a_rename_moves_the_environment_and_its_own_secret_file() {
    let (directory, collection) =
        sample(&[("environments/dev.yml", OWN), (".env.dev", "t=1 # note\n")]);
    collection
        .rename_environment("dev", "test", OPTIONS)
        .unwrap();
    assert_eq!(collection.environments().unwrap(), ["test"]);
    let text = read(&directory, "environments/test.yml");
    assert_eq!(text, OWN.replace("dev", "test"));
    assert_valid(&text);
    assert_eq!(read(&directory, ".env.test"), "t=1 # note\n");
    assert!(!directory.path().join(".env.dev").exists());
    assert_eq!(secret(&collection, "test", "t").as_deref(), Some("1"));
}

#[test]
fn a_rename_without_the_own_secret_file_changes_its_name() {
    let (directory, collection) = sample(&[("environments/dev.yml", OWN), (".env", "t=common\n")]);
    collection
        .rename_environment("dev", "test", OPTIONS)
        .unwrap();
    assert_eq!(
        read(&directory, "environments/test.yml"),
        OWN.replace("dev", "test")
    );
    assert!(!directory.path().join(".env.test").exists());
    assert_eq!(secret(&collection, "test", "t"), None);
}

#[test]
fn a_rename_keeps_a_shared_or_different_secret_file() {
    let other = "name: other\ndotEnvFilePath: .env.dev\n";
    for (own, other) in [
        (OWN, Some(("environments/other.yml", other))),
        (OWN, Some(("environments/bad.yml", "name: [\n"))),
        ("name: dev\n\ndotEnvFilePath: team.env\n", None),
        ("name: dev\n", None),
    ] {
        let mut files = vec![
            ("environments/dev.yml", own),
            (".env.dev", "t=1\n"),
            ("team.env", "t=2\n"),
        ];
        files.extend(other);
        let (directory, collection) = sample(&files);
        collection
            .rename_environment("dev", "test", OPTIONS)
            .unwrap();
        let expected = own.replace("name: dev", "name: test");
        assert_eq!(read(&directory, "environments/test.yml"), expected);
        assert_eq!(read(&directory, ".env.dev"), "t=1\n");
        assert!(!directory.path().join(".env.test").exists());
    }
}

#[test]
fn a_rename_never_replaces_a_file() {
    let (directory, collection) = sample(&[
        ("environments/dev.yml", OWN),
        ("environments/prod.yml", "name: prod\n"),
        (".env.dev", "t=1\n"),
        (".env.test", "t=old\n"),
    ]);
    let before = snapshot(directory.path());
    let rename = |to: &str| key(collection.rename_environment("dev", to, OPTIONS));
    assert_eq!(rename("PROD"), "error.file.name_in_use");
    assert_eq!(rename("test"), "error.environment.secret_file_in_use");
    assert_eq!(rename("a/b"), "error.file.invalid_name");
    let result = collection.rename_environment("none", "x", OPTIONS);
    assert_eq!(key(result), "error.environment.unknown");
    collection
        .rename_environment("dev", "dev", OPTIONS)
        .unwrap();
    assert_eq!(snapshot(directory.path()), before);
}

#[test]
fn a_rename_of_only_the_letter_case_works() {
    let (directory, collection) = sample(&[("environments/dev.yml", OWN), (".env.dev", "t=1\n")]);
    collection
        .rename_environment("dev", "Dev", OPTIONS)
        .unwrap();
    assert_eq!(collection.environments().unwrap(), ["Dev"]);
    assert_eq!(
        read(&directory, "environments/Dev.yml"),
        OWN.replace("dev", "Dev")
    );
    assert_eq!(secret(&collection, "Dev", "t").as_deref(), Some("1"));
}

#[test]
fn a_damaged_file_gets_only_a_new_name() {
    let (directory, collection) =
        sample(&[("environments/dev.yml", "name: [\n"), (".env.dev", "t=1\n")]);
    collection
        .rename_environment("dev", "test", OPTIONS)
        .unwrap();
    assert_eq!(read(&directory, "environments/test.yml"), "name: [\n");
    assert_eq!(read(&directory, ".env.dev"), "t=1\n");
    collection.delete_environment("test", false).unwrap();
    assert!(collection.environments().unwrap().is_empty());
}

#[test]
fn a_rename_refuses_a_literal_secret_and_asks_about_comments() {
    for (text, expected) in [
        (
            "name: dev\nvariables: [{secret: true, name: t, value: abc}]\n",
            "error.environment.literal_secret",
        ),
        (
            "name: dev\nvariables: [{secret: true, name: t, value: [{title: a, value: b}]}]\n",
            "error.environment.literal_secret",
        ),
        ("# note\nname: dev\n", "error.write.comment_loss"),
    ] {
        let (directory, collection) = sample(&[("environments/dev.yml", text)]);
        let before = snapshot(directory.path());
        let result = collection.rename_environment("dev", "test", OPTIONS);
        assert_eq!(key(result), expected);
        assert_eq!(snapshot(directory.path()), before);
    }
}

#[cfg(unix)]
#[test]
fn an_error_in_a_rename_keeps_the_old_files() {
    use std::os::unix::fs::PermissionsExt;
    let (directory, collection) = sample(&[("environments/dev.yml", OWN), (".env.dev", "t=1\n")]);
    let before = snapshot(directory.path());
    let mode = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    // The first path stops the copy of the secret file, and the second one the new file.
    for path in [
        directory.path().to_path_buf(),
        directory.path().join("environments"),
    ] {
        mode(&path, 0o500);
        let superuser = fs::write(path.join("probe"), "").is_ok();
        let result = collection.rename_environment("dev", "test", OPTIONS);
        mode(&path, 0o700);
        if superuser {
            return;
        }
        assert!(result.is_err());
        assert_eq!(snapshot(directory.path()), before);
    }
}

#[test]
fn a_delete_keeps_the_secret_file_by_default() {
    let files = [("environments/dev.yml", OWN), (".env.dev", "t=1\n")];
    let (directory, collection) = sample(&files);
    collection.delete_environment("dev", false).unwrap();
    assert!(collection.environments().unwrap().is_empty());
    assert_eq!(read(&directory, ".env.dev"), "t=1\n");

    let (directory, collection) = sample(&files);
    collection.delete_environment("dev", true).unwrap();
    assert!(!directory.path().join(".env.dev").exists());
    assert_eq!(
        key(collection.delete_environment("dev", true)),
        "error.environment.unknown"
    );
}

#[test]
fn a_delete_never_removes_a_shared_or_different_secret_file() {
    let other = (
        "environments/other.yml",
        "name: other\ndotEnvFilePath: .env.dev\n",
    );
    for files in [
        vec![("environments/dev.yml", OWN), other],
        vec![
            ("environments/dev.yml", OWN),
            ("environments/bad.yml", "a: [\n"),
        ],
        vec![(
            "environments/dev.yml",
            "name: dev\ndotEnvFilePath: team.env\n",
        )],
        vec![("environments/dev.yml", "name: [\n")],
    ] {
        let mut files = files;
        files.extend([(".env.dev", "t=1\n"), ("team.env", "t=2\n")]);
        let (directory, collection) = sample(&files);
        let before = snapshot(directory.path());
        let result = collection.delete_environment("dev", true);
        assert_eq!(key(result), "error.environment.secret_file_in_use");
        assert_eq!(snapshot(directory.path()), before);
    }
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    /// A collection next to a directory that it must not change.
    fn linked() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let (root, outside) = (base.path().join("c"), base.path().join("outside"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("dev.yml"), "name: dev\n").unwrap();
        fs::write(outside.join("secret"), "t=1\n").unwrap();
        (base, root, outside)
    }

    fn open(root: &Path) -> Collection {
        // A permission for the loader gives no permission for a write.
        let mut access = PathAccess::default();
        access.permit(root.parent().unwrap());
        Collection::scan(root, &access).unwrap()
    }

    #[test]
    fn a_linked_directory_is_never_changed() {
        let (_base, root, outside) = linked();
        symlink(&outside, root.join("environments")).unwrap();
        let before = snapshot(&outside);
        let collection = open(&root);
        let outside_key = "error.file.outside_collection";
        assert_eq!(key(collection.create_environment("new")), outside_key);
        assert_eq!(key(collection.open_environment("dev")), outside_key);
        assert_eq!(
            key(collection.rename_environment("dev", "x", OPTIONS)),
            outside_key
        );
        assert_eq!(
            key(collection.delete_environment("dev", false)),
            outside_key
        );
        assert_eq!(snapshot(&outside), before);
        assert!(!root.join(".env.new").exists());
    }

    #[test]
    fn a_link_target_outside_the_collection_stays() {
        let (_base, root, outside) = linked();
        fs::create_dir(root.join("environments")).unwrap();
        symlink(outside.join("dev.yml"), root.join("environments/dev.yml")).unwrap();
        let before = snapshot(&outside);
        let collection = open(&root);
        let outside_key = "error.file.outside_collection";
        assert_eq!(key(collection.open_environment("dev")), outside_key);
        assert_eq!(
            key(collection.rename_environment("dev", "x", OPTIONS)),
            outside_key
        );
        // A delete removes only the link.
        collection.delete_environment("dev", false).unwrap();
        assert!(collection.environments().unwrap().is_empty());
        assert_eq!(snapshot(&outside), before);
    }

    #[test]
    fn a_linked_secret_file_keeps_its_target() {
        let (_base, root, outside) = linked();
        fs::create_dir(root.join("environments")).unwrap();
        fs::write(root.join("environments/dev.yml"), OWN).unwrap();
        symlink(outside.join("secret"), root.join(".env.dev")).unwrap();
        let before = snapshot(&outside);
        let collection = open(&root);
        collection
            .rename_environment("dev", "test", OPTIONS)
            .unwrap();
        assert_eq!(secret(&collection, "test", "t").as_deref(), Some("1"));
        assert!(fs::symlink_metadata(root.join(".env.dev")).is_err());
        collection.delete_environment("test", true).unwrap();
        assert!(fs::symlink_metadata(root.join(".env.test")).is_err());
        assert_eq!(snapshot(&outside), before);
    }
}
