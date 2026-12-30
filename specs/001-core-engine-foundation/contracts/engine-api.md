# Contract: `apiman-engine` Public API

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

## Registry

```rust
impl ExecutorRegistry {
    pub fn new() -> Self;
    pub fn register(&mut self, executor: Arc<dyn ProtocolExecutor>) -> Result<(), EngineError>;
    pub fn register_with_descriptor(
        &mut self,
        executor: Arc<dyn ProtocolExecutor>,
        descriptor: Arc<dyn ProtocolUiDescriptor>,
    ) -> Result<(), EngineError>;
    pub fn executor(&self, kind: &ProtocolKind) -> Result<&Arc<dyn ProtocolExecutor>, EngineError>;
    pub fn descriptor(&self, kind: &ProtocolKind) -> Option<&Arc<dyn ProtocolUiDescriptor>>;
}
```

A second registration of the same `ProtocolKind` returns `EngineError::DuplicateProtocol`.

## Runner

```rust
impl CollectionRunner {
    pub fn new(registry: Arc<ExecutorRegistry>) -> Self;

    pub async fn run(
        &self,
        collection: &Collection,
        target: RunTarget,
        options: &RunOptions,
        control: &RunControl,
    ) -> Result<RunReport, EngineError>;

    pub async fn run_request(
        &self,
        request: &RequestModel,
        scopes: VariableScopes,
        options: &RunOptions,
        control: &RunControl,
    ) -> Result<SingleRun, EngineError>;
}

pub enum RunTarget { Collection, Folder(ItemId), Request(ItemId) }

pub struct SingleRun {
    pub report: RunReport,
    pub response: Option<ResponseModel>, // Not redacted
}

pub struct RunControl {
    pub cancel: CancelToken,
    pub events: Option<Arc<dyn Fn(RunEvent) + Send + Sync>>,
}

impl CancelToken {
    pub fn new() -> Self;
    pub fn cancel(&self);
    pub fn is_cancelled(&self) -> bool;
}
```

- The caller MUST run these functions in a Tokio runtime with the time driver.
- `run_request` accepts a request with a custom `ProtocolKind`. It also gives the response to the future TUI.
- The runner returns `EngineError` only when the run cannot start. The report contains all step failures.
- A run cannot start when `opencollection.yml`, the active environment file, or the selected `.env` file has an
  error. A damaged `folder.yml` gives the status `error` to each step in that folder.
- The runner opens each request file immediately before its step. It unloads the file after the step if the
  caller did not open it earlier.

## Step sequence

1. If the caller cancelled the run, mark the remaining steps as `skipped`.
2. Open the request file.
3. Apply the default headers, authentication, and settings of the folders and the collection.
4. Find the executor for the `ProtocolKind`.
5. Resolve the variables.
6. Run the executor with the timeout and the cancel token.
7. Evaluate all assertions.
8. Evaluate all captures and store the values.
9. Redact the step result and send the progress event.
10. If the step did not pass and `stop_on_failure` is true, mark the remaining steps as `skipped`.

The engine records a warning for each script, unsupported action, unsupported environment option, and
unknown field.

A folder that the scan cannot read, or that exceeds the depth limit, is one step with the status `error`. Its
`path` is the folder path, and its `protocol` is empty.

`RunReport.warnings` contains only the warnings of the files that the run uses.

## Inheritance

| Item | Rule |
|------|------|
| Headers | The nearest value replaces other values with the same name. Names have no case sensitivity. |
| Authentication | Only `auth: inherit` inherits. The nearest folder or the collection supplies the value. |
| Settings | Each missing field or `inherit` value uses the nearest folder or collection value. |
| Proxy toggle | The `config.proxy.disabled` value of the collection sets `use_system_proxy`. |
| Client certificates | The list contains the environment certificates first and then the collection certificates. The first matching domain applies. |

A request without `auth` has no authentication. Bruno uses the same rule.

`run` and `run_request` copy `RunOptions.tls` and `RunOptions.use_cookie_jar` into `RequestOptions`. These values
replace the values in the request, because no collection file can contain them.

## Progress events

`RunEvent` has these variants. All text fields are redacted and sanitized.

| Variant | Fields |
|---------|--------|
| `RunStarted` | `total_steps` |
| `StepStarted` | `index`, `name`, `path` |
| `StepFinished` | `index`, `StepResult` |
| `RunFinished` | `status`, `Summary` |

`StepFinished` contains a boxed `StepResult`. A skipped step sends only `StepFinished`.

An event masks the secrets that the engine knows at that time. The engine cannot correct an earlier event when a
later step captures a value. Only the final report masks such a value.

The callback runs on the engine task. It MUST return quickly and MUST NOT block.

## EngineError

Each variant supplies `key()` and `args()`, as `CoreError` does.

| Variant | Key |
|---------|-----|
| `Core` | The key of the internal `CoreError` |
| `UnregisteredProtocol` | `error.engine.unregistered_protocol` |
| `DuplicateProtocol` | `error.engine.duplicate_protocol` |
| `UnknownTarget` | `error.engine.unknown_target` |
| `Timeout` | `error.engine.timeout` |
| `AssertionFailed` | `error.assertion.failed` |
| `UnknownOperator` | `error.assertion.unknown_operator` |
| `InvalidExpression` | `error.expression.invalid` |
| `InvalidPattern` | `error.assertion.invalid_pattern` |
| `ValueNotFound` | `error.expression.not_found` |
| `BodyNotJson` | `error.expression.body_not_json` |
| `BodyExceedsRamLimit` | `error.expression.body_exceeds_ram_limit` |

The warning keys are `warning.script_not_run`, `warning.action_unsupported`,
`warning.environment_option_unsupported`, and `warning.unknown_field`.
