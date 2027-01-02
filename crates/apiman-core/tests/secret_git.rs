//! The Git rules for a secret value, with real repositories (feature 007, SC-010).

mod support;

use std::fs;
use std::path::Path;

use apiman_core::collection::{Collection, EnvironmentWriteOptions, PathAccess, SecretChange};
use apiman_core::error::CoreError;
use apiman_core::git::{SecretFileState, secret_file_state};
use support::{commit, git, isolated, isolated_with, repo, write};

const VALUE: &str = "s3cret-value";

fn options(add_to_gitignore: bool) -> EnvironmentWriteOptions {
    EnvironmentWriteOptions {
        add_to_gitignore,
        ..EnvironmentWriteOptions::default()
    }
}

/// Saves a new secret value in the environment `name` of the collection in `root`.
fn save(root: &Path, name: &str, add_to_gitignore: bool) -> Result<(), CoreError> {
    let collection = Collection::scan(root, &PathAccess::default())?;
    let mut document = collection.open_environment(name)?;
    let changes = [SecretChange {
        name: "token".into(),
        value: VALUE.into(),
        replace: true,
    }];
    let options = options(add_to_gitignore);
    collection
        .save_environment(&mut document, &changes, options)
        .map(drop)
}

fn environment(root: &Path, name: &str) {
    write(
        root,
        &format!("environments/{name}.yml"),
        &format!("name: \"{name}\"\ndotEnvFilePath: \".env.{name}\"\n"),
    );
}

/// `git add --all` does not add the value.
fn assert_hidden(repository: &Path) {
    git(repository, &["add", "--all"]);
    let staged = git(repository, &["diff", "--cached", "--text"]);
    assert!(!staged.contains(VALUE), "{staged}");
}

fn files(root: &Path) -> Vec<(String, String)> {
    let mut list: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().is_file())
        .map(|entry| {
            let text = fs::read_to_string(entry.path()).unwrap();
            (entry.file_name().into_string().unwrap(), text)
        })
        .collect();
    list.sort();
    list
}

#[test]
fn a_file_has_each_state() {
    isolated("a_file_has_each_state", || {
        let outside = tempfile::tempdir().unwrap();
        let state = |path: &Path| secret_file_state(path);
        assert_eq!(
            state(&outside.path().join(".env")),
            SecretFileState::NoRepository
        );

        let dir = repo();
        let root = dir.path();
        // No commit exists yet.
        assert_eq!(state(&root.join(".env")), SecretFileState::NotIgnored);
        write(root, ".env", "A=1\n");
        assert_eq!(state(&root.join(".env")), SecretFileState::NotIgnored);
        write(root, ".gitignore", "/.env\n");
        assert_eq!(state(&root.join(".env")), SecretFileState::Ignored);
        // A tracked file stays tracked, also with a pattern for it.
        git(root, &["add", "-f", ".env"]);
        assert_eq!(state(&root.join(".env")), SecretFileState::Tracked);
        git(root, &["rm", "--cached", "-q", ".env"]);
        assert_eq!(state(&root.join(".env")), SecretFileState::Ignored);
        // The names of pathspecs and options have no special meaning.
        for name in [":(top)x", "-q", "*.env", "é .env"] {
            assert_eq!(
                state(&root.join(name)),
                SecretFileState::NotIgnored,
                "{name}"
            );
        }
        fs::write(root.join(".git/config"), "[broken\n").unwrap();
        assert_eq!(state(&root.join(".env")), SecretFileState::Unknown);
    });
}

#[test]
fn a_value_needs_an_ignored_file() {
    isolated("a_value_needs_an_ignored_file", || {
        let dir = repo();
        let root = dir.path();
        environment(root, "dev");
        let error = save(root, "dev", false).unwrap_err();
        assert_eq!(error.key(), "error.environment.secret_file_not_ignored");
        // A relative path tells that a line in `.gitignore` can correct this.
        assert_eq!(error.args(), [("path", ".env.dev".to_owned())]);
        assert!(files(root).is_empty());

        save(root, "dev", true).unwrap();
        let list = files(root);
        assert_eq!(list[0], (".env.dev".into(), format!("token={VALUE}\n")));
        assert_eq!(list[1], (".gitignore".into(), "/.env.dev\n".into()));
        assert_hidden(root);
        // The next save needs no permission and no second line.
        save(root, "dev", false).unwrap();
        save(root, "dev", true).unwrap();
        assert_eq!(files(root), list);
    });
}

