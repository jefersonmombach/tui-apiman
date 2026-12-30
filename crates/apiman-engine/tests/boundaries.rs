//! SC-005: `apiman-engine` has no TUI crates and no protocol crates.

use std::collections::BTreeSet;
use std::process::Command;

fn cargo_tree(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO"))
        .args(["tree", "-p", "apiman-engine", "--prefix", "none"])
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

#[test]
fn direct_dependencies_match_the_plan() {
    let tree = cargo_tree(&["--edges", "normal", "--depth", "1"]);
    let expected = ["apiman-core", "regex-lite", "serde", "serde_json", "tokio"];
    assert_eq!(names(&tree), BTreeSet::from(expected));
}

#[test]
fn full_tree_has_no_tui_or_protocol_crates() {
    let tree = cargo_tree(&["--edges", "normal"]);
    for name in names(&tree) {
        assert!(!["crossterm", "ratatui", "tui"].contains(&name), "{name}");
        assert!(!name.starts_with("apiman-proto-"), "{name}");
        assert_ne!(name, "apiman-tui");
    }
}

#[test]
fn tokio_has_only_the_allowed_features() {
    let tree = cargo_tree(&["--edges", "normal,features", "--invert", "tokio"]);
    let enabled: BTreeSet<&str> = tree
        .lines()
        .filter_map(|line| line.strip_prefix("tokio feature \""))
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert!(enabled.contains("sync"), "{tree}");
    for feature in ["full", "net", "process", "rt", "rt-multi-thread"] {
        assert!(!enabled.contains(feature), "{feature}");
    }
}
