//! Converts the run command into engine options, checks the files, and runs the engine.
//!
//! The order of the checks follows the "Check order" of the CLI contract. Each error stops the
//! run before the first request.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use apiman_core::collection::write;
use apiman_core::error::CoreError;
use apiman_core::i18n::I18nCatalog;
use apiman_core::sanitize::sanitize;
use apiman_engine::cancel::CancelToken;
use apiman_engine::error::EngineError;
use apiman_engine::event::RunEvent;
use apiman_engine::options::{RunOptions, RunTarget, TlsOptions};
use apiman_engine::report::{Message, RunReport, RunStatus, StepResult, StepStatus};
use apiman_engine::runner::{CollectionRunner, RunControl};

use crate::args::{EnvironmentSource, RunCommand, SharedArgs};
use crate::console::{self, Colors};
use crate::{protocols, report, signals, target};

const OK: u8 = 0;
const FAILED: u8 = 1;

/// The output settings of one call.
#[derive(Clone, Copy, Debug, Default)]
pub struct Output {
    pub colors: Colors,
    pub quiet: bool,
}

/// Runs the run command. It returns the exit code.
pub fn run(command: &RunCommand, catalog: &I18nCatalog, output: &Output) -> u8 {
    let errors = output.colors.stderr;
    let fail = |message: &str| {
        let _ = console::error_line(catalog, message, errors);
        FAILED
    };
    // The insecure warning comes before the run. It also shows with `--quiet`.
    if command.shared.insecure {
        let _ = console::warning_line(catalog, catalog.get("cli.warning.insecure"), errors);
    }
    if let Err(message) = check_shared(&command.shared, catalog) {
        return fail(&message);
    }
    let output_path = match check_output(command.output.as_deref(), catalog) {
        Ok(path) => path,
        Err(message) => return fail(&message),
    };
    let cancel = CancelToken::new();
    if let Err(error) = signals::start(cancel.clone()) {
        return fail(&runtime_error(catalog, &error.to_string()));
    }
    let resolved = match target::resolve(&command.target, catalog) {
        Ok(resolved) => resolved,
        Err(message) => return fail(&message),
    };
    let events = (!output.quiet).then(|| {
        let progress = Arc::new(Progress::new(catalog.clone(), output.colors.stderr));
        let callback: Arc<dyn Fn(RunEvent) + Send + Sync> =
            Arc::new(move |event| progress.handle(event));
        callback
    });
    let control = RunControl {
        cancel: cancel.clone(),
        events,
    };
    let report = match execute(
        &resolved.collection,
        resolved.target,
        &options(command),
        &control,
    ) {
        Ok(report) => report,
        Err(Failure::Engine(error)) => {
            return fail(&Message::from(&error).translate(catalog));
        }
        Err(Failure::Runtime(detail)) => return fail(&runtime_error(catalog, &detail)),
    };
    if report.steps.is_empty() {
        let shown = resolved.display.display().to_string();
        return fail(&catalog.format("cli.error.no_requests", &[("path", &shown)]));
    }
    if !output.quiet {
        step_warnings(&report, catalog, errors);
    }
    // The file report has no colors. The stdout report keeps the color decision.
    let colors = output_path.is_none() && output.colors.stdout;
    let text = report::render(&report, command.reporter, catalog, colors);
    let written = match &output_path {
        Some(path) => write::replace(path, text.as_bytes()).map_err(|error| error.to_string()),
        None => console::stdout(&text).map_err(|error| error.to_string()),
    };
    if let Err(detail) = written {
        return fail(&catalog.format("cli.error.write_report", &[("detail", &detail)]));
    }
    if cancel.is_cancelled() || report.status == RunStatus::Cancelled {
        let _ = console::warning_line(catalog, catalog.get("cli.warning.cancelled"), errors);
        return FAILED;
    }
    if report.status == RunStatus::Passed {
        OK
    } else {
        FAILED
    }
}

fn runtime_error(catalog: &I18nCatalog, detail: &str) -> String {
    catalog.format("cli.error.runtime", &[("detail", detail)])
}

/// The failures of the engine call.
enum Failure {
    Engine(EngineError),
    Runtime(String),
}

/// Runs the engine on a current-thread runtime (R8).
fn execute(
    collection: &apiman_core::collection::Collection,
    target: RunTarget,
    options: &RunOptions,
    control: &RunControl,
) -> Result<RunReport, Failure> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Failure::Runtime(error.to_string()))?;
    let runner = CollectionRunner::new(Arc::new(protocols::registry()));
    let result = runtime.block_on(runner.run(collection, target, options, control));
    runtime.shutdown_background();
    result.map_err(Failure::Engine)
}

/// The warnings of the report and of each step, after the run.
fn step_warnings(report: &RunReport, catalog: &I18nCatalog, color: bool) {
    let messages = report
        .warnings
        .iter()
        .chain(report.steps.iter().flat_map(|step| step.warnings.iter()));
    for message in messages {
        let _ = console::warning_line(catalog, &message.translate(catalog), color);
    }
}

/// Checks each file of a flag: a regular file that the process can open. The run and the
/// workspace use the same checks (FR-053).
pub fn check_shared(shared: &SharedArgs, catalog: &I18nCatalog) -> Result<(), String> {
    let mut paths: Vec<(&str, &Path)> = Vec::new();
    if let Some(EnvironmentSource::Path(path)) = &shared.environment {
        paths.push(("--env", path));
    }
    if let Some(path) = &shared.dotenv_file {
        paths.push(("--env-file", path));
    }
    if let Some(path) = &shared.ca_path {
        paths.push(("--cacert", path));
    }
    if let Some(certificate) = &shared.client_certificate {
        paths.push(("--client-cert", &certificate.certificate));
        paths.push(("--client-key", &certificate.private_key));
    }
    for (flag, path) in paths {
        check_file(catalog, flag, path)?;
    }
    Ok(())
}

