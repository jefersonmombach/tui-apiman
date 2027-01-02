//! Scope order, limits, process variables, and `.env` files.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use apiman_core::collection::PathAccess;
use apiman_core::protocol::ProtocolKind;
use apiman_core::request::{Assertion, Header, RequestModel};
use apiman_core::variables::dotenv::{DotenvValues, load_dotenv};
use apiman_core::variables::environment::{Environment, Variable};
use apiman_core::variables::{ResolveMode, VariableScopes};
use apiman_core::yaml::Node;
use apiman_core::yaml::parse::parse;

const STRICT: ResolveMode = ResolveMode::Strict;
const KEEP: ResolveMode = ResolveMode::KeepUndefined;

fn variable(name: &str, value: &str) -> Variable {
    Variable {
        name: name.into(),
        value: Some(value.into()),
        secret: false,
        disabled: false,
    }
}

fn secret(name: &str) -> Variable {
    Variable {
        value: None,
        secret: true,
        ..variable(name, "")
    }
}

fn dotenv(text: &str) -> DotenvValues {
    DotenvValues::parse(text, ".env".as_ref()).unwrap()
}

fn resolve(scopes: &VariableScopes, text: &str) -> String {
    scopes.resolve(text, STRICT).unwrap()
}

#[test]
fn each_scope_has_priority_over_the_next_one() {
    let mut scopes = VariableScopes::default();
    scopes.capture("v", "captured");
    scopes.overrides.insert("v".into(), "override".into());
    scopes.request.push(variable("v", "request"));
    scopes.folders = vec![vec![variable("v", "near")], vec![variable("v", "far")]];
    scopes.environment.push(variable("v", "environment"));
    scopes.dotenv = dotenv("v=dotenv");
    scopes.collection.push(variable("v", "collection"));

    let expect = |scopes: &VariableScopes, value| assert_eq!(resolve(scopes, "{{v}}"), value);
    expect(&scopes, "captured");
    // A new set of scopes has no captured value.
    let mut next = VariableScopes::default();
    next.overrides = scopes.overrides.clone();
    next.request = scopes.request.clone();
    next.folders = scopes.folders.clone();
    next.environment = scopes.environment.clone();
    next.dotenv = scopes.dotenv.clone();
    next.collection = scopes.collection.clone();
    expect(&next, "override");
    next.overrides.clear();
    expect(&next, "request");
    next.request.clear();
    expect(&next, "near");
    next.folders.remove(0);
    expect(&next, "far");
    next.folders.clear();
    expect(&next, "environment");
    next.environment.clear();
    expect(&next, "dotenv");
    next.dotenv = DotenvValues::default();
    expect(&next, "collection");
}

#[test]
fn expands_only_file_values() {
    let mut scopes = VariableScopes::default();
    scopes.environment.push(variable("url", "{{host}}/x"));
    scopes.collection.push(variable("host", "h"));
    scopes.capture("token", "{{host}}");
    scopes.overrides.insert("o".into(), "{{host}}".into());
    scopes.dotenv = dotenv("d={{host}}");
    assert_eq!(
        resolve(&scopes, "{{url}} {{token}} {{o}} {{d}}"),
        "h/x {{host}} {{host}} {{host}}"
    );
}

#[test]
fn handles_undefined_and_disabled_variables() {
    let mut scopes = VariableScopes::default();
    scopes.request.push(Variable {
        disabled: true,
        ..variable("v", "off")
    });
    let error = scopes.resolve("a {{v}}", STRICT).unwrap_err();
    assert_eq!(error.key(), "error.variable.undefined");
    assert_eq!(scopes.resolve("a {{ v }}", KEEP).unwrap(), "a {{ v }}");
    scopes.collection.push(variable("v", "on"));
    assert_eq!(resolve(&scopes, "{{v}}"), "on");
}

