//! The secrets that only the text of a diff shows (R9, FR-088). The redactor of the session knows
//! the values that are in use now. A diff also has old values and values of requests that are not
//! open. This module finds them by the names of the secret fields and of the sensitive headers.

use std::collections::BTreeSet;

use apiman_core::auth::is_secret_parameter;
use apiman_core::redact::Redactor;
use apiman_core::variables::contains_token;
use apiman_engine::registry::ExecutorRegistry;

/// A redactor for these values.
pub fn redactor(secrets: &[String]) -> Redactor {
    let none = std::iter::empty::<&str>;
    Redactor::new(none(), secrets, none())
}

/// The redactor of the session with the literal secrets that the rows of the diff have.
pub fn in_diff(diff: &str, registry: &ExecutorRegistry, session: &Redactor) -> Redactor {
    let names = secret_names(registry);
    let mut found = Vec::new();
    let mut dotenv = false;
    let mut sensitive_entry = false;
    // The indent of a secret key whose text is in the rows after it.
    let mut block: Option<usize> = None;
    for row in diff.lines() {
        if row.starts_with("+++ ") || row.starts_with("--- ") {
            let name = row.rsplit('/').next().unwrap_or_default();
            dotenv |= name.starts_with(".env");
            continue;
        }
        // The first character of a row says whether the row was added or removed.
        let Some(content) = row.get(1..).filter(|_| !row.starts_with('@')) else {
            sensitive_entry = false;
            block = None;
            continue;
        };
        let indent = content.len() - content.trim_start().len();
        let content = content.trim();
        if block.is_some_and(|limit| indent > limit || content.is_empty()) {
            if !content.is_empty() {
                found.push(content.to_owned());
            }
            continue;
        }
        block = None;
        if dotenv && let Some((_, value)) = content.split_once('=') {
            found.push(unquoted(value).to_owned());
            continue;
        }
        let content = content.trim_start_matches("- ").trim_start();
        let Some((key, value)) = content.split_once(':') else {
            continue;
        };
        let (key, value) = (unquoted(key), unquoted(value));
        if key == "name" {
            sensitive_entry = session.is_sensitive_header(value) || is_secret_parameter(value);
        }
        if !(names.contains(key) || (sensitive_entry && key == "value")) {
            continue;
        }
        if value.starts_with(['|', '>']) {
            block = Some(indent);
        } else if !contains_token(value) {
            found.push(value.to_owned());
        }
    }
    let mut redactor = session.clone();
    redactor.add_secrets(found);
    redactor
}

/// The last part of the path of each secret field, which is its key in a file.
fn secret_names(registry: &ExecutorRegistry) -> BTreeSet<&'static str> {
    registry
        .descriptors()
        .iter()
        .flat_map(|descriptor| descriptor.tabs().iter().chain(descriptor.defaults_tabs()))
        .flat_map(|tab| &tab.fields)
        .filter(|field| field.secret)
        .filter_map(|field| field.payload_path.rsplit('.').next())
        .collect()
}

/// A YAML value on one row, without its quotes.
fn unquoted(text: &str) -> &str {
    let text = text.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            return inner;
        }
    }
    text
}
