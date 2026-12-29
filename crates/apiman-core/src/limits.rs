//! Named constants for all input limits.

/// Maximum size of one YAML file.
pub const MAX_YAML_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum nesting depth of one YAML document.
pub const MAX_YAML_DEPTH: usize = 64;
/// Maximum number of nodes in one document after alias expansion.
pub const MAX_YAML_NODES: usize = 1_000_000;
/// Maximum number of scalar and key bytes in one document after alias expansion.
pub const MAX_YAML_EXPANDED_BYTES: usize = 32 * 1024 * 1024;
/// Maximum directory depth of a collection.
pub const MAX_DIRECTORY_DEPTH: usize = 64;
/// Maximum size of one `.env` file.
pub const MAX_DOTENV_FILE_BYTES: u64 = 1024 * 1024;
/// Maximum depth of variable expansion.
pub const MAX_EXPANSION_DEPTH: usize = 64;
/// Maximum number of variable expansions in one text.
pub const MAX_EXPANSIONS_PER_TEXT: usize = 10_000;
/// Maximum size of one text after variable expansion.
pub const MAX_RESOLVED_TEXT_BYTES: usize = 32 * 1024 * 1024;