fn check_file(catalog: &I18nCatalog, flag: &str, path: &Path) -> Result<(), String> {
    let wrap = |message: &str| {
        catalog.format(
            "cli.error.flag_file",
            &[("flag", flag), ("message", message)],
        )
    };
    let shown = path.display().to_string();
    let metadata = fs::metadata(path)
        .map_err(|error| wrap(&Message::from(&CoreError::io(path, &error)).translate(catalog)))?;
    // The type check comes first. An open call on a named pipe can block.
    if !metadata.is_file() {
        return Err(wrap(
            &catalog.format("cli.error.not_a_file", &[("path", &shown)]),
        ));
    }
    File::open(path)
        .map(drop)
        .map_err(|error| wrap(&Message::from(&CoreError::io(path, &error)).translate(catalog)))
}

/// Resolves the output path and checks that the report can be written. It writes nothing.
fn check_output(path: Option<&Path>, catalog: &I18nCatalog) -> Result<Option<PathBuf>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    let fail = |error: &io::Error| Message::from(&CoreError::io(path, error)).translate(catalog);
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // Links are resolved first. A new file uses the resolved parent and its name.
    let resolved = match fs::canonicalize(path) {
        Ok(resolved) => resolved,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let directory = fs::canonicalize(parent).map_err(|error| fail(&error))?;
            directory.join(path.file_name().unwrap_or_default())
        }
        Err(error) => return Err(fail(&error)),
    };
    if let Ok(metadata) = fs::metadata(&resolved)
        && !metadata.is_file()
    {
        let shown = path.display().to_string();
        return Err(catalog.format("cli.error.not_a_file", &[("path", &shown)]));
    }
    // This write finds a directory without write permission before the run starts.
    write::prepare(&resolved, b"")
        .map(drop)
        .map_err(|error| Message::from(&error).translate(catalog))?;
    Ok(Some(resolved))
}

/// Converts the run command into engine options.
fn options(command: &RunCommand) -> RunOptions {
    let mut options = shared_options(&command.shared);
    options.stop_on_failure = command.stop_on_failure;
    options.skip_all_headers = command.skip_all_headers;
    // No user can start a token call during a run (FR-057 of feature 006).
    options.always_fetch_tokens = true;
    options
}

/// Converts the flags that the run and the workspace share into engine options. The RAM limit
/// is the flag value, or the default of the engine when there is no flag.
pub fn shared_options(shared: &SharedArgs) -> RunOptions {
    let mut options = RunOptions {
        overrides: shared.variables.clone(),
        process_variables: shared.permitted_variables.clone(),
        timeout: shared.timeout_ms.map(Duration::from_millis),
        max_redirects: shared.max_redirects,
        use_cookie_jar: !shared.disable_cookies,
        dotenv_file: shared.dotenv_file.clone(),
        use_system_proxy: !shared.no_proxy,
        tls: TlsOptions {
            ca_path: shared.ca_path.clone(),
            use_default_trust_store: !shared.ignore_default_trust_store,
            allow_insecure_tls: shared.insecure,
            client_certificate: shared.client_certificate.clone(),
        },
        ..RunOptions::default()
    };
    if let Some(bytes) = shared.max_ram_bytes {
        options.ram_limit = bytes;
    }
    match &shared.environment {
        Some(EnvironmentSource::Name(name)) => options.environment = Some(name.clone()),
        Some(EnvironmentSource::Path(path)) => options.environment_file = Some(path.clone()),
        None => {}
    }
    options
}

/// Writes one progress line per step event. The lines go to stderr only (FR-054).
struct Progress {
    catalog: I18nCatalog,
    color: bool,
    total: AtomicUsize,
}

impl Progress {
    fn new(catalog: I18nCatalog, color: bool) -> Self {
        Self {
            catalog,
            color,
            total: AtomicUsize::new(0),
        }
    }

    fn handle(&self, event: RunEvent) {
        let total = self.total.load(Ordering::Relaxed).to_string();
        let line = match event {
            RunEvent::RunStarted { total_steps } => {
                self.total.store(total_steps, Ordering::Relaxed);
                return;
            }
            RunEvent::RunFinished { .. } => return,
            RunEvent::StepStarted { index, name, path } => self.catalog.format(
                "cli.progress.started",
                &[
                    ("index", &(index + 1).to_string()),
                    ("total", &total),
                    ("name", &sanitize(&name)),
                    ("path", &sanitize(&path)),
                ],
            ),
            RunEvent::StepFinished { index, result } => self.finished(index, &total, &result),
        };
        let _ = console::stderr_line(&line);
    }

    fn finished(&self, index: usize, total: &str, result: &StepResult) -> String {
        let status = report::status_text(result.status, &self.catalog);
        let status = console::paint(status, report::status_code(result.status), self.color);
        let index = (index + 1).to_string();
        let name = sanitize(&result.name).into_owned();
        if result.status == StepStatus::Skipped {
            return self.catalog.format(
                "cli.progress.skipped",
                &[
                    ("index", &index),
                    ("total", total),
                    ("status", &status),
                    ("name", &name),
                ],
            );
        }
        let duration = result
            .response
            .as_ref()
            .map_or(0, |r| r.duration_ms)
            .to_string();
        self.catalog.format(
            "cli.progress.finished",
            &[
                ("index", &index),
                ("total", total),
                ("status", &status),
                ("name", &name),
                ("duration", &duration),
            ],
        )
    }
}
