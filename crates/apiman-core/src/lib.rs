//! Core domain code of tui-apiman.
//!
//! This crate has no network, protocol, terminal, or async runtime dependencies.
//!
//! - [`collection`] scans, loads, and writes OpenCollection files.
//! - [`request`] and [`response`] contain the domain models.
//! - [`protocol`] contains the traits that each protocol crate implements.
//! - [`auth`] contains the OAuth 2.0 configuration and the formats of a sign-in.
//! - [`variables`] resolves variables, environments, and `.env` files.
//! - [`redact`] and [`sanitize`] make text safe for output.
//! - [`i18n`] translates the keys of errors and warnings.
//!
//! An error contains a translation key and arguments. It does not contain user text.

pub mod auth;
pub mod collection;
pub mod error;
pub mod git;
pub mod i18n;
pub mod limits;
pub mod protocol;
pub mod redact;
pub mod request;
pub mod response;
pub mod sanitize;
pub mod variables;
pub mod yaml;
