//! JUnit XML export.

use apiman_core::i18n::I18nCatalog;

use super::json::translate;
use super::{Message, RunReport, StepResult, StepStatus};

const CANCELLED_KEY: &str = "report.step.cancelled";
const SKIPPED_KEY: &str = "report.step.skipped";

/// Escapes text for an attribute, and removes the characters that XML 1.0 forbids.
fn escape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' => result.push_str("&quot;"),
            '\'' => result.push_str("&apos;"),
            '\t' => result.push_str("&#9;"),
            '\n' => result.push_str("&#10;"),
            '\r' => result.push_str("&#13;"),
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            c => result.push(c),
        }
    }
    result
}

fn seconds(milliseconds: u64) -> String {
    format!("{}.{:03}", milliseconds / 1000, milliseconds % 1000)
}

/// The counts of `testsuites` and `testsuite`.
#[derive(Default)]
struct Counts {
    tests: u64,
    failures: u64,
    errors: u64,
    skipped: u64,
}

impl Counts {
    fn of(step: &StepResult) -> Self {
        let failed_assertions = step.assertions.iter().filter(|a| !a.passed).count();
        let failed_captures = step.captures.iter().filter(|c| !c.passed).count();
        Self {
            tests: 1 + (step.assertions.len() + step.captures.len()) as u64,
            failures: (failed_assertions + failed_captures) as u64,
            errors: u64::from(step.status == StepStatus::Error),
            skipped: u64::from(matches!(
                step.status,
                StepStatus::Cancelled | StepStatus::Skipped
            )),
        }
    }

    fn attributes(&self) -> String {
        format!(
            "tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\"",
            self.tests, self.failures, self.errors, self.skipped
        )
    }
}

/// One `testcase` with an optional result element.
fn test_case(
    out: &mut String,
    name: &str,
    class: &str,
    time: u64,
    result: Option<(&str, &str, String)>,
) {
    out.push_str(&format!(
        "    <testcase name=\"{}\" classname=\"{}\" time=\"{}\"",
        escape(name),
        escape(class),
        seconds(time)
    ));
    match result {
        None => out.push_str("/>\n"),
        Some((element, key, message)) => out.push_str(&format!(
            ">\n      <{element} message=\"{}\" type=\"{}\"/>\n    </testcase>\n",
            escape(&message),
            escape(key)
        )),
    }
}

impl RunReport {
    /// The report as JUnit XML, with one test suite for each step.
    pub fn to_junit_xml(&self, catalog: &I18nCatalog) -> String {
        let failure = |error: Option<&Message>| {
            error.map(|error| ("failure", error.key, translate(error, catalog)))
        };
        let mut total = Counts::default();
        let mut suites = String::new();
        for step in &self.steps {
            let counts = Counts::of(step);
            total.tests += counts.tests;
            total.failures += counts.failures;
            total.errors += counts.errors;
            total.skipped += counts.skipped;
            let time = step
                .response
                .as_ref()
                .map_or(0, |response| response.duration_ms);
            suites.push_str(&format!(
                "  <testsuite name=\"{}\" {} time=\"{}\">\n",
                escape(&step.name),
                counts.attributes(),
                seconds(time)
            ));
            let skipped = |key: &'static str| Some(("skipped", key, catalog.get(key).to_owned()));
            let request = match step.status {
                StepStatus::Error => step
                    .error
                    .as_ref()
                    .map(|error| ("error", error.key, translate(error, catalog))),
                StepStatus::Cancelled => skipped(CANCELLED_KEY),
                StepStatus::Skipped => skipped(SKIPPED_KEY),
                StepStatus::Passed | StepStatus::Failed => None,
            };
            test_case(&mut suites, "request", &step.path, time, request);
            for assertion in &step.assertions {
                let mut name = format!("{} {}", assertion.expression, assertion.operator);
                if let Some(expected) = &assertion.expected {
                    name.push(' ');
                    name.push_str(expected);
                }
                let result = failure(assertion.error.as_ref());
                test_case(&mut suites, &name, &step.path, 0, result);
            }
            for capture in &step.captures {
                let result = failure(capture.error.as_ref());
                test_case(&mut suites, &capture.variable, &step.path, 0, result);
            }
            suites.push_str("  </testsuite>\n");
        }
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites name=\"{}\" {} time=\"{}\">\n{suites}</testsuites>\n",
            escape(&self.name),
            total.attributes(),
            seconds(self.duration_ms)
        )
    }
}
