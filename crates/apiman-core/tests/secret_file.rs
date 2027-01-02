//! The write of a secret file (feature 007, R4, FR-050).

use std::path::Path;

use apiman_core::variables::dotenv::{DotenvDocument, DotenvValues};

fn document(text: &str) -> DotenvDocument {
    DotenvDocument::parse(text.to_owned(), Path::new(".env")).unwrap()
}

fn parsed(text: &str, name: &str) -> Option<String> {
    let values = DotenvValues::parse(text, Path::new(".env")).unwrap();
    values.get(name).map(str::to_owned)
}

/// The list in research.md, R4.
const VALUES: [&str; 23] = [
    "",
    "abc",
    "https://a.test/x?y=1",
    "a b",
    " a ",
    "a#b",
    "a #b",
    "#a",
    "a\"b",
    "it's",
    "'a'",
    "\"a\"",
    "it's \"x\"",
    "a\\nb",
    "it's a\\nb",
    "a\nb",
    "a\r\nb",
    "a\tb",
    "$HOME ${X}",
    "{{host}}",
    "é 日本",
    "a=b==",
    "it's\\",
];

#[test]
fn each_value_comes_back_in_each_kind_of_line() {
    let files = [
        "",
        "A=old\n",
        "A=\n",
        "A=old # note\n",
        "A= # note\n",
        "A=\"o # \\\" d\"# note\n",
        "  export A = 'old' # note\n",
        "A=first\nB=b\nA=old\nC=c",
        "\u{feff}A=old\r\nB=b\r\n",
    ];
    for file in files {
        for value in VALUES {
            let mut document = document(file);
            document.set("A", value).unwrap();
            let text = document.text();
            assert_eq!(parsed(text, "A").as_deref(), Some(value), "{text:?}");
            assert_eq!(document.get("A"), Some(value));
            for name in ["B", "C"] {
                assert_eq!(parsed(text, name), parsed(file, name), "{text:?}");
            }
            if file.contains("# note") {
                assert!(text.contains("# note"), "{text:?}");
            }
            // A second write of the same value changes nothing.
            let before = text.to_owned();
            document.set("A", value).unwrap();
            assert_eq!(document.text(), before);
        }
    }
}

#[test]
fn a_change_keeps_each_other_byte() {
    let file = "\u{feff}# A=1\r\n\r\nexport  A =  old  # note\r\nB='b'\r\n";
    let mut document = document(file);
    document.set("A", "new").unwrap();
    assert_eq!(document.text(), file.replace("old", "new"));
    document.set("N", "x").unwrap();
    assert!(document.text().ends_with("B='b'\r\nN=x\r\n"));
}

#[test]
fn the_last_line_of_a_repeated_name_changes() {
    let mut document = document("A=1\nA=2\n#A=3\n");
    document.set("A", "4").unwrap();
    assert_eq!(document.text(), "A=1\nA=4\n#A=3\n");
}

#[test]
fn a_new_entry_comes_after_a_line_without_an_end() {
    for (file, expected) in [
        ("", "N=x\n"),
        ("\u{feff}", "\u{feff}N=x\n"),
        ("A=1", "A=1\nN=x\n"),
        ("A=1\r\nB=2", "A=1\r\nB=2\r\nN=x\r\n"),
        ("# only a comment", "# only a comment\nN=x\n"),
    ] {
        let mut document = document(file);
        document.set("N", "x").unwrap();
        assert_eq!(document.text(), expected);
    }
}

#[test]
fn the_simple_form_is_used_only_for_simple_text() {
    for (value, line) in [
        ("", "A=''\n"),
        ("abc-1.2/x", "A=abc-1.2/x\n"),
        ("a b", "A='a b'\n"),
        ("it's\n", "A=\"it's\\n\"\n"),
    ] {
        let mut document = document("");
        document.set("A", value).unwrap();
        assert_eq!(document.text(), line);
    }
}