#[test]
fn stops_loops_and_large_expansions() {
    let mut scopes = VariableScopes::default();
    scopes.request = vec![variable("a", "{{b}}"), variable("b", "{{a}}")];
    let error = scopes.resolve("{{a}}", STRICT).unwrap_err();
    assert_eq!(error.key(), "error.variable.loop");
    assert_eq!(error.args()[0], ("names", "a, b, a".to_owned()));

    let limit = |scopes: &VariableScopes, name: &str| {
        let error = scopes.resolve(name, STRICT).unwrap_err();
        error.key()
    };
    // Each level doubles the number of expansions.
    scopes.request = (0..30)
        .map(|i| {
            variable(
                &format!("v{i}"),
                &format!("{{{{v{0}}}}}{{{{v{0}}}}}", i + 1),
            )
        })
        .collect();
    scopes.request.push(variable("v30", ""));
    assert_eq!(limit(&scopes, "{{v0}}"), "error.variable.limit.expansions");

    scopes.request = (0..70)
        .map(|i| variable(&format!("v{i}"), &format!("{{{{v{}}}}}", i + 1)))
        .collect();
    assert_eq!(limit(&scopes, "{{v0}}"), "error.variable.limit.depth");

    scopes.request = vec![variable("big", &"x".repeat(1024 * 1024))];
    assert_eq!(
        limit(&scopes, &"{{big}}".repeat(40)),
        "error.variable.limit.text_bytes"
    );
}

#[test]
fn reads_process_variables_only_with_permission() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let names = Arc::clone(&asked);
    let lookup = move |name: &str| {
        names.lock().unwrap().push(name.to_owned());
        Some(format!("process-{name}"))
    };
    let mut scopes = VariableScopes::new(vec!["ALLOWED".into(), "PLAIN".into()], lookup);
    scopes.environment = vec![secret("ALLOWED"), secret("DENIED"), secret("IN_FILE")];
    scopes.collection = vec![variable("DENIED", "lower scope")];
    scopes.dotenv = dotenv("IN_FILE=from-file\nPLAIN=plain-file");

    assert_eq!(resolve(&scopes, "{{ALLOWED}}"), "process-ALLOWED");
    assert_eq!(
        resolve(&scopes, "{{process.env.ALLOWED}}"),
        "process-ALLOWED"
    );
    assert_eq!(resolve(&scopes, "{{IN_FILE}}"), "from-file");
    // Without the secret flag, only the `.env` value applies.
    assert_eq!(resolve(&scopes, "{{process.env.PLAIN}}"), "plain-file");
    for text in ["{{DENIED}}", "{{process.env.DENIED}}"] {
        let error = scopes.resolve(text, STRICT).unwrap_err();
        assert_eq!(error.key(), "error.variable.process_not_permitted");
        assert_eq!(scopes.resolve(text, KEEP).unwrap(), text);
    }
    let error = scopes.resolve("{{process.env.NONE}}", STRICT).unwrap_err();
    assert_eq!(error.key(), "error.variable.undefined");
    let values = scopes.redaction_values();
    assert!(values.secrets.contains(&"process-ALLOWED".to_owned()));
    assert!(asked.lock().unwrap().iter().all(|name| name == "ALLOWED"));
}

#[test]
fn resolves_the_parts_of_a_request() {
    let mut scopes = VariableScopes::default();
    scopes.request.push(variable("v", "1"));
    let mut request = RequestModel::new("r", ProtocolKind::HTTP);
    let header = |disabled, value: &str| Header {
        name: "h{{v}}".into(),
        value: value.into(),
        disabled,
    };
    request.headers = vec![header(false, "{{v}}"), header(true, "{{none}}")];
    let yaml = |text: &str| parse(text, "a.yml".as_ref()).unwrap().node;
    request.payload = yaml(concat!(
        "url: 'u/{{v}}'\n",
        "'{{v}}': key\n",
        "params: [{value: '{{none}}', disabled: true}]\n",
        "body: [{title: a, body: '{{none}}'}, {title: b, selected: true, body: '{{v}}'}]\n",
    ));
    request.assertions = vec![Assertion {
        expression: "res.body.{{v}}".into(),
        operator: "eq".into(),
        value: Some("{{v}}".into()),
        disabled: false,
    }];
    let resolved = scopes.resolve_request(&request, STRICT).unwrap();
    assert_eq!(resolved.headers[0], header_of("h1", "1"));
    assert_eq!(resolved.headers[1], request.headers[1]);
    assert_eq!(
        resolved.payload,
        yaml(concat!(
            "url: u/1\n",
            "'{{v}}': key\n",
            "params: [{value: '{{none}}', disabled: true}]\n",
            "body: [{title: a, body: '{{none}}'}, {title: b, selected: true, body: '1'}]\n",
        ))
    );
    assert_eq!(resolved.payload.get("url"), Some(&Node::string("u/1")));
    assert_eq!(resolved.assertions[0].expression, "res.body.{{v}}");
    assert_eq!(resolved.assertions[0].value.as_deref(), Some("1"));
}

