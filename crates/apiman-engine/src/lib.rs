//! Headless execution engine of tui-apiman.
//!
//! The engine runs the requests of a collection in sequence, checks the responses, and
//! creates redacted reports. It writes nothing to stdout or stderr.
//!
//! The engine contains no protocol. The application registers one executor for each
//! protocol. The application also supplies a Tokio runtime with the time driver.
//!
//! # Example
//!
//! This function runs a collection and returns a JUnit XML report:
//!
//! ```
//! use std::path::Path;
//! use std::sync::Arc;
//!
//! use apiman_core::collection::{Collection, PathAccess};
//! use apiman_core::i18n::I18nCatalog;
//! use apiman_core::protocol::ProtocolExecutor;
//! use apiman_engine::error::EngineError;
//! use apiman_engine::options::{RunOptions, RunTarget};
//! use apiman_engine::registry::ExecutorRegistry;
//! use apiman_engine::runner::{CollectionRunner, RunControl};
//!
//! pub async fn run_collection(
//!     root: &Path,
//!     executor: Arc<dyn ProtocolExecutor>,
//! ) -> Result<String, EngineError> {
//!     let mut registry = ExecutorRegistry::new();
//!     registry.register(executor)?;
//!     let runner = CollectionRunner::new(Arc::new(registry));
//!
//!     let collection = Collection::scan(root, &PathAccess::default())?;
//!     let options = RunOptions {
//!         environment: Some("ci".to_owned()),
//!         stop_on_failure: true,
//!         ..RunOptions::default()
//!     };
//!     // `control.cancel` stops the run. `control.events` receives the progress.
//!     let control = RunControl::default();
//!     let report = runner
//!         .run(&collection, RunTarget::Collection, &options, &control)
//!         .await?;
//!     Ok(report.to_junit_xml(&I18nCatalog::english()))
//! }
//! ```

pub mod assertion;
pub mod cancel;
pub mod error;
pub mod event;
pub mod expression;
pub mod inherit;
pub mod oauth2;
pub mod options;
pub mod registry;
pub mod report;
pub mod runner;
mod secrets;
pub mod session;