#[test]
fn a_tracked_or_unchecked_file_is_never_written() {
    isolated("a_tracked_or_unchecked_file_is_never_written", || {
        let literal = "name: dev\nvariables: [{secret: true, name: old, value: s3cret-value}]\ndotEnvFilePath: .env.dev\n";
        let dir = repo();
        let root = dir.path();
        commit(root, ".env.dev", "A=1\n", "first");
        write(root, ".gitignore", ".env*\n");
        for broken in [false, true] {
            if broken {
                fs::write(root.join(".git/config"), "[broken\n").unwrap();
            }
            let key = if broken {
                "error.environment.secret_file_unchecked"
            } else {
                "error.environment.secret_file_tracked"
            };
            environment(root, "dev");
            for permission in [false, true] {
                let error = save(root, "dev", permission).unwrap_err();
                assert_eq!(error.key(), key);
            }
            // A value that moves has the same rules.
            write(root, "environments/dev.yml", literal);
            let collection = Collection::scan(root, &PathAccess::default()).unwrap();
            let mut document = collection.open_environment("dev").unwrap();
            let index = document.add();
            document.rename(index, "host");
            let result = collection.save_environment(&mut document, &[], options(true));
            assert_eq!(result.unwrap_err().key(), key);
            assert!(document.is_modified());
            let text = fs::read_to_string(root.join("environments/dev.yml")).unwrap();
            assert_eq!(text, literal);
            assert_eq!(fs::read_to_string(root.join(".env.dev")).unwrap(), "A=1\n");
            assert_eq!(
                fs::read_to_string(root.join(".gitignore")).unwrap(),
                ".env*\n"
            );
        }
    });
}

#[test]
fn a_collection_in_a_subdirectory_uses_its_own_gitignore() {
    isolated(
        "a_collection_in_a_subdirectory_uses_its_own_gitignore",
        || {
            let dir = repo();
            let root = dir.path().join("apis/shop");
            environment(&root, "dev");
            write(&root, ".gitignore", "a\r\nb");
            save(&root, "dev", true).unwrap();
            let text = fs::read_to_string(root.join(".gitignore")).unwrap();
            assert_eq!(text, "a\r\nb\r\n/.env.dev\r\n");
            assert!(!dir.path().join(".gitignore").exists());
            assert_hidden(dir.path());
        },
    );
}

#[test]
fn a_lower_rule_that_cancels_the_line_stops_the_write() {
    isolated("a_lower_rule_that_cancels_the_line_stops_the_write", || {
        let dir = repo();
        let root = dir.path();
        write(
            root,
            "environments/dev.yml",
            "name: dev\ndotEnvFilePath: keys/.env\n",
        );
        write(root, "keys/.gitignore", "!.env\n");
        let error = save(root, "dev", true).unwrap_err();
        assert_eq!(error.key(), "error.environment.secret_file_not_ignored");
        assert!(!root.join("keys/.env").exists());
    });
}

#[test]
fn a_name_with_special_characters_gets_an_exact_line() {
    isolated("a_name_with_special_characters_gets_an_exact_line", || {
        for name in ["a b", "[x]", "#!", "é", "a$b", "{x}"] {
            let dir = repo();
            let root = dir.path();
            environment(root, name);
            save(root, name, true).unwrap();
            assert_hidden(root);
            // No other file is hidden.
            let other = root.join(".env.x");
            assert_eq!(
                secret_file_state(&other),
                SecretFileState::NotIgnored,
                "{name}"
            );
        }
    });
}

#[cfg(unix)]
#[test]
fn a_link_uses_the_rules_of_its_target() {
    isolated("a_link_uses_the_rules_of_its_target", || {
        use std::os::unix::fs::symlink;
        let dir = repo();
        let root = dir.path();
        environment(root, "dev");
        write(root, "keys/dev", "A=1\n");
        write(root, ".gitignore", "/.env.dev\n");
        symlink("keys/dev", root.join(".env.dev")).unwrap();
        let error = save(root, "dev", false).unwrap_err();
        assert_eq!(error.args(), [("path", "keys/dev".to_owned())]);
        save(root, "dev", true).unwrap();
        let ignore = fs::read_to_string(root.join(".gitignore")).unwrap();
        assert_eq!(ignore, "/.env.dev\n/keys/dev\n");
        let text = fs::read_to_string(root.join("keys/dev")).unwrap();
        assert_eq!(text, format!("A=1\ntoken={VALUE}\n"));
        assert!(
            fs::symlink_metadata(root.join(".env.dev"))
                .unwrap()
                .is_symlink()
        );
        assert_hidden(root);
    });
}

