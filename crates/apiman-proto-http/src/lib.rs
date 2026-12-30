//! HTTP protocol support for apiman.
//!
//! The crate provides [`HttpExecutor`], which sends HTTP and HTTPS requests, and
//! [`HttpUiDescriptor`], which describes the request editor. The application registers both
//! with the engine. The engine contains no protocol.
//!
//! # Example
//!
//! This function registers the protocol with the engine. Then the engine can run requests
//! of the HTTP protocol:
//!
//! ```
//! use std::sync::Arc;
//!
//! use apiman_engine::registry::ExecutorRegistry;
//! use apiman_proto_http::{HttpExecutor, HttpUiDescriptor};
//!
//! let mut registry = ExecutorRegistry::new();
//! registry
//!     .register_with_descriptor(
//!         Arc::new(HttpExecutor::new()),
//!         Arc::new(HttpUiDescriptor::new()),
//!     )
//!     .unwrap();
//! ```
//!
//! # Rules for the caller
//!
//! - Call `execute` inside a Tokio runtime that has the I/O driver and the time driver. The
//!   crate starts no task, so the caller's future drives every connection.
//! - Create one executor for each run that needs its own cookies. Two executors never share
//!   cookies or connections.
//! - Create the executor after the proxy variables have their final values. The executor reads
//!   them once, when it is created. An invalid variable gives an error at the first request that
//!   uses the system proxy.
//! - Drop the future to cancel the request. Dropping it closes the socket and deletes the
//!   temporary files of the response.
//! - Give the executor the paths outside the collection that it may read, with
//!   [`HttpExecutor::with_permitted_paths`]. Without a collection, only those paths are readable.
//!
//! # Rules for the executor
//!
//! - A 4xx or 5xx status is a valid response, not an error.
//! - A failure gives a [`CoreError`](apiman_core::error::CoreError) with one of the keys in
//!   [`HTTP_ERROR_KEYS`]. The error text never contains a secret value.
//! - The crate writes nothing to stdout or stderr.
//! - Each request uses its own deadline. The default is 30 seconds.

mod auth;
mod body;
mod connect;
mod cookies;
mod error;
mod executor;
mod files;
mod payload;
mod pool;
mod redirect;
mod target;
#[cfg(test)]
mod testing;
mod tls;
mod ui;

pub use ui::{HTTP_UI_KEYS, HttpUiDescriptor};

pub use error::HTTP_ERROR_KEYS;
pub use executor::HttpExecutor;
