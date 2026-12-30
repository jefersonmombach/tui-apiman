//! YAML events to nodes.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use granit_parser::{Event, Marker, Parser, ScalarStyle, Span, Tag};

use super::{Node, Scalar};
use crate::error::{CoreError, Limit};
use crate::limits::{MAX_YAML_DEPTH, MAX_YAML_EXPANDED_BYTES, MAX_YAML_FILE_BYTES, MAX_YAML_NODES};

/// A parsed YAML document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// The root node. An empty document gives a null scalar.
    pub node: Node,
    /// The number of comments in the text.
    pub comment_count: usize,
}

/// The cost of one node tree: nodes, text bytes, and collection levels.
#[derive(Clone, Copy, Default)]
struct Cost {
    nodes: usize,
    bytes: usize,
    height: usize,
}

struct Frame {
    anchor: usize,
    cost: Cost,
    content: Content,
}

enum Content {
    Sequence(Vec<Node>),
    Mapping {
        entries: Vec<(String, Node)>,
        keys: HashSet<String>,
        pending: Option<String>,
    },
}

struct Builder<'a> {
    path: &'a Path,
    stack: Vec<Frame>,
    anchors: HashMap<usize, (Node, Cost)>,
    root: Option<Node>,
    total: Cost,
    anchored: Cost,
}

