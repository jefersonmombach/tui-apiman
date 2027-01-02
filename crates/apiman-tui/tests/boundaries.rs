//! FR-010 and FR-094: `apiman-tui` has no protocol crate and no protocol names in its source.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The built-in protocol identifiers.
const PROTOCOL_NAMES: [&str; 4] = ["http", "graphql", "grpc", "websocket"];

/// Dotted payload paths of the protocol descriptors.
const PAYLOAD_PATHS: [&str; 3] = ["body.", "auth.", "settings."];

fn cargo_tree(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO"))
        .args(["tree", "-p", "apiman-tui", "--prefix", "none"])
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

fn source_files(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn no_protocol_crate_in_the_normal_or_development_tree() {
    for tree in [
        cargo_tree(&["--edges", "normal"]),
        cargo_tree(&["--edges", "all"]),
    ] {
        for name in names(&tree) {
            assert!(!name.starts_with("apiman-proto-"), "{name}");
        }
    }
}

#[test]
fn direct_dependencies_match_the_plan() {
    let tree = cargo_tree(&["--edges", "normal", "--depth", "1"]);
    let mut expected = BTreeSet::from([
        "apiman-core",
        "apiman-engine",
        "arboard",
        "base64",
        "crossterm",
        "futures-core",
        "ratatui",
        "tempfile",
        "tokio",
        "unicode-segmentation",
        "unicode-width",
    ]);
    // Linux reads the memory use from a file of the system (feature 006, R17).
    if cfg!(any(target_os = "macos", windows)) {
        expected.insert("memory-stats");
    }
    assert_eq!(names(&tree), expected);
}

#[test]
fn source_has_no_protocol_name_or_payload_path() {
    let mut files = Vec::new();
    source_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(!files.is_empty());
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        for (number, line) in text.lines().enumerate() {
            let location = format!("{}:{}", file.display(), number + 1);
            for word in
                line.split(|character: char| !(character.is_alphanumeric() || character == '_'))
            {
                let lower = word.to_ascii_lowercase();
                assert!(!PROTOCOL_NAMES.contains(&lower.as_str()), "{location}");
            }
            for path in PAYLOAD_PATHS {
                assert!(!line.contains(path), "{location}");
            }
        }
    }
}
