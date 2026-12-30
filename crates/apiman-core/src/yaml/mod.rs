//! YAML node tree.

pub mod emit;
pub mod parse;
pub mod schema;
pub(crate) mod view;

/// A scalar value with its source text.
///
/// Two scalars are equal when their text and their type are equal. Quotes around a text
/// that is a string without them make no difference.
#[derive(Clone, Debug)]
pub struct Scalar {
    /// The text after YAML escape processing.
    pub text: String,
    /// True for quoted and block text. Such text is always a string.
    pub quoted: bool,
}

impl Scalar {
    fn is_string(&self) -> bool {
        self.quoted || !resolves_to_non_string(&self.text)
    }
}

impl PartialEq for Scalar {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.is_string() == other.is_string()
    }
}

impl Eq for Scalar {}

/// True if the plain form of a text is a null, a boolean, or a number.
pub(crate) fn resolves_to_non_string(text: &str) -> bool {
    let node = Node::plain(text);
    node.is_null() || node.as_bool().is_some() || node.as_f64().is_some()
}

/// One node of a YAML document. Mappings keep the source order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Scalar(Scalar),
    Sequence(Vec<Node>),
    Mapping(Vec<(String, Node)>),
}

impl Node {
    /// A plain scalar with the given source text.
    pub fn plain(text: impl Into<String>) -> Self {
        Self::Scalar(Scalar {
            text: text.into(),
            quoted: false,
        })
    }

    /// A scalar that is always a string.
    pub fn string(text: impl Into<String>) -> Self {
        Self::Scalar(Scalar {
            text: text.into(),
            quoted: true,
        })
    }

    /// An empty mapping.
    pub fn mapping() -> Self {
        Self::Mapping(Vec::new())
    }

    /// The text of a scalar, whatever its type.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Scalar(scalar) => Some(&scalar.text),
            _ => None,
        }
    }

    fn plain_text(&self) -> Option<&str> {
        match self {
            Self::Scalar(scalar) if !scalar.quoted => Some(&scalar.text),
            _ => None,
        }
    }

    /// True for a plain `null` of the YAML 1.2 core schema.
    pub fn is_null(&self) -> bool {
        matches!(self.plain_text(), Some("" | "~" | "null" | "Null" | "NULL"))
    }

    /// The value of a plain boolean.
    pub fn as_bool(&self) -> Option<bool> {
        match self.plain_text()? {
            "true" | "True" | "TRUE" => Some(true),
            "false" | "False" | "FALSE" => Some(false),
            _ => None,
        }
    }

    /// The value of a plain integer.
    pub fn as_i64(&self) -> Option<i64> {
        let text = self.plain_text()?;
        let radix = |digits: &str, radix| {
            digits
                .bytes()
                .next()
                .filter(u8::is_ascii_alphanumeric)
                .and_then(|_| i64::from_str_radix(digits, radix).ok())
        };
        if let Some(digits) = text.strip_prefix("0x") {
            radix(digits, 16)
        } else if let Some(digits) = text.strip_prefix("0o") {
            radix(digits, 8)
        } else {
            text.parse().ok()
        }
    }

    /// The value of a plain number.
    pub fn as_f64(&self) -> Option<f64> {
        if let Some(integer) = self.as_i64() {
            return Some(integer as f64);
        }
        let text = self.plain_text()?;
        match text {
            ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => Some(f64::INFINITY),
            "-.inf" | "-.Inf" | "-.INF" => Some(f64::NEG_INFINITY),
            ".nan" | ".NaN" | ".NAN" => Some(f64::NAN),
            // Rust also accepts words such as "inf", which YAML does not.
            _ if text.bytes().any(|byte| byte.is_ascii_digit()) => text.parse().ok(),
            _ => None,
        }
    }

    /// The items of a sequence.
    pub fn as_sequence(&self) -> Option<&[Node]> {
        match self {
            Self::Sequence(items) => Some(items),
            _ => None,
        }
    }

    /// The entries of a mapping, in order.
    pub fn as_mapping(&self) -> Option<&[(String, Node)]> {
        match self {
            Self::Mapping(entries) => Some(entries),
            _ => None,
        }
    }

    /// The value of a mapping key.
    pub fn get(&self, key: &str) -> Option<&Node> {
        self.as_mapping()?
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// The value at a chain of mapping keys.
    pub fn get_path(&self, keys: &[&str]) -> Option<&Node> {
        keys.iter().try_fold(self, |node, key| node.get(key))
    }

    /// Sets a mapping value. An existing key keeps its position. A new key goes before the
    /// first key that follows it in `order`. Returns false if this node is not a mapping.
    pub fn insert_ordered(&mut self, key: &str, value: Node, order: &[&str]) -> bool {
        let Self::Mapping(entries) = self else {
            return false;
        };
        if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
            entry.1 = value;
            return true;
        }
        let rank = |name: &str| order.iter().position(|known| *known == name);
        let index = rank(key)
            .and_then(|new| {
                entries
                    .iter()
                    .position(|(name, _)| rank(name).is_none_or(|old| old > new))
            })
            .unwrap_or(entries.len());
        entries.insert(index, (key.to_owned(), value));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_scalars_follow_the_core_schema() {
        assert!(Node::plain("~").is_null());
        assert!(!Node::string("null").is_null());
        assert_eq!(Node::plain("True").as_bool(), Some(true));
        assert_eq!(Node::plain("yes").as_bool(), None);
        assert_eq!(Node::plain("0x1F").as_i64(), Some(31));
        assert_eq!(Node::plain("0x+1").as_i64(), None);
        assert_eq!(Node::string("1").as_i64(), None);
        assert_eq!(Node::plain("1.5").as_f64(), Some(1.5));
        assert_eq!(Node::plain("inf").as_f64(), None);
        assert_eq!(Node::plain("1.0").as_str(), Some("1.0"));
        assert_eq!(Node::plain("a"), Node::string("a"));
        assert_ne!(Node::plain("1"), Node::string("1"));
    }

    #[test]
    fn ordered_insert_respects_the_order() {
        let order = ["a", "b", "c"];
        let mut node = Node::mapping();
        for key in ["c", "x", "a", "b"] {
            assert!(node.insert_ordered(key, Node::plain(key), &order));
        }
        let keys: Vec<_> = node
            .as_mapping()
            .unwrap()
            .iter()
            .map(|(key, _)| key.as_str())
            .collect();
        assert_eq!(keys, ["a", "b", "c", "x"]);
        assert_eq!(node.get_path(&["b"]), Some(&Node::plain("b")));
        assert!(!Node::plain("a").insert_ordered("a", Node::mapping(), &order));
    }
}
