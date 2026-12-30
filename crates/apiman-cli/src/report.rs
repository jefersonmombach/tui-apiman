//! The text report, and the report formats of the engine (cli.md, text report).

use apiman_core::i18n::I18nCatalog;
use apiman_core::sanitize::sanitize;
use apiman_engine::report::{RunReport, StepResult, StepStatus};

use crate::args::Reporter;
use crate::console::paint;

/// The report text for one reporter. Only the text report uses colors. The JSON and JUnit XML
/// reports never do.
pub fn render(
    report: &RunReport,
    reporter: Reporter,
    catalog: &I18nCatalog,
    color: bool,
) -> String {
    match reporter {
        Reporter::Text => text(report, catalog, color),
        Reporter::Json => report.to_json(catalog),
        Reporter::Junit => report.to_junit_xml(catalog),
    }
}

/// The translated status word of a step.
pub fn status_text(status: StepStatus, catalog: &I18nCatalog) -> &str {
    let key = match status {
        StepStatus::Passed => "cli.status.passed",
        StepStatus::Failed => "cli.status.failed",
        StepStatus::Error => "cli.status.error",
        StepStatus::Cancelled => "cli.status.cancelled",
        StepStatus::Skipped => "cli.status.skipped",
    };
    catalog.get(key)
}

/// The ANSI code of a status.
pub fn status_code(status: StepStatus) -> &'static str {
    match status {
        StepStatus::Passed => "32",
        StepStatus::Failed | StepStatus::Error => "31",
        StepStatus::Cancelled | StepStatus::Skipped => "33",
    }
}

/// The status word, padded to six columns.
fn label(status: StepStatus, catalog: &I18nCatalog, color: bool) -> String {
    let word = status_text(status, catalog);
    let pad = " ".repeat(6usize.saturating_sub(word.chars().count()));
    format!("{}{pad}", paint(word, status_code(status), color))
}

/// The text report. It shows only the failed assertions and captures.
pub fn text(report: &RunReport, catalog: &I18nCatalog, color: bool) -> String {
    let mut out = String::new();
    let line = |out: &mut String, text: &str| {
        out.push_str(text);
        out.push('\n');
    };
    let name = sanitize(&report.name).into_owned();
    line(
        &mut out,
        &catalog.format("cli.report.collection", &[("name", &name)]),
    );
    line(&mut out, "");
    for step in &report.steps {
        steps(&mut out, step, catalog, color);
    }
    line(&mut out, "");
    let counts = report.summary.steps;
    let assertions = report.summary.assertions;
    let number = |value: u64| value.to_string();
    let steps_line = catalog.format(
        "cli.report.steps",
        &[
            ("total", &number(counts.total)),
            ("passed", &number(counts.passed)),
            ("failed", &number(counts.failed)),
            ("error", &number(counts.error)),
            ("cancelled", &number(counts.cancelled)),
            ("skipped", &number(counts.skipped)),
        ],
    );
    line(&mut out, &steps_line);
    let assertions_line = catalog.format(
        "cli.report.assertions",
        &[
            ("total", &number(assertions.total)),
            ("passed", &number(assertions.passed)),
            ("failed", &number(assertions.failed)),
        ],
    );
    line(&mut out, &assertions_line);
    let time = catalog.format(
        "cli.report.time",
        &[("duration", &number(report.duration_ms))],
    );
    line(&mut out, &time);
    out
}

fn steps(out: &mut String, step: &StepResult, catalog: &I18nCatalog, color: bool) {
    let label = label(step.status, catalog, color);
    let name = sanitize(&step.name).into_owned();
    let path = sanitize(&step.path).into_owned();
    out.push_str(&format!("{label}{name} ({path})\n"));
    if let Some(response) = &step.response {
        let code = response.status_code.to_string();
        let duration = response.duration_ms.to_string();
        let text = catalog.format(
            "cli.report.response",
            &[("code", &code), ("duration", &duration)],
        );
        out.push_str(&format!("      {text}\n"));
    }
    for assertion in step.assertions.iter().filter(|a| !a.passed) {
        let expression = sanitize(&assertion.expression).into_owned();
        let line = catalog.format(
            "cli.report.assertion",
            &[
                ("expression", &expression),
                ("operator", &assertion.operator),
            ],
        );
        out.push_str(&format!("      {line}\n"));
        if let Some(expected) = &assertion.expected {
            let value = sanitize(expected).into_owned();
            let text = catalog.format("cli.report.expected", &[("value", &value)]);
            out.push_str(&format!("        {text}\n"));
        }
        if let Some(actual) = &assertion.actual {
            let value = sanitize(actual).into_owned();
            let text = catalog.format("cli.report.actual", &[("value", &value)]);
            out.push_str(&format!("        {text}\n"));
        }
        // The message of a failed assertion repeats the lines above.
        if let Some(error) = assertion
            .error
            .as_ref()
            .filter(|error| error.key != "error.assertion.failed")
        {
            out.push_str(&format!("        {}\n", error.translate(catalog)));
        }
    }
    for capture in step.captures.iter().filter(|c| !c.passed) {
        let variable = sanitize(&capture.variable).into_owned();
        let text = catalog.format("cli.report.capture", &[("variable", &variable)]);
        out.push_str(&format!("      {text}\n"));
        if let Some(error) = &capture.error {
            out.push_str(&format!("        {}\n", error.translate(catalog)));
        }
    }
    if let Some(error) = &step.error {
        out.push_str(&format!("      {}\n", error.translate(catalog)));
    }
}