impl Builder<'_> {
    fn syntax(&self, mark: Marker) -> CoreError {
        CoreError::YamlSyntax {
            path: self.path.to_path_buf(),
            line: mark.line(),
            column: mark.col() + 1,
        }
    }

    fn limit(&self, limit: Limit) -> CoreError {
        CoreError::LimitExceeded {
            path: self.path.to_path_buf(),
            limit,
        }
    }

    fn expects_key(&self) -> bool {
        matches!(
            self.stack.last(),
            Some(Frame {
                content: Content::Mapping { pending: None, .. },
                ..
            })
        )
    }

    fn charge(&mut self, cost: Cost) -> Result<(), CoreError> {
        self.total.nodes += cost.nodes;
        self.total.bytes += cost.bytes;
        if self.total.nodes > MAX_YAML_NODES {
            return Err(self.limit(Limit::Nodes));
        }
        if self.total.bytes > MAX_YAML_EXPANDED_BYTES {
            return Err(self.limit(Limit::TextBytes));
        }
        Ok(())
    }

    /// Keeps a copy of an anchored node. The copies have their own budget.
    fn remember(&mut self, anchor: usize, node: &Node, cost: Cost) -> Result<(), CoreError> {
        if anchor == 0 {
            return Ok(());
        }
        self.anchored.nodes += cost.nodes;
        self.anchored.bytes += cost.bytes;
        if self.anchored.nodes > MAX_YAML_NODES || self.anchored.bytes > MAX_YAML_EXPANDED_BYTES {
            return Err(self.limit(Limit::Anchors));
        }
        self.anchors.insert(anchor, (node.clone(), cost));
        Ok(())
    }

    /// Adds one content event to the tree.
    fn event(&mut self, event: Event<'_>, span: Span) -> Result<(), CoreError> {
        let mark = span.start;
        match event {
            Event::Scalar {
                value,
                style,
                anchor_id,
                tag,
                ..
            } => {
                if tag.as_ref().is_some_and(|tag| !tag.is_yaml_core_schema()) {
                    return Err(self.syntax(mark));
                }
                let string_tag = tag.is_some_and(|tag| tag.is_yaml_core_schema_tag("str"));
                let cost = Cost {
                    nodes: 1,
                    bytes: value.len(),
                    height: 0,
                };
                self.charge(cost)?;
                let quoted = string_tag || !matches!(style, ScalarStyle::Plain { .. });
                // The parser reports `~` for an empty value. Keep the source text.
                let empty = !quoted && span.start.index() == span.end.index();
                let text = if empty {
                    String::new()
                } else {
                    value.into_owned()
                };
                let node = Node::Scalar(Scalar { text, quoted });
                self.remember(anchor_id, &node, cost)?;
                self.place(node, cost, mark)?;
            }
            Event::SequenceStart { anchor_id, tag, .. } => {
                let content = Content::Sequence(Vec::new());
                self.open(anchor_id, tag.as_deref(), content, mark)?;
            }
            Event::MappingStart { anchor_id, tag, .. } => {
                let content = Content::Mapping {
                    entries: Vec::new(),
                    keys: HashSet::new(),
                    pending: None,
                };
                self.open(anchor_id, tag.as_deref(), content, mark)?;
            }
            Event::SequenceEnd { .. } | Event::MappingEnd { .. } => self.close(mark)?,
            Event::Alias { anchor_id, .. } => {
                // An anchor that is still open is not in the map, so no node contains itself.
                let Some((_, cost)) = self.anchors.get(&anchor_id) else {
                    return Err(self.syntax(mark));
                };
                let cost = *cost;
                if self.stack.len() + cost.height > MAX_YAML_DEPTH {
                    return Err(self.limit(Limit::NestingDepth));
                }
                self.charge(cost)?;
                let node = self.anchors[&anchor_id].0.clone();
                self.place(node, cost, mark)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Adds a finished node to its parent.
    fn place(&mut self, node: Node, cost: Cost, mark: Marker) -> Result<(), CoreError> {
        let Some(frame) = self.stack.last_mut() else {
            self.root = Some(node);
            return Ok(());
        };
        frame.cost.nodes += cost.nodes;
        frame.cost.bytes += cost.bytes;
        frame.cost.height = frame.cost.height.max(cost.height + 1);
        match &mut frame.content {
            Content::Sequence(items) => items.push(node),
            Content::Mapping {
                entries,
                keys,
                pending,
            } => {
                if let Some(key) = pending.take() {
                    entries.push((key, node));
                } else {
                    let Node::Scalar(key) = node else {
                        return Err(self.syntax(mark));
                    };
                    if !keys.insert(key.text.clone()) {
                        return Err(self.syntax(mark));
                    }
                    *pending = Some(key.text);
                }
            }
        }
        Ok(())
    }

    fn open(
        &mut self,
        anchor: usize,
        tag: Option<&Tag>,
        content: Content,
        mark: Marker,
    ) -> Result<(), CoreError> {
        if tag.is_some_and(|tag| !tag.is_yaml_core_schema()) || self.expects_key() {
            return Err(self.syntax(mark));
        }
        if self.stack.len() >= MAX_YAML_DEPTH {
            return Err(self.limit(Limit::NestingDepth));
        }
        let cost = Cost {
            nodes: 1,
            bytes: 0,
            height: 1,
        };
        self.charge(cost)?;
        self.stack.push(Frame {
            anchor,
            cost,
            content,
        });
        Ok(())
    }

    fn close(&mut self, mark: Marker) -> Result<(), CoreError> {
        let Some(frame) = self.stack.pop() else {
            return Err(self.syntax(mark));
        };
        let node = match frame.content {
            Content::Sequence(items) => Node::Sequence(items),
            Content::Mapping { entries, .. } => Node::Mapping(entries),
        };
        self.remember(frame.anchor, &node, frame.cost)?;
        self.place(node, frame.cost, mark)
    }
}

/// Parses one YAML document. The `path` identifies the source in errors.
pub fn parse(text: &str, path: &Path) -> Result<Parsed, CoreError> {
    let mut builder = Builder {
        path,
        stack: Vec::new(),
        anchors: HashMap::new(),
        root: None,
        total: Cost::default(),
        anchored: Cost::default(),
    };
    if text.len() as u64 > MAX_YAML_FILE_BYTES {
        return Err(builder.limit(Limit::FileSize));
    }
    let mut parser = Parser::new_from_str(text);
    let mut comment_count = 0;
    let mut documents = 0;
    while let Some(next) = parser.next_event() {
        let (event, span) = next.map_err(|error| builder.syntax(*error.marker()))?;
        let mark = span.start;
        match event {
            Event::Comment { .. } => comment_count += 1,
            Event::DocumentStart { .. } => {
                documents += 1;
                if documents > 1 {
                    return Err(builder.syntax(mark));
                }
            }
            event => builder.event(event, span)?,
        }
    }
    Ok(Parsed {
        node: builder.root.unwrap_or_else(|| Node::plain("")),
        comment_count,
    })
}

/// Reads the value of one key of the root mapping, and stops at the end of that value.
///
/// The parser discards the sections before the key and does not read the text after the
/// value. An anchor in a discarded section is not available.
pub(crate) fn parse_section(
    chars: impl Iterator<Item = char>,
    path: &Path,
    section: &str,
) -> Result<Option<Node>, CoreError> {
    let mut builder = Builder {
        path,
        stack: Vec::new(),
        anchors: HashMap::new(),
        root: None,
        total: Cost::default(),
        anchored: Cost::default(),
    };
    let mut parser = Parser::new_from_iter(chars);
    // Depth 1 is the root mapping. A discarded value adds more levels.
    let mut depth = 0_usize;
    let mut expects_key = true;
    let mut wanted = false;
    let mut building = false;
    while let Some(next) = parser.next_event() {
        let (event, span) = next.map_err(|error| builder.syntax(*error.marker()))?;
        let mark = span.start;
        if matches!(event, Event::Comment { .. }) {
            continue;
        }
        if building {
            builder.event(event, span)?;
            if let Some(node) = builder.root.take() {
                return Ok(Some(node));
            }
            continue;
        }
        match event {
            Event::MappingStart { .. } if depth == 0 => depth = 1,
            Event::Scalar { .. } | Event::SequenceStart { .. } | Event::Alias { .. }
                if depth == 0 =>
            {
                return Ok(None);
            }
            Event::Scalar { value, .. } if depth == 1 && expects_key => {
                wanted = value == section;
                expects_key = false;
            }
            event @ (Event::Scalar { .. }
            | Event::SequenceStart { .. }
            | Event::MappingStart { .. }
            | Event::Alias { .. })
                if depth == 1 && !expects_key && wanted =>
            {
                building = true;
                builder.event(event, span)?;
                if let Some(node) = builder.root.take() {
                    return Ok(Some(node));
                }
            }
            Event::SequenceStart { .. } | Event::MappingStart { .. } => {
                if depth == 1 && expects_key {
                    return Err(builder.syntax(mark));
                }
                depth += 1;
                if depth > MAX_YAML_DEPTH {
                    return Err(builder.limit(Limit::NestingDepth));
                }
            }
            Event::SequenceEnd { .. } | Event::MappingEnd { .. } => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok(None);
                }
                expects_key = depth == 1;
            }
            Event::Scalar { .. } | Event::Alias { .. } if depth == 1 => expects_key = true,
            _ => {}
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CoreError;

    fn read(text: &str) -> Result<Parsed, CoreError> {
        parse(text, Path::new("test.yml"))
    }

    fn key_of(text: &str) -> &'static str {
        read(text).unwrap_err().key()
    }

    #[test]
    fn reads_nodes_styles_and_comments() {
        let parsed = read("# one\na: 1.0\nb: \"2\" # two\nc: [x, !!str 3]\n").unwrap();
        assert_eq!(parsed.comment_count, 2);
        assert_eq!(parsed.node.get("a"), Some(&Node::plain("1.0")));
        assert_eq!(parsed.node.get("b"), Some(&Node::string("2")));
        let items = parsed.node.get("c").unwrap().as_sequence().unwrap();
        assert_eq!(items[1], Node::string("3"));
    }

    #[test]
    fn expands_aliases_into_copies() {
        let node = read("a: &x {k: v}\nb: *x\n").unwrap().node;
        assert_eq!(node.get("a"), node.get("b"));
        assert!(read("").unwrap().node.is_null());
    }

    #[test]
    fn rejects_unsupported_constructs() {
        for text in [
            "a: 1\na: 2\n",
            "? [a]\n: 1\n",
            "? {a: 1}\n: 1\n",
            "a: !custom 1\n",
            "a: !custom [1]\n",
            "a: 1\n---\nb: 2\n",
            "a: [1\n",
            "a: &x [*x]\n",
        ] {
            assert_eq!(key_of(text), "error.yaml.syntax", "{text}");
        }
    }

    #[test]
    fn reports_the_position() {
        let error = read("a: 1\na: 2\n").unwrap_err();
        assert_eq!(error.args()[1], ("line", "2".to_owned()));
    }

    #[test]
    fn stops_an_alias_bomb() {
        let mut text = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
        for level in 1..10 {
            let previous = format!("*a{}", level - 1);
            let items = vec![previous; 10].join(", ");
            text.push_str(&format!("a{level}: &a{level} [{items}]\n"));
        }
        assert_eq!(key_of(&text), "error.limit.nodes");
    }

    #[test]
    fn stops_aliases_of_long_text() {
        let text = format!(
            "a: &a {}\nb: [{}]\n",
            "x".repeat(1024 * 1024),
            vec!["*a"; 40].join(", ")
        );
        assert_eq!(key_of(&text), "error.limit.text_bytes");
    }

    #[test]
    fn stops_deep_nesting() {
        let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        assert!(read(&nested(MAX_YAML_DEPTH)).is_ok());
        assert_eq!(
            key_of(&nested(MAX_YAML_DEPTH + 1)),
            "error.limit.nesting_depth"
        );
        let aliased = format!("a: &a {}\nb: [[[[*a]]]]\n", nested(60));
        assert_eq!(key_of(&aliased), "error.limit.nesting_depth");
    }

    #[test]
    fn english_catalog_parses_and_has_all_core_keys() {
        let node = read(include_str!("../../i18n/en.yml")).unwrap().node;
        for key in CoreError::KEYS {
            assert!(node.get(key).is_some(), "{key}");
        }
    }
}
