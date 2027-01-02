//! The key table and the written files agree with the official schema (SC-009, SC-014).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use apiman_core::collection::{Collection, PathAccess, WriteOptions, WriteOutcome};
use apiman_core::protocol::ProtocolKind;
use apiman_core::yaml::Node;
use apiman_core::yaml::emit::emit;
use apiman_core::yaml::parse::parse;
use apiman_core::yaml::schema::{Def, FileKind, request_definition};
use serde_json::{Value, json};

const SCHEMA_SHA256: &str = "cca02c6fe91343e9a0a7697a28d80a93903785548ac6ae50917c825b5b4f260b";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn schema_bytes() -> Vec<u8> {
    fs::read(fixtures().join("opencollection.schema.json")).unwrap()
}

fn schema() -> Value {
    serde_json::from_slice(&schema_bytes()).unwrap()
}

/// SHA-256 (FIPS 180-4). The test needs no more dependencies.
fn sha256(data: &[u8]) -> String {
    let primes: Vec<u32> = (2..)
        .filter(|n| (2..*n).all(|d| n % d != 0))
        .take(64)
        .collect();
    let fraction = |x: f64| ((x - x.floor()) * 4_294_967_296.0) as u32;
    let k: Vec<u32> = primes
        .iter()
        .map(|&p| fraction(f64::from(p).cbrt()))
        .collect();
    let mut h: [u32; 8] = std::array::from_fn(|i| fraction(f64::from(primes[i]).sqrt()));
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    for chunk in message.chunks(64) {
        let mut w = [0_u32; 64];
        for (i, word) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes(word.try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let [a, b, c, d, e, f, g, last] = v;
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = [s1, choice, k[i], w[i]]
                .iter()
                .fold(last, |sum, x| sum.wrapping_add(*x));
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            v = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
        }
        for (state, value) in h.iter_mut().zip(v) {
            *state = state.wrapping_add(value);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

#[test]
fn the_schema_copy_is_unchanged() {
    assert_eq!(sha256(&schema_bytes()), SCHEMA_SHA256);
}

/// The properties of all object variants of some schema nodes.
fn properties<'a>(root: &'a Value, nodes: &[&'a Value]) -> BTreeMap<&'a str, Vec<&'a Value>> {
    let mut result: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    let mut pending = nodes.to_vec();
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        if let Some(reference) = node["$ref"].as_str()
            && seen.insert(reference)
        {
            pending.push(root.pointer(&reference[1..]).unwrap());
        }
        for union in ["oneOf", "anyOf", "allOf"] {
            pending.extend(node[union].as_array().into_iter().flatten());
        }
        pending.extend(node.get("items").filter(|items| items.is_object()));
        for (key, value) in node["properties"].as_object().into_iter().flatten() {
            result.entry(key).or_default().push(value);
        }
    }
    result
}

fn compare<'a>(
    root: &'a Value,
    nodes: &[&'a Value],
    def: &'static Def,
    at: &str,
    seen: &mut HashSet<(usize, Vec<String>)>,
) {
    let mut identity: Vec<String> = nodes.iter().map(|node| node.to_string()).collect();
    identity.sort();
    identity.dedup();
    if !seen.insert((std::ptr::from_ref(def) as usize, identity)) {
        return;
    }
    let expected = properties(root, nodes);
    let alternative = def.alternative.map_or(&[][..], |(_, other)| other.fields);
    let fields: Vec<_> = def.fields.iter().chain(alternative).collect();
    let table: BTreeSet<&str> = fields.iter().map(|(key, _)| *key).collect();
    let official: BTreeSet<&str> = expected.keys().copied().collect();
    assert_eq!(table, official, "keys of {at}");
    for (key, children) in expected {
        let child = fields
            .iter()
            .filter(|(name, _)| *name == key)
            .find_map(|(_, child)| *child);
        let at = format!("{at}.{key}");
        match child {
            Some(child) => compare(root, &children, child, &at, seen),
            None => assert!(
                properties(root, &children).is_empty(),
                "{at} has no key list"
            ),
        }
    }
}

#[test]
fn the_key_table_matches_the_schema() {
    let root = schema();
    let mut seen = HashSet::new();
    let empty = Node::mapping();
    let definition = |name: &str| &root["$defs"][name];
    for (node, def, name) in [
        (&root, FileKind::Collection.definition(&empty), "collection"),
        (
            definition("Folder"),
            FileKind::Folder.definition(&empty),
            "folder",
        ),
        (
            definition("Environment"),
            FileKind::Environment.definition(&empty),
            "environment",
        ),
        (
            definition("HttpRequest"),
            request_definition(ProtocolKind::HTTP.as_str()),
            "http",
        ),
        (
            definition("GraphQLRequest"),
            request_definition(ProtocolKind::GRAPHQL.as_str()),
            "graphql",
        ),
        (
            definition("GrpcRequest"),
            request_definition(ProtocolKind::GRPC.as_str()),
            "grpc",
        ),
        (
            definition("WebSocketRequest"),
            request_definition(ProtocolKind::WEBSOCKET.as_str()),
            "websocket",
        ),
    ] {
        compare(&root, &[node], def, name, &mut seen);
    }
}

fn to_json(node: &Node) -> Value {
    match node {
        Node::Sequence(items) => items.iter().map(to_json).collect(),
        Node::Mapping(entries) => entries
            .iter()
            .map(|(key, value)| (key.clone(), to_json(value)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Node::Scalar(scalar) if node.is_null() && !scalar.quoted => Value::Null,
        Node::Scalar(scalar) => node
            .as_bool()
            .map(Value::from)
            .or_else(|| node.as_i64().map(Value::from))
            .or_else(|| node.as_f64().map(Value::from))
            .unwrap_or_else(|| Value::from(scalar.text.clone())),
    }
}

fn yaml_files(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            yaml_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "yml") {
            files.push(path);
        }
    }
}

fn kind_of(path: &Path) -> FileKind {
    if path.ends_with("opencollection.yml") {
        FileKind::Collection
    } else if path.ends_with("folder.yml") {
        FileKind::Folder
    } else if path
        .parent()
        .is_some_and(|dir| dir.ends_with("environments"))
    {
        FileKind::Environment
    } else {
        FileKind::Request
    }
}

fn assert_valid(node: &Node, kind: FileKind, path: &Path) {
    let root = schema();
    let name = match kind {
        FileKind::Collection => None,
        FileKind::Folder => Some("Folder"),
        FileKind::Environment => Some("Environment"),
        FileKind::Request => Some(match node.get_path(&["info", "type"]).unwrap().as_str() {
            Some("http") => "HttpRequest",
            Some("graphql") => "GraphQLRequest",
            Some("grpc") => "GrpcRequest",
            _ => "WebSocketRequest",
        }),
    };
    let target = match name {
        None => root,
        Some(name) => json!({ "$ref": format!("#/$defs/{name}"), "$defs": root["$defs"] }),
    };
    let validator = jsonschema::validator_for(&target).unwrap();
    let instance = to_json(node);
    let errors: Vec<String> = validator
        .iter_errors(&instance)
        .map(|error| format!("{} at {}", error, error.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{}: {errors:?}", path.display());
}

#[test]
fn written_sample_files_are_valid_and_unchanged() {
    let mut files = Vec::new();
    yaml_files(&fixtures().join("sample"), &mut files);
    assert_eq!(files.len(), 10);
    for path in files {
        let text = fs::read_to_string(&path).unwrap();
        let parsed = parse(&text, &path).unwrap();
        assert_eq!(parsed.comment_count, 0);
        let kind = kind_of(&path);
        let written = emit(&parsed.node, kind);
        // The fixtures have the writer format, so a write changes no byte.
        assert_eq!(written, text, "{}", path.display());
        let again = parse(&written, &path).unwrap().node;
        assert_eq!(again, parsed.node);
        assert_valid(&again, kind, &path);
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

#[test]
fn a_header_edit_keeps_every_other_section() {
    let directory = tempfile::tempdir().unwrap();
    copy(&fixtures().join("sample"), directory.path());
    let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
    let item = &collection.items()[0];
    assert_eq!(item.name, "Get user");
    let document = collection.open(item.id).unwrap();
    assert!(document.warnings().is_empty());
    let before = fs::read_to_string(document.path()).unwrap();

    let mut edited = (*document).clone();
    let mut model = edited.model().clone();
    model.headers[0].value = "2".into();
    edited.set_model(model);
    let outcome = edited.save(WriteOptions::default()).unwrap();
    assert_eq!(outcome, WriteOutcome::Written);

    let after = fs::read_to_string(document.path()).unwrap();
    assert_eq!(after, before.replacen("value: \"1\"", "value: \"2\"", 1));
    let node = parse(&after, document.path()).unwrap().node;
    assert_valid(&node, FileKind::Request, document.path());
}

#[test]
fn a_model_edit_gives_a_valid_file() {
    let directory = tempfile::tempdir().unwrap();
    copy(&fixtures().join("sample"), directory.path());
    let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
    let mut document = (*collection.open(collection.items()[0].id).unwrap()).clone();
    let original = document.model().clone();

    let mut model = original.clone();
    model.name = "Renamed".into();
    model.tags.clear();
    model.variables[0].value = Some("43".into());
    model.assertions[0].disabled = true;
    model.captures[0].variable = "id".into();
    let mut capture = model.captures[0].clone();
    capture.variable = "second".into();
    model.captures.push(capture);
    model.options.timeout = Some(std::time::Duration::from_secs(1));
    model.options.max_redirects = 2;
    // The file format has no field for this option.
    model.options.allow_insecure_tls = true;
    document.set_model(model.clone());
    document.save(WriteOptions::default()).unwrap();

    let collection = Collection::scan(directory.path(), &PathAccess::default()).unwrap();
    let read = collection.open(collection.items()[0].id).unwrap();
    model.options.allow_insecure_tls = false;
    assert_eq!(read.model(), &model);
    assert_valid(read.tree(), FileKind::Request, read.path());
    // The unsupported action stays.
    let actions = read.tree().get_path(&["runtime", "actions"]).unwrap();
    assert_eq!(actions.as_sequence().unwrap().len(), 3);
}

/// Every field that a grant type permits (collection-file.md).
fn oauth2_section(flow: &str) -> String {
    let mut text = format!(
        "type: oauth2\nflow: {flow}\naccessTokenUrl: \"{{{{idp}}}}/token\"\n\
         refreshTokenUrl: \"{{{{idp}}}}/refresh\"\n\
         credentials: {{clientId: app, clientSecret: \"{{{{s}}}}\", placement: body}}\n\
         scope: read write\n\
         tokenConfig: {{id: admin, placement: {{query: access_token}}}}\n\
         settings: {{autoFetchToken: false, autoRefreshToken: false}}\n"
    );
    let list =
        "[{name: audience, value: a, placement: body}, {name: X-T, value: h, placement: header}]";
    let mut lists = format!("accessTokenRequest: {list}, refreshTokenRequest: {list}");
    if flow == "authorization_code" {
        text += "authorizationUrl: \"{{idp}}/authorize\"\n\
                 callbackUrl: http://127.0.0.1:8765/callback\nstate: fixed\n\
                 pkce: {disabled: false, method: plain}\n";
        lists += ", authorizationRequest: [{name: audience, value: a, placement: query}]";
    }
    if flow == "resource_owner_password_credentials" {
        text += "resourceOwner: {username: ada, password: \"{{p}}\"}\n";
    }
    text + &format!("additionalParameters: {{{lists}}}\n")
}

/// FR-007: the written files of each grant type agree with the official schema, on a request, a
/// folder, and a collection.
#[test]
fn each_oauth2_grant_type_is_valid() {
    use apiman_core::auth::{OAUTH2, OAuth2Config};
    let flows = [
        "authorization_code",
        "client_credentials",
        "resource_owner_password_credentials",
    ];
    let mut sections: Vec<Node> = flows
        .iter()
        .map(|flow| parse(&oauth2_section(flow), Path::new("a")).unwrap().node)
        .collect();
    for section in sections.clone() {
        assert_eq!(section.get("type").and_then(Node::as_str), Some(OAUTH2));
        let config = OAuth2Config::from_node(&section).unwrap();
        // The model writes the same values.
        let written = config.to_node();
        assert_eq!(OAuth2Config::from_node(&written).unwrap(), config);
        sections.push(written);
    }
    sections.push(Node::string("inherit"));
    for section in sections {
        for (kind, start, parent) in [
            (FileKind::Request, "info: {name: a, type: http}\n", "http"),
            (FileKind::Folder, "info: {name: a}\n", "request"),
            (
                FileKind::Collection,
                "opencollection: 1.0.0\ninfo: {name: a}\n",
                "request",
            ),
        ] {
            let path = Path::new("a.yml");
            let Node::Mapping(mut entries) = parse(start, path).unwrap().node else {
                panic!("the start is a mapping");
            };
            let mut fields = vec![("auth".to_owned(), section.clone())];
            if kind == FileKind::Request {
                fields.push(("method".into(), Node::string("GET")));
                fields.push(("url".into(), Node::string("u")));
            }
            entries.push((parent.to_owned(), Node::Mapping(fields)));
            let text = emit(&Node::Mapping(entries), kind);
            let read = parse(&text, path).unwrap().node;
            assert_valid(&read, kind, path);
            assert_eq!(emit(&read, kind), text);
        }
    }
}
