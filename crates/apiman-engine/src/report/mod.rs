//! Run reports.
//!
//! During a run, the text of a step is redacted. The final pass redacts, sanitizes, and
//! then shortens the text.

pub mod json;
pub mod junit;

use apiman_core::error::{CoreError, FileWarning, MessageArgs};
use apiman_core::i18n::I18nCatalog;
use apiman_core::redact::{REDACTED, Redactor};
use apiman_core::sanitize::sanitize;
use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};

use crate::error::EngineError;

/// The version of the report format.
pub const SCHEMA_VERSION: u32 = 1;

/// The maximum number of characters of `actual` in a report.
const MAX_ACTUAL_CHARS: usize = 256;

fn as_map<S: Serializer>(args: &MessageArgs, serializer: S) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(args.len()))?;
    for (name, value) in args {
        map.serialize_entry(name, value)?;
    }
    map.end()
}

/// An error or a warning, as a translation key with arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Message {
    pub key: &'static str,
    #[serde(serialize_with = "as_map")]
    pub args: MessageArgs,
    /// The translated text. The JSON export sets it.
    #[serde(rename = "message")]
    text: String,
}

impl Message {
    /// The translated and sanitized text.
    pub fn translate(&self, catalog: &I18nCatalog) -> String {
        let args: Vec<(&str, &str)> = self
            .args
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        sanitize(&catalog.format(self.key, &args)).into_owned()
    }

    pub fn new(key: &'static str, args: MessageArgs) -> Self {
        Self {
            key,
            args,
            text: String::new(),
        }
    }
}

impl From<&EngineError> for Message {
    fn from(error: &EngineError) -> Self {
        Self::new(error.key(), error.args())
    }
}

impl From<&CoreError> for Message {
    fn from(error: &CoreError) -> Self {
        Self::new(error.key(), error.args())
    }
}

impl From<&FileWarning> for Message {
    fn from(warning: &FileWarning) -> Self {
        Self::new(warning.key(), warning.args().to_vec())
    }
}

/// The result of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    #[default]
    Passed,
    Failed,
    Cancelled,
}

