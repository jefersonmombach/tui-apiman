# Contract: `apiman-core` and `apiman-engine` Additions

**Plan**: [../plan.md](../plan.md) | **Data model**: [../data-model.md](../data-model.md)

All existing functions keep their signatures. Field details are in the data model.

## Environments of a collection

```rust
impl Collection {
    /// One entry for each file, sorted by name. A damaged file gives an entry and no error.
    pub fn environment_entries(&self) -> Result<Vec<EnvironmentEntry>, CoreError>;

    /// For each secret variable of the environment, the other environments that use the same entry of
    /// the same secret file. The key is the variable name (FR-052).
    pub fn shared_secrets(&self, name: &str) -> Result<BTreeMap<String, Vec<String>>, CoreError>;

    pub fn open_environment(&self, name: &str) -> Result<EnvironmentDocument, CoreError>;

    /// Creates the two files. The result tells if the secret file already existed.
    pub fn create_environment(&self, name: &str) -> Result<CreatedEnvironment, CoreError>;

    /// Writes the secret file first and the environment file second.
    pub fn save_environment(
        &self,
        document: &mut EnvironmentDocument,
        changes: &[SecretChange],
        options: EnvironmentWriteOptions,
    ) -> Result<WriteOutcome, CoreError>;

    pub fn rename_environment(
        &self,
        from: &str,
        to: &str,
        options: EnvironmentWriteOptions,
    ) -> Result<(), CoreError>;

    /// Returns an error for `with_secret_file` if the file is not an own file, or if it is shared.
    pub fn delete_environment(&self, name: &str, with_secret_file: bool) -> Result<(), CoreError>;

    /// Creates the missing secret file of an environment. It never replaces a file.
    pub fn create_secret_file(&self, name: &str) -> Result<PathBuf, CoreError>;
}

pub fn environment_name(text: &str) -> Result<String, CoreError>;
```

Rules:

- Each function reads the files again. It does not trust a summary from the caller.
- Each write is atomic. Create and rename never replace an existing file.
- The environment files must be in the collection after the resolution of links. A permission in `PathAccess` does not
  change this rule.
- The secret file uses `PathAccess`, as the loader does.
- `rename_environment` also works for a damaged file. It then changes only the file name. The table "Rename" in
  [files.md](./files.md#rename) gives all other changes.
- `save_environment` moves each secret value of the environment file to the secret file. `rename_environment` refuses a
  file with such a value.
- No option permits a write of a secret value with the state `Tracked` or `Unknown`.
- After an error, the files have their old content, or the secret file already has the new value. No value is lost.

## Environment document

```rust
impl EnvironmentDocument {
    pub fn name(&self) -> &str;
    /// The canonical path of the file in the collection.
    pub fn path(&self) -> &Path;
    /// The environment as the loader reads it, for the secret file that applies.
    pub fn environment(&self) -> Result<Environment, CoreError>;
    pub fn variables(&self) -> Vec<EnvironmentVariable>;
    pub fn is_modified(&self) -> bool;
    pub fn discard_edits(&mut self);

    pub fn add(&mut self) -> usize;
    pub fn remove(&mut self, index: usize);
    pub fn rename(&mut self, index: usize, name: &str);
    pub fn set_value(&mut self, index: usize, value: &str) -> Result<(), CoreError>;
    pub fn set_disabled(&mut self, index: usize, disabled: bool);

    /// Returns the old plain value, so the caller can move it to the secret file.
    pub fn mark_secret(&mut self, index: usize) -> Result<Option<String>, CoreError>;
    pub fn unmark_secret(&mut self, index: usize);

    /// Removes the value of a secret variable from the file. It is used when the user types a new
    /// value for it, which then goes to the secret file. A value with variants stays.
    pub fn drop_literal(&mut self, index: usize);

    /// The names of the plain variables with a credential name and a literal value.
    pub fn credential_names(&self) -> Vec<String>;
}
```

- `set_value` and `mark_secret` give an error for a value with variants.
- `set_value` gives `CoreError::SecretValue` for a secret variable (FR-120 of feature 001).
- An index that does not exist has no effect.
- `SecretFileNotIgnored.path` is relative to the collection root when a `.gitignore` line can correct it, and absolute
  otherwise. The workspace offers the `.gitignore` dialog only for a relative path.

## Secret file

```rust
impl DotenvDocument {
    pub fn parse(text: String, path: &Path) -> Result<Self, CoreError>;
    pub fn get(&self, name: &str) -> Option<&str>;
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), CoreError>;
    pub fn text(&self) -> &str;
}

pub fn write::prepare_private(target: &Path, bytes: &[u8]) -> Result<PreparedWrite, CoreError>;
```

- For each accepted value, `DotenvValues::parse` gives the same value after `set`. A test uses the values of
  [research.md](../research.md#r4-write-of-a-secret-file).
- `prepare_private` gives a new file the mode `0600` on Unix.

`load_dotenv` gets the rule for a missing own secret file from [files.md](./files.md#missing-secret-file). The headless
run command uses the same function. Its arguments, its reports, and its exit codes do not change.

## Git

```rust
/// The state of one file that can contain secrets. The function resolves links first.
pub fn git::secret_file_state(path: &Path) -> SecretFileState;
```

It does not change the repository. It uses the time limit of `GitClient`.

## New errors

| Error | Key | Arguments |
|-------|-----|-----------|
| `EmptyVariableName` | `error.environment.empty_variable_name` | none |
| `DuplicateVariable` | `error.environment.duplicate_variable` | `name` |
| `VariableHasVariants` | `error.environment.variants` | `name` |
| `SecretNameNotSupported` | `error.environment.secret_name` | `name` |
| `SecretFileTracked` | `error.environment.secret_file_tracked` | `path` |
| `SecretFileNotIgnored` | `error.environment.secret_file_not_ignored` | `path` |
| `SecretFileUnchecked` | `error.environment.secret_file_unchecked` | `path` |
| `LiteralSecret` | `error.environment.literal_secret` | `name` |
| `SecretFileInUse` | `error.environment.secret_file_in_use` | `path` |

`InvalidName`, `NameInUse`, `OutsideCollection`, `WriteConflict`, `CommentLoss`, and `LimitExceeded` keep their keys. No
error contains a value.

## `apiman-engine`

```rust
impl RunSession {
    /// Gives the stored tokens of one environment to its new name.
    pub fn rename_environment(&mut self, from: &str, to: &str);
}
```
