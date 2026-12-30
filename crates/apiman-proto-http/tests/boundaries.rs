//! SC-004: `apiman-proto-http` uses only the planned dependencies.

use std::collections::BTreeSet;
use std::process::Command;

/// The direct normal dependencies of the plan table.
const PLANNED_NORMAL: &[&str] = &[
    "apiman-core",
    "base64",
    "cookie_store",
    "hyper",
    "hyper-util",
    "percent-encoding",
    "rustls",
    "rustls-native-certs",
    "tokio",
    "tokio-rustls",
    "url",
];

/// The direct development dependencies of the plan table.
const PLANNED_DEV: &[&str] = &[
    "apiman-engine",
    "http-body-util",
    "jsonschema",
    "rcgen",
    "roxmltree",
    "serde_json",
    "tempfile",
];

fn cargo_tree(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO"))
        .args(["tree", "-p", "apiman-proto-http", "--prefix", "none"])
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

/// The package names of a tree. The first line is the crate itself.
fn names(tree: &str) -> BTreeSet<String> {
    tree.lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn direct_dependencies_are_exactly_the_plan() {
    let normal = names(&cargo_tree(&["--edges", "normal", "--depth", "1"]));
    let all = names(&cargo_tree(&["--edges", "normal,dev", "--depth", "1"]));
    let planned_normal: BTreeSet<String> = PLANNED_NORMAL
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let planned_all: BTreeSet<String> = PLANNED_NORMAL
        .iter()
        .chain(PLANNED_DEV)
        .map(|name| (*name).to_owned())
        .collect();
    assert_eq!(
        normal, planned_normal,
        "the normal dependencies differ from the plan"
    );
    assert_eq!(
        all, planned_all,
        "the direct dependencies differ from the plan"
    );
}

#[test]
fn full_tree_has_no_forbidden_crates() {
    let tree = cargo_tree(&["--edges", "normal"]);
    for name in names(&tree) {
        let name = name.as_str();
        for forbidden in [
            "openssl",
            "openssl-sys",
            "native-tls",
            "crossterm",
            "ratatui",
        ] {
            assert_ne!(name, forbidden);
        }
        assert!(!name.starts_with("apiman-proto-") || name == "apiman-proto-http");
        assert_ne!(name, "apiman-engine");
        assert_ne!(name, "apiman-tui");
        assert!(!name.starts_with("tui"), "{name}");
    }
}

#[test]
fn tokio_has_only_the_allowed_features() {
    let tree = cargo_tree(&["--edges", "normal"]);
    if !names(&tree).contains("tokio") {
        return;
    }
    let features = cargo_tree(&["--edges", "normal,features", "--invert", "tokio"]);
    let enabled: BTreeSet<&str> = features
        .lines()
        .filter_map(|line| line.strip_prefix("tokio feature \""))
        .filter_map(|rest| rest.split('"').next())
        .collect();
    for feature in ["full", "process", "rt-multi-thread", "signal"] {
        assert!(!enabled.contains(feature), "{feature}");
    }
}
