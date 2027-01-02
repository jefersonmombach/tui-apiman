//! SC-004: `apiman-core` has no network, protocol, TUI, or async runtime crates.

use std::collections::BTreeSet;
use std::process::Command;

const FORBIDDEN: &[&str] = &[
    "async-std",
    "crossterm",
    "curl",
    "h2",
    "hyper",
    "isahc",
    "mio",
    "native-tls",
    "openssl",
    "quinn",
    "ratatui",
    "reqwest",
    "rustls",
    "smol",
    "socket2",
    "tokio",
    "tonic",
    "tungstenite",
    "tui",
    "ureq",
];

/// The crate names in the normal dependency tree of `apiman-core`, without the root.
fn tree(extra: &[&str]) -> BTreeSet<String> {
    let output = Command::new(env!("CARGO"))
        .args(["tree", "-p", "apiman-core", "--edges", "normal"])
        .args(["--prefix", "none", "--offline", "--locked"])
        .args(extra)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn direct_dependencies_match_the_plan() {
    // `rustix` is the Unix signal interface of the Git timeout (R2).
    // `base64`, `getrandom`, and `sha2` are for the PKCE secret of a sign-in (006, R4).
    let mut expected = vec![
        "aho-corasick",
        "base64",
        "getrandom",
        "granit-parser",
        "sha2",
        "tempfile",
    ];
    if cfg!(unix) {
        expected.push("rustix");
    }
    expected.sort_unstable();
    assert_eq!(
        tree(&["--depth", "1"]),
        expected.into_iter().map(String::from).collect()
    );
}

#[test]
fn full_tree_has_no_forbidden_crates() {
    for name in tree(&[]) {
        assert!(!FORBIDDEN.contains(&name.as_str()), "{name}");
        assert!(!name.starts_with("apiman-"), "{name}");
    }
}
