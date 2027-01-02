//! The save steps of the open request (data-model "State transitions", FR-064, FR-065, FR-111).
//! The rule of FR-111 is checked here, before the file is written.

use apiman_core::auth::is_secret_parameter;
use apiman_core::protocol::{FieldDescriptor, FieldKind, TabDescriptor};
use apiman_core::redact::Redactor;
use apiman_core::variables::contains_token;

use super::editor::OpenRequest;

/// The name of the first literal secret that a save would add or change (FR-111). A value is a
/// literal secret when it is not empty, it has no variable name such as `{{token}}`, and it
/// differs from the saved file. A secret that the file already has does not block a save.
/// The name is the last part of the payload path, or the name of the header.
pub fn literal_secret(
    open: &OpenRequest,
    tabs: &[TabDescriptor],
    redactor: &Redactor,
) -> Option<String> {
    for tab in tabs {
        for field in &tab.fields {
            let name = field
                .payload_path
                .rsplit('.')
                .next()
                .unwrap_or(field.payload_path)
                .to_owned();
            match field.kind {
                FieldKind::Text | FieldKind::MultilineText if field.secret => {
                    let value = open.text_of(field);
                    let changed =
                        open.saved_text(field.payload_path).as_deref() != Some(value.as_str());
                    if changed && is_literal(&value) {
                        return Some(name);
                    }
                }
                FieldKind::KeyValueList => {
                    for index in 0..open.entry_count(field) {
                        let Some(parts) = open.entry_parts(field, index) else {
                            continue;
                        };
                        let sensitive = is_secret_entry(field, &parts.name, redactor);
                        // An entry can move, so the saved list decides and not the position.
                        let changed = !open.saved_has_entry(field, &parts.name, &parts.value);
                        if sensitive && changed && is_literal(&parts.value) {
                            let header = if parts.name.is_empty() {
                                name.clone()
                            } else {
                                parts.name
                            };
                            return Some(header);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// True when the value of this entry is a secret. The field decides, the name of a header, or the
/// name of a parameter in a list that can have credentials (FR-068).
pub fn is_secret_entry(field: &FieldDescriptor, name: &str, redactor: &Redactor) -> bool {
    field.secret
        || redactor.is_sensitive_header(name)
        || (field.credential_names && is_secret_parameter(name))
}

/// True for a value that a file would store as a literal secret.
fn is_literal(value: &str) -> bool {
    !value.is_empty() && !contains_token(value)
}
