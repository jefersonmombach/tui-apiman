//! Merges the changed fields of a model into a tree.
//!
//! The merge keeps the keys that the model does not have, such as descriptions. The writer
//! sorts the keys, so a new key goes at the end.

use std::path::Path;

use super::document::{assertion, capture, header_key};
use crate::protocol::ProtocolKind;
use crate::request::{Assertion, Capture, Header, RequestModel, RequestOptions};
use crate::variables::environment::Variable;
use crate::yaml::Node;
use crate::yaml::view::{View, selected_variant};

/// Writes the fields that differ between `old` and `new` into the tree.
pub(super) fn merge(tree: &mut Node, old: &RequestModel, new: &RequestModel) {
    let changed_protocol = old.protocol != new.protocol;
    if old.name != new.name {
        set(child(tree, "info"), "name", Node::string(&new.name));
    }
    if changed_protocol {
        set(
            child(tree, "info"),
            "type",
            Node::string(new.protocol.as_str()),
        );
        remove(tree, old.protocol.as_str());
    }
    if old.tags != new.tags {
        let tags = new.tags.iter().map(Node::string).collect();
        set_list(child(tree, "info"), "tags", tags);
    }

    let key = new.protocol.as_str();
    if changed_protocol || old.payload != new.payload {
        let section = child(tree, key);
        let headers = header_key(&new.protocol);
        let kept = section.get(headers).cloned();
        let mut entries = new.payload.as_mapping().unwrap_or_default().to_vec();
        entries.retain(|(name, _)| name != headers);
        entries.extend(kept.map(|node| (headers.to_owned(), node)));
        *section = Node::Mapping(entries);
    }
    if changed_protocol || old.headers != new.headers {
        let section = child(tree, key);
        merge_list(
            section,
            header_key(&new.protocol),
            &new.headers,
            &HeaderItem,
        );
    }
    prune(tree, key);

    if old.variables != new.variables {
        let runtime = child(tree, "runtime");
        merge_list(runtime, "variables", &new.variables, &VariableItem);
    }
    if old.assertions != new.assertions {
        let runtime = child(tree, "runtime");
        merge_list(runtime, "assertions", &new.assertions, &AssertionItem);
    }
    if old.captures != new.captures {
        let runtime = child(tree, "runtime");
        merge_list(runtime, "actions", &new.captures, &CaptureItem);
    }
    prune(tree, "runtime");

    merge_options(tree, &new.protocol, &old.options, &new.options);
}

/// Only the fields that the file format has go into the tree.
fn merge_options(
    tree: &mut Node,
    protocol: &ProtocolKind,
    old: &RequestOptions,
    new: &RequestOptions,
) {
    let http = *protocol == ProtocolKind::HTTP || *protocol == ProtocolKind::GRAPHQL;
    // The gRPC format has no settings section.
    if (http || *protocol == ProtocolKind::WEBSOCKET) && old.timeout != new.timeout {
        match new.timeout {
            Some(timeout) => set(
                child(tree, "settings"),
                "timeout",
                Node::plain(timeout.as_millis().to_string()),
            ),
            None => remove(child(tree, "settings"), "timeout"),
        }
    }
    if http && old.max_redirects != new.max_redirects {
        let settings = child(tree, "settings");
        set(
            settings,
            "maxRedirects",
            Node::plain(new.max_redirects.to_string()),
        );
        if new.max_redirects > 0
            && settings.get("followRedirects").and_then(Node::as_bool) == Some(false)
        {
            set(settings, "followRedirects", Node::plain("true"));
        }
    }
    prune(tree, "settings");
}

/// The mapping at a key. A missing or null value becomes an empty mapping.
fn child<'a>(node: &'a mut Node, key: &str) -> &'a mut Node {
    if node.as_mapping().is_none() {
        *node = Node::mapping();
    }
    let Node::Mapping(entries) = node else {
        unreachable!("the node is a mapping");
    };
    let index = match entries.iter().position(|(name, _)| name == key) {
        Some(index) => index,
        None => {
            entries.push((key.to_owned(), Node::mapping()));
            entries.len() - 1
        }
    };
    let value = &mut entries[index].1;
    if value.is_null() {
        *value = Node::mapping();
    }
    value
}

fn set(node: &mut Node, key: &str, value: Node) {
    node.insert_ordered(key, value, &[]);
}

