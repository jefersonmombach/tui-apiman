//! Deterministic YAML writer.
//!
//! The output depends only on the node tree and the file kind.

use super::schema::{Def, FileKind};
use super::{Node, Scalar, resolves_to_non_string};

const INDENT: usize = 2;

/// Writes one collection file. Known keys get the canonical order. Unknown keys come last,
/// in source order.
pub fn emit(root: &Node, kind: FileKind) -> String {
    let def = Some(kind.definition(root));
    let mut out = String::new();
    match root {
        Node::Mapping(entries) if !entries.is_empty() => {
            mapping(&mut out, entries, def, 0, false);
        }
        Node::Sequence(items) if !items.is_empty() => sequence(&mut out, items, def, 0, false),
        Node::Scalar(scalar) => {
            // A block at the root has no parent indentation, so use quotes.
            out.push_str(&inline(scalar));
            out.push('\n');
        }
        Node::Mapping(_) => out.push_str("{}\n"),
        Node::Sequence(_) => out.push_str("[]\n"),
    }
    out
}

fn pad(out: &mut String, indent: usize) {
    out.extend(std::iter::repeat_n(' ', indent));
}

/// Writes the entries of a block mapping. `inline_first` continues the current line.
fn mapping(
    out: &mut String,
    entries: &[(String, Node)],
    def: Option<&'static Def>,
    indent: usize,
    inline_first: bool,
) {
    let def = def.map(|def| def.select(entries));
    let mut ordered: Vec<_> = entries
        .iter()
        .map(|(key, value)| {
            let found = def.and_then(|def| def.find(key));
            let (rank, child) = found.unwrap_or((usize::MAX, None));
            (rank, key, value, child)
        })
        .collect();
    // The sort is stable.
    ordered.sort_by_key(|entry| entry.0);
    for (index, (_, key, value, child)) in ordered.into_iter().enumerate() {
        if index > 0 || !inline_first {
            // A blank line separates the top-level sections.
            if indent == 0 && index > 0 {
                out.push('\n');
            }
            pad(out, indent);
        }
        out.push_str(&key_text(key));
        out.push(':');
        match value {
            Node::Mapping(entries) if !entries.is_empty() => {
                out.push('\n');
                mapping(out, entries, child, indent + INDENT, false);
            }
            Node::Sequence(items) if !items.is_empty() => {
                out.push('\n');
                sequence(out, items, child, indent + INDENT, false);
            }
            _ => leaf(out, value, indent),
        }
    }
}

fn sequence(
    out: &mut String,
    items: &[Node],
    def: Option<&'static Def>,
    indent: usize,
    inline_first: bool,
) {
    for (index, item) in items.iter().enumerate() {
        if index > 0 || !inline_first {
            pad(out, indent);
        }
        out.push('-');
        match item {
            Node::Mapping(entries) if !entries.is_empty() => {
                out.push(' ');
                mapping(out, entries, def, indent + INDENT, true);
            }
            Node::Sequence(items) if !items.is_empty() => {
                out.push(' ');
                sequence(out, items, def, indent + INDENT, true);
            }
            _ => leaf(out, item, indent),
        }
    }
}

/// Writes a scalar or an empty collection after `key:` or `-`, and ends the line.
fn leaf(out: &mut String, node: &Node, indent: usize) {
    match node {
        Node::Mapping(_) => out.push_str(" {}\n"),
        Node::Sequence(_) => out.push_str(" []\n"),
        // An empty plain scalar is a null without text.
        Node::Scalar(scalar) if !scalar.quoted && scalar.text.is_empty() => out.push('\n'),
        Node::Scalar(scalar) if fits_block(&scalar.text) => block(out, &scalar.text, indent),
        Node::Scalar(scalar) => {
            out.push(' ');
            out.push_str(&inline(scalar));
            out.push('\n');
        }
    }
}

/// True if a literal block can hold the text without a change.
fn fits_block(text: &str) -> bool {
    text.contains('\n')
        && !text.ends_with("\n\n")
        && text.bytes().any(|byte| byte != b'\n')
        && !text
            .chars()
            .any(|c| c != '\n' && c != '\t' && is_special(c))
}

