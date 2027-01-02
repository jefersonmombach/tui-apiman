//! SC-004: `apiman-cli` keeps the dependency list of the plan, with no TUI or C Git crates.

use std::collections::BTreeSet;
use std::process::Command;

fn cargo_tree(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO"))
        .args(["tree", "-p", "apiman-cli", "--prefix", "none"])
        .args(["--offline", "--locked"])
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn names(tree: &str) -> BTreeSet<&str> {
    tree.lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .collect()
}

/// The direct normal dependencies of each feature set.
fn expected(http: bool, tui: bool) -> BTreeSet<&'static str> {
    let mut names = BTreeSet::from(["apiman-core", "apiman-engine", "lexopt", "tokio"]);
    if http {
        names.insert("apiman-proto-http");
    }
    if tui {
        names.insert("apiman-tui");
    }
    // The console colors of Windows need the ANSI switch of `anstyle-query` (R13).
    if cfg!(windows) {
        names.insert("anstyle-query");
    }
    names
}

#[test]
fn direct_dependencies_match_the_plan_without_features() {
    let tree = cargo_tree(&["--no-default-features", "--edges", "normal", "--depth", "1"]);
    assert_eq!(names(&tree), expected(false, false));
}

#[test]
fn direct_dependencies_match_the_plan_with_http() {
    let tree = cargo_tree(&[
        "--no-default-features",
        "--features",
        "http",
        "--edges",
        "normal",
        "--depth",
        "1",
    ]);
    assert_eq!(names(&tree), expected(true, false));
}

#[test]
fn direct_dependencies_match_the_plan_with_tui() {
    let tree = cargo_tree(&[
        "--no-default-features",
        "--features",
        "tui",
        "--edges",
        "normal",
        "--depth",
        "1",
    ]);
    assert_eq!(names(&tree), expected(false, true));
}

#[test]
fn direct_dependencies_match_the_plan_with_tui_and_http() {
    let tree = cargo_tree(&[
        "--no-default-features",
        "--features",
        "tui,http",
        "--edges",
        "normal",
        "--depth",
        "1",
    ]);
    assert_eq!(names(&tree), expected(true, true));
}

#[test]
fn http_preset_has_no_tui_crate() {
    let tree = cargo_tree(&[
        "--no-default-features",
        "--features",
        "http",
        "--edges",
        "normal",
    ]);
    for banned in [
        "apiman-tui",
        "ratatui",
        "crossterm",
        "arboard",
        "memory-stats",
    ] {
        assert!(!names(&tree).contains(banned), "{banned}");
    }
}

#[test]
fn tui_presets_do_not_enable_tokio_process_or_multi_thread() {
    for features in ["tui", "tui,http"] {
        let tree = cargo_tree(&[
            "--no-default-features",
            "--features",
            features,
            "--edges",
            "normal,features",
            "--invert",
            "tokio",
        ]);
        let enabled: BTreeSet<&str> = tree
            .lines()
            .filter_map(|line| line.strip_prefix("tokio feature \""))
            .filter_map(|rest| rest.split('"').next())
            .collect();
        for feature in ["process", "rt-multi-thread"] {
            assert!(!enabled.contains(feature), "{features}: {feature}");
        }
    }
}

#[test]
fn full_trees_have_no_tui_no_openssl_and_no_libgit2() {
    for features in [
        &["--no-default-features"][..],
        &["--no-default-features", "--features", "http"],
    ] {
        let mut args = features.to_vec();
        args.extend(["--edges", "normal"]);
        let tree = cargo_tree(&args);
        for name in names(&tree) {
            for banned in [
                "crossterm",
                "ratatui",
                "memory-stats",
                "openssl",
                "openssl-sys",
                "native-tls",
                "git2",
                "libgit2-sys",
            ] {
                assert_ne!(name, banned, "{tree}");
            }
            assert!(!name.starts_with("apiman-tui"), "{name}");
        }
    }
}

#[test]
fn without_features_no_protocol_crate_is_present() {
    let tree = cargo_tree(&["--no-default-features", "--edges", "normal"]);
    for name in names(&tree) {
        assert!(!name.starts_with("apiman-proto-"), "{name}");
    }
}

#[test]
fn tokio_has_only_the_allowed_features() {
    let tree = cargo_tree(&[
        "--no-default-features",
        "--edges",
        "normal,features",
        "--invert",
        "tokio",
    ]);
    let enabled: BTreeSet<&str> = tree
        .lines()
        .filter_map(|line| line.strip_prefix("tokio feature \""))
        .filter_map(|rest| rest.split('"').next())
        .collect();
    for feature in ["full", "process", "rt-multi-thread"] {
        assert!(!enabled.contains(feature), "{feature}");
    }
}