fn remove(node: &mut Node, key: &str) {
    if let Node::Mapping(entries) = node {
        entries.retain(|(name, _)| name != key);
    }
}

fn set_list(node: &mut Node, key: &str, items: Vec<Node>) {
    if items.is_empty() {
        remove(node, key);
    } else {
        set(node, key, Node::Sequence(items));
    }
}

fn set_flag(node: &mut Node, key: &str, on: bool) {
    if on {
        set(node, key, Node::plain("true"));
    } else {
        remove(node, key);
    }
}

/// Removes an empty section.
fn prune(tree: &mut Node, key: &str) {
    if tree
        .get(key)
        .is_some_and(|node| node.as_mapping().is_some_and(<[_]>::is_empty))
    {
        remove(tree, key);
    }
}

/// How one model item and one tree node relate.
trait Item<T> {
    /// The item of a node, or `None` if the node does not belong to this list.
    fn read(&self, node: &Node) -> Option<T>;
    fn same_identity(&self, a: &T, b: &T) -> bool;
    /// True when only the identity differs, so the caller renamed the item.
    fn renamed(&self, old: &T, new: &T) -> bool;
    /// Writes the fields that differ into the node.
    fn write(&self, node: &mut Node, old: Option<&T>, new: &T);
}

/// True when an old item and a new item are a pair.
type Match<'a, T> = &'a dyn Fn(&T, &T) -> bool;