/// The result of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Passed,
    /// An assertion or a capture failed.
    Failed,
    /// The request did not complete.
    Error,
    Cancelled,
    /// The step did not start.
    Skipped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct StepCounts {
    pub total: u64,
    pub passed: u64,
    pub failed: u64,
    pub error: u64,
    pub cancelled: u64,
    pub skipped: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AssertionCounts {
    pub total: u64,
    pub passed: u64,
    pub failed: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub steps: StepCounts,
    pub assertions: AssertionCounts,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResponseHeader {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResponseSummary {
    pub status_code: u32,
    pub duration_ms: u64,
    pub byte_size: u64,
    /// `None` when the run omits all headers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<Vec<ResponseHeader>>,
    pub body_on_disk: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AssertionResult {
    pub expression: String,
    pub operator: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    pub passed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Message>,
}

/// The result of one capture. It never contains the value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CaptureResult {
    pub variable: String,
    pub passed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Message>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StepResult {
    pub name: String,
    /// The path of the request file, relative to the collection root.
    pub path: String,
    /// Empty when the protocol of a damaged file is unknown.
    pub protocol: String,
    pub status: StepStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<ResponseSummary>,
    pub assertions: Vec<AssertionResult>,
    pub captures: Vec<CaptureResult>,
    /// The warnings of the request file.
    pub warnings: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Message>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RunReport {
    pub schema_version: u32,
    pub name: String,
    pub status: RunStatus,
    /// Unix time in milliseconds.
    pub started_at: u64,
    pub duration_ms: u64,
    pub summary: Summary,
    /// The warnings of the collection, folder, and environment files.
    pub warnings: Vec<Message>,
    pub steps: Vec<StepResult>,
}

/// Changes each text in place.
type Change<'a> = dyn FnMut(&mut String) + 'a;

fn change_message(message: &mut Message, change: &mut Change<'_>) {
    message.args.iter_mut().for_each(|(_, value)| change(value));
}

impl StepResult {
    /// A step that has no result yet.
    pub(crate) fn new(name: String, path: String, protocol: String) -> Self {
        Self {
            name,
            path,
            protocol,
            status: StepStatus::Skipped,
            response: None,
            assertions: Vec::new(),
            captures: Vec::new(),
            warnings: Vec::new(),
            error: None,
        }
    }

    fn change_text(&mut self, change: &mut Change<'_>) {
        change(&mut self.name);
        change(&mut self.path);
        change(&mut self.protocol);
        for header in self
            .response
            .iter_mut()
            .flat_map(|response| response.headers.iter_mut().flatten())
        {
            change(&mut header.name);
            change(&mut header.value);
        }
        for assertion in &mut self.assertions {
            change(&mut assertion.expression);
            change(&mut assertion.operator);
            assertion.expected.iter_mut().for_each(&mut *change);
            assertion.actual.iter_mut().for_each(&mut *change);
            if let Some(error) = &mut assertion.error {
                change_message(error, change);
            }
        }
        for capture in &mut self.captures {
            change(&mut capture.variable);
            if let Some(error) = &mut capture.error {
                change_message(error, change);
            }
        }
        for message in self.warnings.iter_mut().chain(&mut self.error) {
            change_message(message, change);
        }
    }

    /// Masks the sensitive headers and the known secrets.
    pub(crate) fn redact(&mut self, redactor: &Redactor) {
        for header in self
            .response
            .iter_mut()
            .flat_map(|response| response.headers.iter_mut().flatten())
        {
            if redactor.is_sensitive_header(&header.name) {
                REDACTED.clone_into(&mut header.value);
            }
        }
        self.change_text(&mut |text| redact(text, redactor));
    }

    /// Redacts, sanitizes, and then shortens the text.
    pub(crate) fn finish(&mut self, redactor: &Redactor) {
        self.redact(redactor);
        self.change_text(&mut clean);
        for actual in self.assertions.iter_mut().filter_map(|a| a.actual.as_mut()) {
            if let Some((end, _)) = actual.char_indices().nth(MAX_ACTUAL_CHARS) {
                actual.truncate(end);
            }
        }
    }
}

fn redact(text: &mut String, redactor: &Redactor) {
    let redacted = redactor.text(text);
    if redacted != *text {
        *text = redacted.into_owned();
    }
}

fn clean(text: &mut String) {
    let sanitized = sanitize(text);
    if sanitized != *text {
        *text = sanitized.into_owned();
    }
}

impl Summary {
    pub(crate) fn of(steps: &[StepResult]) -> Self {
        let mut summary = Self::default();
        for step in steps {
            summary.steps.total += 1;
            *match step.status {
                StepStatus::Passed => &mut summary.steps.passed,
                StepStatus::Failed => &mut summary.steps.failed,
                StepStatus::Error => &mut summary.steps.error,
                StepStatus::Cancelled => &mut summary.steps.cancelled,
                StepStatus::Skipped => &mut summary.steps.skipped,
            } += 1;
            for assertion in &step.assertions {
                summary.assertions.total += 1;
                if assertion.passed {
                    summary.assertions.passed += 1;
                } else {
                    summary.assertions.failed += 1;
                }
            }
        }
        summary
    }
}

impl RunReport {
    /// Calculates the summary and the status, and does the final pass over all text.
    pub(crate) fn finish(&mut self, redactor: &Redactor, cancelled: bool) {
        for step in &mut self.steps {
            step.finish(redactor);
        }
        let change = &mut |text: &mut String| {
            redact(text, redactor);
            clean(text);
        };
        change(&mut self.name);
        for warning in &mut self.warnings {
            change_message(warning, change);
        }
        self.summary = Summary::of(&self.steps);
        self.status = if cancelled {
            RunStatus::Cancelled
        } else if self.summary.steps.failed + self.summary.steps.error > 0 {
            RunStatus::Failed
        } else {
            RunStatus::Passed
        };
    }
}
