# Contract: Report Formats

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md#runreport)

```rust
impl RunReport {
    pub fn to_json(&self, catalog: &I18nCatalog) -> String;
    pub fn to_junit_xml(&self, catalog: &I18nCatalog) -> String;
}
```

Both outputs are UTF-8 text. They contain no ANSI codes, control codes, or full bodies.
The redactor masks captured values of 6 or more characters.

## JSON

[run-report.schema.json](./run-report.schema.json) defines the format.

- Field names use `snake_case`.
- `schema_version` is `1`. An incompatible change increases this number.
- If `skip_all_headers` is true, the response summary has no `headers` field.
- Each error and warning contains the key, the arguments, and the message from the catalog.

## JUnit XML

| Element | Source | Attributes |
|---------|--------|------------|
| `testsuites` | `RunReport` | `name`, `tests`, `failures`, `errors`, `skipped`, `time` |
| `testsuite` | One step | `name`, `tests`, `failures`, `errors`, `skipped`, `time` |
| `testcase` | The request, each assertion, and each capture | `name`, `classname`, `time` |
| `failure`, `error`, `skipped` | The result of a test case | `message`, `type` |

- `classname` is the relative path of the request file. For the step of an unread folder, it is the folder path.
- `type` is the i18n key.
- Time values are seconds with three decimal places.
- The counts follow these rules. Each rule uses the values in the JSON summary and the step results:
  - The number of `testsuite` elements equals `steps.total`.
  - `tests` is the sum of the steps, the assertions, and the captures.
  - `failures` is the sum of the failed assertions and the failed captures.
  - `errors` equals `steps.error`.
  - `skipped` is the sum of `steps.cancelled` and `steps.skipped`.
- The first test case of each suite is the request itself. Its name is `request`.
- A step with the status `error` adds one `error` element to the first test case.
- A cancelled step and a skipped step add one `skipped` element. The `type` gives the reason. The keys are
  `report.step.cancelled` and `report.step.skipped`.
- The format has no cancelled status. The `testsuites` name does not change. Use JSON to read the run status.
