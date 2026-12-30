//! Both report formats are valid (FR-080, FR-081).

mod support;

use std::fs;

use apiman_core::i18n::I18nCatalog;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::report::RunReport;
use apiman_engine::runner::RunControl;
use serde_json::Value;

use support::{Reply, reply, request, runner, scan, write};

/// A run with each step status.
async fn report() -> RunReport {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let checks = r#"runtime:
  assertions:
    - {expression: res.body.text, operator: eq, value: "é <\"&'> 日本\u0007"}
    - {expression: res.status, operator: eq, value: "1"}
  actions:
    - {type: set-variable, phase: after-response, selector: {expression: res.body.none, method: jsonq}, variable: {name: v, scope: runtime}}
"#;
    // Without `seq`, the file name gives the order. A damaged `info` section has none.
    let unordered = |name: &str, rest: &str| request(name, 1, rest).replace("  seq: 1\n", "");
    write(root, "a.yml", &unordered("\"é <&> \\u001b[31m\"", checks));
    write(root, "b.yml", &unordered("passes", ""));
    write(root, "c.yml", "info: {name: damaged, type: !x y}\n");
    write(root, "d.yml", &unordered("cancelled", ""));
    write(root, "e.yml", &unordered("skipped", ""));
    let body = r#"{"text": "é <\"&'> 日本\u0007"}"#;
    let (runner, _) = runner([reply(200, body), reply(200, ""), Reply::Hang]);
    let control = RunControl::default();
    let collection = scan(root);
    let options = RunOptions::default();
    let run = runner.run(&collection, RunTarget::Collection, &options, &control);
    let cancel = async {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        control.cancel.cancel();
    };
    tokio::join!(run, cancel).0.unwrap()
}

fn schema() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../specs/001-core-engine-foundation/contracts/run-report.schema.json"
    );
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[tokio::test(start_paused = true)]
async fn the_json_follows_the_schema() {
    let report = report().await;
    let text = report.to_json(&I18nCatalog::english());
    let value: Value = serde_json::from_str(&text).unwrap();
    let validator = jsonschema::validator_for(&schema()).unwrap();
    let errors: Vec<String> = validator
        .iter_errors(&value)
        .map(|error| format!("{error} at {}", error.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!text.chars().any(|c| c.is_control() && c != '\n'));
    assert_eq!(value["status"], "cancelled");
    assert_eq!(value["steps"][2]["protocol"], "");
    assert_eq!(value["steps"][0]["name"], "é <&> \\u{1b}[31m");
    let error = &value["steps"][2]["error"];
    assert_eq!(error["key"], "error.yaml.syntax");
    assert!(error["message"].as_str().unwrap().contains("not valid"));
}

#[tokio::test(start_paused = true)]
async fn the_xml_has_the_counts_of_the_summary() {
    let report = report().await;
    let text = report.to_junit_xml(&I18nCatalog::english());
    let document = roxmltree::Document::parse(&text).unwrap();
    let root = document.root_element();
    let count = |name: &str| root.attribute(name).unwrap().parse::<u64>().unwrap();
    let steps = report.summary.steps;
    assert_eq!(
        (
            steps.passed,
            steps.failed,
            steps.error,
            steps.cancelled,
            steps.skipped
        ),
        (1, 1, 1, 1, 1)
    );
    let elements = |name: &str| {
        root.descendants()
            .filter(|node| node.has_tag_name(name))
            .count() as u64
    };
    let captures: u64 = report.steps.iter().map(|s| s.captures.len() as u64).sum();
    assert_eq!(elements("testsuite"), steps.total);
    assert_eq!(
        count("tests"),
        steps.total + report.summary.assertions.total + captures
    );
    assert_eq!(count("tests"), elements("testcase"));
    assert_eq!(count("failures"), 2);
    assert_eq!(count("failures"), elements("failure"));
    assert_eq!(count("errors"), steps.error);
    assert_eq!(count("errors"), elements("error"));
    assert_eq!(count("skipped"), steps.cancelled + steps.skipped);
    assert_eq!(count("skipped"), elements("skipped"));
    let types: Vec<_> = root
        .descendants()
        .filter(|node| node.has_tag_name("skipped"))
        .map(|node| node.attribute("type").unwrap())
        .collect();
    assert_eq!(types, ["report.step.cancelled", "report.step.skipped"]);
    let suite = root.first_element_child().unwrap();
    let case = suite.first_element_child().unwrap();
    assert_eq!(case.attribute("name"), Some("request"));
    assert_eq!(case.attribute("classname"), Some("a.yml"));
    assert_eq!(case.attribute("time"), Some("0.001"));
}