fn header_of(name: &str, value: &str) -> Header {
    Header {
        name: name.into(),
        value: value.into(),
        disabled: false,
    }
}

#[test]
fn loads_the_selected_dotenv_file() {
    let base = tempfile::tempdir().unwrap();
    let root = base.path().join("collection");
    fs::create_dir(&root).unwrap();
    fs::write(base.path().join("outside.env"), "A=outside").unwrap();
    let mut access = PathAccess::default();
    let environment = |path: &str| Environment {
        dotenv_path: Some(PathBuf::from(path)),
        ..Environment::default()
    };
    let load = |access: &PathAccess, environment: Option<&Environment>| {
        load_dotenv(&root, access, environment)
    };
    let value = |environment: Option<&Environment>| {
        load(&PathAccess::default(), environment)
            .unwrap()
            .get("A")
            .map(str::to_owned)
    };

    assert_eq!(value(None), None);
    fs::write(root.join(".env"), "A=default").unwrap();
    fs::write(root.join("dev.env"), "A=dev").unwrap();
    assert_eq!(value(None).as_deref(), Some("default"));
    assert_eq!(
        value(Some(&Environment::default())).as_deref(),
        Some("default")
    );
    assert_eq!(value(Some(&environment("dev.env"))).as_deref(), Some("dev"));

    let error = load(&access, Some(&environment("none.env"))).unwrap_err();
    assert_eq!(error.key(), "error.file.not_found");
    let outside = environment("../outside.env");
    let error = load(&access, Some(&outside)).unwrap_err();
    assert_eq!(error.key(), "error.file.outside_collection");
    access.permit(base.path().join("outside.env"));
    assert_eq!(
        load(&access, Some(&outside)).unwrap().get("A"),
        Some("outside")
    );

    fs::write(root.join(".env"), "x".repeat(1024 * 1024 + 1)).unwrap();
    let error = load(&access, None).unwrap_err();
    assert_eq!(error.key(), "error.limit.file_size");
}

/// The table "Missing secret file" in the file contract of feature 007.
#[test]
fn a_missing_own_secret_file_counts_as_empty() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join(".env"), "A=common").unwrap();
    let load = |path: Option<&str>| {
        let environment = Environment {
            name: "dev".into(),
            dotenv_path: path.map(PathBuf::from),
            ..Environment::default()
        };
        load_dotenv(root, &PathAccess::default(), Some(&environment))
    };
    for path in [".env.dev", "./.env.dev"] {
        // The common file does not apply.
        assert_eq!(load(Some(path)).unwrap(), DotenvValues::default());
    }
    for path in [".env.prod", "sub/.env.dev", "dev.env", ".env.DEV"] {
        let error = load(Some(path)).unwrap_err();
        assert_eq!(error.key(), "error.file.not_found", "{path}");
    }
    assert_eq!(load(None).unwrap().get("A"), Some("common"));
    fs::write(root.join(".env.dev"), "A=own").unwrap();
    assert_eq!(load(Some(".env.dev")).unwrap().get("A"), Some("own"));
    fs::remove_file(root.join(".env")).unwrap();
    assert_eq!(load(None).unwrap(), DotenvValues::default());
}