#[cfg(unix)]
#[test]
fn a_gitignore_outside_the_collection_does_not_change() {
    isolated("a_gitignore_outside_the_collection_does_not_change", || {
        use std::os::unix::fs::symlink;
        let dir = repo();
        let root = dir.path().join("c");
        environment(&root, "dev");
        write(dir.path(), "shared", "x\n");
        symlink("../shared", root.join(".gitignore")).unwrap();
        let error = save(&root, "dev", true).unwrap_err();
        assert_eq!(error.key(), "error.file.outside_collection");
        assert_eq!(
            fs::read_to_string(dir.path().join("shared")).unwrap(),
            "x\n"
        );
        assert!(!root.join(".env.dev").exists());
    });
}

#[test]
fn a_secret_file_outside_the_collection_gets_no_line() {
    isolated("a_secret_file_outside_the_collection_gets_no_line", || {
        let dir = repo();
        let root = dir.path().join("c");
        let text = "name: dev\ndotEnvFilePath: ../team.env\n";
        write(&root, "environments/dev.yml", text);
        write(dir.path(), "team.env", "A=1\n");
        let mut access = PathAccess::default();
        access.permit(dir.path());
        let collection = Collection::scan(&root, &access).unwrap();
        let mut document = collection.open_environment("dev").unwrap();
        let changes = [SecretChange {
            name: "A".into(),
            value: VALUE.into(),
            replace: true,
        }];
        let result = collection.save_environment(&mut document, &changes, options(true));
        let error = result.unwrap_err();
        assert_eq!(error.key(), "error.environment.secret_file_not_ignored");
        // An absolute path tells that `.gitignore` cannot correct this.
        assert!(Path::new(&error.args()[0].1).is_absolute());
        assert_eq!(
            fs::read_to_string(dir.path().join("team.env")).unwrap(),
            "A=1\n"
        );
        assert!(!root.join(".gitignore").exists());
    });
}

/// The `PATH` has no `git` program.
#[test]
fn a_system_without_git_writes_only_outside_a_repository() {
    isolated_with(
        "a_system_without_git_writes_only_outside_a_repository",
        &[("PATH", "/none")],
        || {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            environment(root, "dev");
            assert_eq!(
                secret_file_state(&root.join(".env")),
                SecretFileState::NoRepository
            );
            save(root, "dev", false).unwrap();
            fs::create_dir(root.join(".git")).unwrap();
            let before = files(root);
            let error = save(root, "dev", true);
            // The value is already there, so nothing changes and no check is necessary.
            assert!(error.is_ok());
            fs::write(root.join(".env.dev"), "").unwrap();
            let error = save(root, "dev", true).unwrap_err();
            assert_eq!(error.key(), "error.environment.secret_file_unchecked");
            assert_eq!(files(root).len(), before.len());
        },
    );
}

#[test]
fn a_rename_keeps_the_secret_hidden() {
    isolated("a_rename_keeps_the_secret_hidden", || {
        let dir = repo();
        let root = dir.path();
        environment(root, "dev");
        save(root, "dev", true).unwrap();
        let collection = Collection::scan(root, &PathAccess::default()).unwrap();
        let before = files(root);
        let error = collection
            .rename_environment("dev", "test", options(false))
            .unwrap_err();
        assert_eq!(error.key(), "error.environment.secret_file_not_ignored");
        assert_eq!(error.args(), [("path", ".env.test".to_owned())]);
        assert_eq!(files(root), before);
        collection
            .rename_environment("dev", "test", options(true))
            .unwrap();
        assert!(!root.join(".env.dev").exists());
        let text = fs::read_to_string(root.join(".env.test")).unwrap();
        assert!(text.contains(VALUE));
        assert_hidden(root);

        // A file without a value needs no rule.
        environment(root, "empty");
        write(root, ".env.empty", "# nothing\nA=\n");
        collection
            .rename_environment("empty", "blank", options(false))
            .unwrap();
        assert!(root.join(".env.blank").exists());
    });
}