/// Replaces the items of a list. The node of an equal item, of an item with the same
/// name or expression, or of a renamed item keeps its other keys.
/// Nodes that do not belong to the list stay.
fn merge_list<T: PartialEq>(section: &mut Node, key: &str, items: &[T], kind: &impl Item<T>) {
    let nodes = section
        .get(key)
        .and_then(Node::as_sequence)
        .unwrap_or_default();
    let old: Vec<Option<T>> = nodes.iter().map(|node| kind.read(node)).collect();
    let mut used = vec![false; nodes.len()];
    let mut matches: Vec<Option<usize>> = vec![None; items.len()];
    let find = |used: &[bool], accept: &dyn Fn(&T) -> bool| {
        old.iter()
            .enumerate()
            .find(|(index, item)| !used[*index] && item.as_ref().is_some_and(accept))
            .map(|(index, _)| index)
    };
    // Equal items first, then items with the same identity, then renamed items.
    let same = |old: &T, new: &T| kind.same_identity(old, new);
    let renamed = |old: &T, new: &T| kind.renamed(old, new);
    let tests: [Match<'_, T>; 3] = [&T::eq, &same, &renamed];
    for accept in tests {
        for (item, found) in items.iter().zip(&mut matches) {
            if found.is_some() {
                continue;
            }
            *found = find(&used, &|other| accept(other, item));
            if let Some(index) = *found {
                used[index] = true;
            }
        }
    }
    let mut result: Vec<Node> = items
        .iter()
        .zip(&matches)
        .map(|(item, found)| {
            let previous = found.and_then(|index| old[index].as_ref());
            let mut node = found.map_or_else(Node::mapping, |index| nodes[index].clone());
            if previous != Some(item) {
                kind.write(&mut node, previous, item);
            }
            node
        })
        .collect();
    // The other nodes keep their positions.
    for (index, node) in nodes.iter().enumerate() {
        if old[index].is_none() {
            result.insert(index.min(result.len()), node.clone());
        }
    }
    set_list(section, key, result);
}

struct HeaderItem;

impl Item<Header> for HeaderItem {
    fn read(&self, node: &Node) -> Option<Header> {
        View::root(node, Path::new("")).header().ok()
    }

    fn same_identity(&self, a: &Header, b: &Header) -> bool {
        a.name == b.name
    }

    fn renamed(&self, old: &Header, new: &Header) -> bool {
        let mut expected = old.clone();
        expected.name.clone_from(&new.name);
        expected == *new
    }

    fn write(&self, node: &mut Node, old: Option<&Header>, new: &Header) {
        if old.is_none_or(|old| old.name != new.name) {
            set(node, "name", Node::string(&new.name));
        }
        if old.is_none_or(|old| old.value != new.value) {
            set(node, "value", Node::string(&new.value));
        }
        if old.is_none_or(|old| old.disabled != new.disabled) {
            set_flag(node, "disabled", new.disabled);
        }
    }
}

struct VariableItem;

impl Item<Variable> for VariableItem {
    fn read(&self, node: &Node) -> Option<Variable> {
        View::root(node, Path::new("")).variable().ok()
    }

    fn same_identity(&self, a: &Variable, b: &Variable) -> bool {
        a.name == b.name
    }

    fn renamed(&self, old: &Variable, new: &Variable) -> bool {
        let mut expected = old.clone();
        expected.name.clone_from(&new.name);
        expected == *new
    }

    fn write(&self, node: &mut Node, old: Option<&Variable>, new: &Variable) {
        if new.secret && old.is_none_or(|old| !old.secret) {
            set(node, "secret", Node::plain("true"));
        } else if !new.secret {
            remove(node, "secret");
        }
        if old.is_none_or(|old| old.name != new.name) {
            set(node, "name", Node::string(&new.name));
        }
        if old.is_none_or(|old| old.value != new.value) {
            match &new.value {
                Some(value) => set_value(node, value),
                None => remove(node, "value"),
            }
        }
        if old.is_none_or(|old| old.disabled != new.disabled) {
            set_flag(node, "disabled", new.disabled);
        }
    }
}

/// Changes a variable value and keeps its form: text, typed value, or variants.
fn set_value(node: &mut Node, value: &str) {
    let text = Node::string(value);
    let Node::Mapping(entries) = node else { return };
    match entries.iter_mut().find(|(name, _)| name == "value") {
        Some((_, Node::Sequence(variants))) if !variants.is_empty() => {
            let selected = selected_variant(variants);
            set_value(&mut variants[selected], value);
        }
        Some((_, typed @ Node::Mapping(_))) => set(typed, "data", text),
        _ => set(node, "value", text),
    }
}

struct AssertionItem;

impl Item<Assertion> for AssertionItem {
    fn read(&self, node: &Node) -> Option<Assertion> {
        assertion(&View::root(node, Path::new(""))).ok()
    }

    fn same_identity(&self, a: &Assertion, b: &Assertion) -> bool {
        a.expression == b.expression
    }

    fn renamed(&self, old: &Assertion, new: &Assertion) -> bool {
        let mut expected = old.clone();
        expected.expression.clone_from(&new.expression);
        expected == *new
    }

    fn write(&self, node: &mut Node, old: Option<&Assertion>, new: &Assertion) {
        if old.is_none_or(|old| old.expression != new.expression) {
            set(node, "expression", Node::string(&new.expression));
        }
        if old.is_none_or(|old| old.operator != new.operator) {
            set(node, "operator", Node::string(&new.operator));
        }
        if old.is_none_or(|old| old.value != new.value) {
            match &new.value {
                Some(value) => set(node, "value", Node::string(value)),
                None => remove(node, "value"),
            }
        }
        if old.is_none_or(|old| old.disabled != new.disabled) {
            set_flag(node, "disabled", new.disabled);
        }
    }
}

struct CaptureItem;

impl Item<Capture> for CaptureItem {
    fn read(&self, node: &Node) -> Option<Capture> {
        capture(&View::root(node, Path::new(""))).ok().flatten()
    }

    fn same_identity(&self, a: &Capture, b: &Capture) -> bool {
        a.variable == b.variable
    }

    fn renamed(&self, old: &Capture, new: &Capture) -> bool {
        let mut expected = old.clone();
        expected.variable.clone_from(&new.variable);
        expected == *new
    }

    fn write(&self, node: &mut Node, old: Option<&Capture>, new: &Capture) {
        if old.is_none() {
            set(node, "type", Node::string("set-variable"));
            set(node, "phase", Node::string("after-response"));
            set(child(node, "selector"), "method", Node::string("jsonq"));
            set(child(node, "variable"), "scope", Node::string("runtime"));
        }
        if old.is_none_or(|old| old.expression != new.expression) {
            let selector = child(node, "selector");
            set(selector, "expression", Node::string(&new.expression));
        }
        if old.is_none_or(|old| old.variable != new.variable) {
            let variable = child(node, "variable");
            set(variable, "name", Node::string(&new.variable));
        }
        if old.is_none_or(|old| old.disabled != new.disabled) {
            set_flag(node, "disabled", new.disabled);
        }
    }
}