fn block(out: &mut String, text: &str, indent: usize) {
    let (body, chomping) = match text.strip_suffix('\n') {
        Some(body) => (body, ""),
        None => (text, "-"),
    };
    out.push_str(" |");
    // The parser cannot detect the indentation if the content starts with white space.
    if body.trim_start_matches('\n').starts_with([' ', '\t']) {
        out.push_str(&INDENT.to_string());
    }
    out.push_str(chomping);
    out.push('\n');
    for line in body.split('\n') {
        if !line.is_empty() {
            pad(out, indent + INDENT);
            out.push_str(line);
        }
        out.push('\n');
    }
}

/// Characters that only a double-quoted scalar can hold.
fn is_special(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}'
        )
}

/// True if the text reads back as the same text without quotes.
fn is_safe_plain(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let indicator = match first {
        '-' | '?' | ':' => matches!(chars.next(), None | Some(' ')),
        _ => ",[]{}#&*!|>'\"%@`".contains(first),
    };
    !indicator
        && text.trim() == text
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.ends_with(':')
        && !text.starts_with("---")
        && !text.starts_with("...")
        && !text.chars().any(is_special)
}

fn quote(text: &str) -> String {
    if text.contains('"') && !text.contains('\'') && !text.chars().any(is_special) {
        return format!("'{text}'");
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if is_special(c) => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn inline(scalar: &Scalar) -> String {
    let text = &scalar.text;
    // A quoted string that reads as null, boolean, or number must keep its quotes.
    let needs_type = scalar.quoted && resolves_to_non_string(text);
    if is_safe_plain(text) && !needs_type {
        text.clone()
    } else {
        quote(text)
    }
}

fn key_text(key: &str) -> String {
    if is_safe_plain(key) {
        key.to_owned()
    } else {
        quote(key)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::yaml::parse::parse;

    fn round_trip(node: &Node) -> String {
        let text = emit(node, FileKind::Collection);
        let parsed = parse(&text, Path::new("a.yml"));
        assert_eq!(
            parsed.map(|parsed| parsed.node).as_ref(),
            Ok(node),
            "{text}"
        );
        text
    }

    fn entry(value: Node) -> Node {
        Node::Mapping(vec![
            ("k".into(), value.clone()),
            ("list".into(), Node::Sequence(vec![value.clone()])),
            (
                "deep".into(),
                Node::Sequence(vec![Node::Mapping(vec![
                    ("a".into(), value.clone()),
                    ("b".into(), value),
                ])]),
            ),
            ("last".into(), Node::plain("1")),
        ])
    }

    #[test]
    fn strings_survive_a_write() {
        for text in [
            "",
            "plain text",
            "1",
            "1.5",
            "true",
            "null",
            "~",
            " lead",
            "trail ",
            "- item",
            "-",
            "-1x",
            "a: b",
            "a #b",
            "end:",
            "{{host}}/x",
            "[x]",
            "#c",
            "*alias",
            "%x",
            "say \"hi\"",
            "it's \"both\"",
            "back\\slash",
            "---",
            "tab\there",
            "bell\u{7}",
            "line\u{2028}sep",
            "nel\u{85}",
            "two\nlines",
            "final\n",
            "blank\n\nline\n",
            "keep\n\n",
            "\n",
            "\nstarts empty",
            "  indented\nfirst",
            "\ttab\nfirst",
            "\n  indented",
            "spaces\n   \nline",
            "trailing space \nline ",
            "cr\r\nlf",
            "é ü 日本",
        ] {
            round_trip(&entry(Node::string(text)));
        }
        round_trip(&Node::Mapping(vec![
            ("odd: key".into(), Node::plain("1")),
            ("".into(), Node::string("x")),
            ("multi\nline".into(), Node::Sequence(Vec::new())),
            ("true".into(), Node::mapping()),
        ]));
    }

    #[test]
    fn plain_scalars_keep_their_text() {
        for text in ["1.0", "0x1F", "true", "null", "~", "word", ""] {
            round_trip(&entry(Node::plain(text)));
        }
        let parsed = parse("a:\nb:\n  -\n", Path::new("a.yml")).unwrap().node;
        round_trip(&parsed);
    }

    #[test]
    fn follows_the_layout_rules() {
        let node = parse(
            "info: {name: x}\nopencollection: 1.0.0\nextensions: {b: [[1, 2]], a: '\"a\" said'}\n",
            Path::new("a.yml"),
        )
        .unwrap()
        .node;
        assert_eq!(
            emit(&node, FileKind::Collection),
            "opencollection: 1.0.0\n\ninfo:\n  name: x\n\nextensions:\n  b:\n    - - 1\n      - 2\n  a: '\"a\" said'\n"
        );
    }
}
