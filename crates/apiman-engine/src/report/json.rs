//! JSON export.

use apiman_core::i18n::I18nCatalog;

use super::RunReport;

impl RunReport {
    /// The report in the format of `run-report.schema.json`.
    pub fn to_json(&self, catalog: &I18nCatalog) -> String {
        let mut report = self.clone();
        let steps = report.steps.iter_mut().flat_map(|step| {
            let assertions = step.assertions.iter_mut().filter_map(|a| a.error.as_mut());
            let captures = step.captures.iter_mut().filter_map(|c| c.error.as_mut());
            assertions
                .chain(captures)
                .chain(&mut step.warnings)
                .chain(&mut step.error)
        });
        for message in report.warnings.iter_mut().chain(steps) {
            message.text = message.translate(catalog);
        }
        // All map keys are text, so the serialization cannot fail.
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }
}
