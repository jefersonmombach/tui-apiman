//! List, create, save, rename, and delete of the environments of a collection (feature 007).
//!
//! Each operation reads the files again. All checks and questions come before the first write,
//! and the secret file is always written before the environment file.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::environment_document::{EnvironmentDocument, EnvironmentVariable};
use super::manage::{name_in_use, safe_name, set_key};
use super::scan::ENVIRONMENT_DIR;
use super::write::{self, Fingerprint, WriteOptions};
use super::{Collection, PathAccess, WriteOutcome};
use crate::error::{CoreError, Limit};
use crate::git::{SecretFileState, secret_file_state};
use crate::limits::MAX_DOTENV_FILE_BYTES;
use crate::variables::dotenv::{DEFAULT_FILE, DotenvDocument, is_name, is_own_file};
use crate::variables::environment::Environment;
use crate::yaml::Node;
use crate::yaml::emit::emit;
use crate::yaml::parse::parse;
use crate::yaml::schema::FileKind;

const IGNORE_FILE: &str = ".gitignore";

/// Permits the write of a file without YAML comments, for example a secret file.
const NOT_YAML: WriteOptions = WriteOptions {
    allow_comment_loss: true,
    allow_overwrite: false,
};

/// One file in `environments/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentEntry {
    /// The file name without `.yml`.
    pub name: String,
    pub state: EnvironmentState,
}

/// The result of the read of an environment file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvironmentState {
    Read(EnvironmentSummary),
    Damaged,
}

/// The facts about an environment that the list and its dialogs show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentSummary {
    pub variables: usize,
    /// True if at least one enabled variable is secret.
    pub has_secrets: bool,
    /// The secret file that applies, relative to the collection root if possible.
    pub secret_file: PathBuf,
    /// True if the secret file is `.env.<environment>` in the collection root.
    pub own_secret_file: bool,
    pub secret_file_exists: bool,
    /// True if a different environment uses the secret file, or if a damaged file could use it.
    pub secret_file_shared: bool,
}

/// The result of a create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedEnvironment {
    pub name: String,
    /// The secret file, relative to the collection root.
    pub secret_file: PathBuf,
    /// True if the secret file was there before. It did not change.
    pub secret_file_existed: bool,
}

/// A new value for the secret file.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretChange {
    pub name: String,
    pub value: String,
    /// False keeps an existing entry, for the copy after a rename of a variable.
    pub replace: bool,
}

impl fmt::Debug for SecretChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretChange")
            .field("name", &self.name)
            .field("value", &"[REDACTED]")
            .field("replace", &self.replace)
            .finish()
    }
}

/// The permissions of the user for one save. All are off by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnvironmentWriteOptions {
    /// The permissions for the environment file.
    pub file: WriteOptions,
    /// Permits one new line in the `.gitignore` file of the collection.
    pub add_to_gitignore: bool,
}

/// The name of an environment, which is also its file name. A name that a file cannot have on
/// each system gives an error. No character changes automatically.
pub fn environment_name(text: &str) -> Result<String, CoreError> {
    match safe_name(text) {
        Ok(name) if name == text => Ok(name),
        _ => Err(CoreError::InvalidName),
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

fn remove_file(path: &Path) -> Result<(), CoreError> {
    fs::remove_file(path).map_err(|error| CoreError::io(path, &error))
}

/// The secret file that an environment selects, as the file names it.
fn selected_file(environment: &Environment) -> &Path {
    let path = environment.dotenv_path.as_deref();
    path.unwrap_or(Path::new(DEFAULT_FILE))
}

/// The place of a secret file, for a comparison. Two links to one file are equal.
fn place(root: &Path, file: &Path) -> PathBuf {
    let path = root.join(file);
    fs::canonicalize(&path).unwrap_or(path)
}

/// A path relative to the collection root, if the file is in the collection.
fn relative(root: &Path, path: &Path) -> PathBuf {
    let path = root.join(path);
    path.strip_prefix(root).unwrap_or(&path).to_path_buf()
}

/// True if a variable is secret and has a value in the environment file.
fn literal_secret(document: &EnvironmentDocument) -> Option<String> {
    let literal = document.variables().into_iter().find(|variable| {
        let has_value = variable.value.as_ref().is_some_and(|v| !v.is_empty());
        variable.secret && (variable.has_variants || has_value)
    })?;
    Some(literal.name)
}

/// The checks that need no other file.
fn validate(document: &EnvironmentDocument, changes: &[SecretChange]) -> Result<(), CoreError> {
    let variables = document.variables();
    let mut enabled: Vec<&str> = Vec::new();
    for variable in &variables {
        let name = variable.name.as_str();
        if name.is_empty() {
            return Err(CoreError::EmptyVariableName);
        }
        if variable.secret && !is_name(name) {
            return Err(CoreError::SecretNameNotSupported { name: name.into() });
        }
        if !variable.disabled {
            enabled.push(name);
        }
    }
    enabled.sort_unstable();
    if let Some(pair) = enabled.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(CoreError::DuplicateVariable {
            name: pair[0].to_owned(),
        });
    }
    let mut new: HashMap<&str, &str> = HashMap::new();
    for change in changes.iter().filter(|change| change.replace) {
        let old = new.insert(&change.name, &change.value);
        // One entry cannot contain two values.
        if old.is_some_and(|old| old != change.value) {
            return Err(CoreError::LiteralSecret {
                name: change.name.clone(),
            });
        }
    }
    Ok(())
}

/// Applies the new values, and then moves the values of the environment file (R17).
fn apply_secrets(
    secrets: &mut DotenvDocument,
    document: &EnvironmentDocument,
    changes: &[SecretChange],
) -> Result<(), CoreError> {
    let variables = document.variables();
    let literals = || {
        let value = |v: &EnvironmentVariable| v.value.clone();
        variables
            .iter()
            .filter(|variable| variable.secret)
            .filter_map(move |variable| Some((variable, value(variable)?)))
    };
    let blocked = |name: &str| CoreError::LiteralSecret {
        name: name.to_owned(),
    };
    if let Some(variable) = variables.iter().find(|v| v.secret && v.has_variants) {
        return Err(blocked(&variable.name));
    }
    // The value in the environment file applies today, so it replaces the entry. An empty value
    // replaces nothing, because the entry would be lost.
    for (variable, value) in literals().filter(|(variable, _)| !variable.disabled) {
        if !value.is_empty() || secrets.get(&variable.name).is_none() {
            secrets.set(&variable.name, &value)?;
        }
    }
    for change in changes {
        if change.replace || secrets.get(&change.name).is_none() {
            secrets.set(&change.name, &change.value)?;
        }
    }
    for (variable, value) in literals().filter(|(variable, _)| variable.disabled) {
        match secrets.get(&variable.name) {
            None => secrets.set(&variable.name, &value)?,
            Some(current) if current == value || value.is_empty() => {}
            Some(_) => return Err(blocked(&variable.name)),
        }
    }
    Ok(())
}

/// One line for `.gitignore` that matches exactly this path. `None` for a path that a line cannot
/// contain.
fn ignore_line(relative: &Path) -> Option<String> {
    let mut line = String::new();
    for part in relative.components() {
        line.push('/');
        for character in part.as_os_str().to_str()?.chars() {
            if matches!(character, '\n' | '\r') {
                return None;
            }
            if matches!(character, '\\' | '*' | '?' | '[' | ']') {
                line.push('\\');
            }
            line.push(character);
        }
    }
    // Git removes the spaces at the end of a line, except after a backslash.
    let kept = line.trim_end_matches(' ').len();
    let spaces = line.len() - kept;
    line.truncate(kept);
    line.extend(std::iter::repeat_n("\\ ", spaces));
    Some(line)
}

impl Collection {
    /// The directory of the environments. It must be in the collection, also after the resolution
    /// of links. A permission of the caller does not change this rule.
    fn environment_directory(&self) -> Result<PathBuf, CoreError> {
        PathAccess::default().check(self.root(), Path::new(ENVIRONMENT_DIR))
    }

    /// The file of an environment in its directory. The file can be a link.
    fn environment_file(&self, name: &str) -> Result<PathBuf, CoreError> {
        let unknown = || CoreError::UnknownEnvironment {
            name: name.to_owned(),
        };
        if name.is_empty() || name.contains(['/', '\\']) {
            return Err(unknown());
        }
        let directory = match self.environment_directory() {
            Err(CoreError::NotFound { .. }) => return Err(unknown()),
            result => result?,
        };
        let file = directory.join(format!("{name}.yml"));
        if exists(&file) {
            Ok(file)
        } else {
            Err(unknown())
        }
    }

    /// Each environment with its data, or `None` for a damaged file.
    fn read_environments(&self) -> Result<Vec<(String, Option<Environment>)>, CoreError> {
        let read = |name: String| {
            let environment = self.environment(&name).ok();
            (name, environment)
        };
        Ok(self.environments()?.into_iter().map(read).collect())
    }

    /// One entry for each environment file, sorted by name. A damaged file gives an entry and no
    /// error.
    pub fn environment_entries(&self) -> Result<Vec<EnvironmentEntry>, CoreError> {
        let environments = self.read_environments()?;
        let damaged = environments.iter().any(|(_, read)| read.is_none());
        let mut users: HashMap<PathBuf, usize> = HashMap::new();
        for environment in environments.iter().filter_map(|(_, read)| read.as_ref()) {
            let place = place(self.root(), selected_file(environment));
            *users.entry(place).or_default() += 1;
        }
        let summary = |name: &str, environment: &Environment| {
            let file = selected_file(environment);
            EnvironmentSummary {
                variables: environment.variables.len(),
                has_secrets: environment
                    .variables
                    .iter()
                    .any(|v| v.secret && !v.disabled),
                secret_file: relative(self.root(), file),
                own_secret_file: environment.dotenv_path.is_some()
                    && is_own_file(self.root(), file, name),
                secret_file_exists: self.root().join(file).exists(),
                secret_file_shared: damaged || users[&place(self.root(), file)] > 1,
            }
        };
        Ok(environments
            .iter()
            .map(|(name, read)| EnvironmentEntry {
                name: name.clone(),
                state: read
                    .as_ref()
                    .map_or(EnvironmentState::Damaged, |environment| {
                        EnvironmentState::Read(summary(name, environment))
                    }),
            })
            .collect())
    }

    /// The summary of one environment that a write uses. It reads all files again.
    fn summary_of(&self, name: &str) -> Result<Option<EnvironmentSummary>, CoreError> {
        let entries = self.environment_entries()?;
        let entry = entries.into_iter().find(|entry| entry.name == name);
        Ok(entry.and_then(|entry| match entry.state {
            EnvironmentState::Read(summary) => Some(summary),
            EnvironmentState::Damaged => None,
        }))
    }

    /// The other environments that use the same secret entries as `name`. The key is the name of
    /// the variable.
    pub fn shared_secrets(&self, name: &str) -> Result<BTreeMap<String, Vec<String>>, CoreError> {
        let environments = self.read_environments()?;
        let file = |environment: &Environment| place(self.root(), selected_file(environment));
        let own = environments
            .iter()
            .find(|(other, _)| other == name)
            .and_then(|(_, read)| read.as_ref().map(file));
        let mut shared: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (other, read) in &environments {
            let Some(environment) = read.as_ref().filter(|e| Some(file(e)) == own) else {
                continue;
            };
            if other == name {
                continue;
            }
            for variable in environment.variables.iter().filter(|v| v.secret) {
                let users = shared.entry(variable.name.clone()).or_default();
                if !users.contains(other) {
                    users.push(other.clone());
                }
            }
        }
        Ok(shared)
    }

    /// Opens an environment for an edit. A link to a file outside the collection gives
    /// `OutsideCollection`.
    pub fn open_environment(&self, name: &str) -> Result<EnvironmentDocument, CoreError> {
        let file = self.environment_file(name)?;
        let path = PathAccess::default().check(self.root(), &file)?;
        EnvironmentDocument::load(name, path)
    }

    /// Creates the environment file and its own secret file. It never replaces a file. A secret
    /// file that exists already stays as it is.
    pub fn create_environment(&self, name: &str) -> Result<CreatedEnvironment, CoreError> {
        let name = environment_name(name)?;
        let directory = self.root().join(ENVIRONMENT_DIR);
        let new_directory = !exists(&directory);
        if new_directory {
            fs::create_dir(&directory).map_err(|error| CoreError::io(&directory, &error))?;
        }
        let created = self.create_files(&name);
        if created.is_err() && new_directory {
            // The directory is empty, so it can go. A failure to remove it is not reported.
            let _ = fs::remove_dir(&directory);
        }
        created
    }

    fn create_files(&self, name: &str) -> Result<CreatedEnvironment, CoreError> {
        let directory = self.environment_directory()?;
        let file = format!("{name}.yml");
        if name_in_use(&directory, &file, None)? {
            return Err(CoreError::NameInUse {
                name: name.to_owned(),
            });
        }
        let secret_file = format!(".env.{name}");
        let tree = Node::Mapping(vec![
            ("name".to_owned(), Node::string(name)),
            ("dotEnvFilePath".to_owned(), Node::string(&*secret_file)),
        ]);
        let target = directory.join(file);
        let text = emit(&tree, FileKind::Environment);
        parse(&text, &target)?;
        let secret_path = self.root().join(&secret_file);
        let secret_file_existed = exists(&secret_path);
        if !secret_file_existed {
            write::prepare_private(&secret_path, b"")?.commit(Fingerprint::Absent, NOT_YAML)?;
        }
        let written = write::prepare(&target, text.as_bytes())
            .and_then(|new| new.commit(Fingerprint::Absent, WriteOptions::default()));
        if let Err(error) = written {
            if !secret_file_existed {
                let _ = fs::remove_file(&secret_path);
            }
            return Err(error);
        }
        Ok(CreatedEnvironment {
            name: name.to_owned(),
            secret_file: secret_file.into(),
            secret_file_existed,
        })
    }

    /// The real path of a secret file. The access rules of the loader apply. The file can be
    /// missing, but its directory must exist.
    fn secret_path(&self, file: &Path) -> Result<PathBuf, CoreError> {
        if exists(&self.root().join(file)) {
            return self.access().check(self.root(), file);
        }
        let missing = || CoreError::NotFound {
            path: file.to_path_buf(),
        };
        let parent = file.parent().ok_or_else(missing)?;
        let name = file.file_name().ok_or_else(missing)?;
        Ok(self.access().check(self.root(), parent)?.join(name))
    }

    /// Writes the new secret values to the secret file first, and the environment file second.
    /// Each secret value in the environment file moves to the secret file.
    ///
    /// A step that needs a permission returns an error before the first write. The caller asks the
    /// user, adds the permission to `options`, and calls the function again.
    pub fn save_environment(
        &self,
        document: &mut EnvironmentDocument,
        changes: &[SecretChange],
        options: EnvironmentWriteOptions,
    ) -> Result<WriteOutcome, CoreError> {
        validate(document, changes)?;
        let directory = self.environment_directory()?;
        let file = directory.join(format!("{}.yml", document.name()));
        let target = if exists(&file) {
            PathAccess::default().check(self.root(), &file)?
        } else {
            file
        };
        let tree = document.without_literals();
        let prepared = if document.differs(&tree) {
            let prepared = document.prepare(&tree, &target)?;
            prepared.check(document.fingerprint(), options.file)?;
            Some(prepared)
        } else {
            None
        };

        let literal = |v: &EnvironmentVariable| v.secret && (v.value.is_some() || v.has_variants);
        let has_literal = document.variables().iter().any(literal);
        let secret = if changes.is_empty() && !has_literal {
            None
        } else {
            self.prepare_secrets(document, changes, options)?
        };
        let changed = prepared.is_some() || secret.is_some();
        if let Some((prepared, fingerprint)) = secret {
            prepared.commit(fingerprint, NOT_YAML)?;
        }
        if let Some(prepared) = prepared {
            let fingerprint = prepared.persist(document.fingerprint(), options.file)?;
            document.written(tree, fingerprint);
        }
        Ok(if changed {
            WriteOutcome::Written
        } else {
            WriteOutcome::Unchanged
        })
    }

    /// The new secret file with its old content, or `None` without a change. It does the Git
    /// check.
    fn prepare_secrets(
        &self,
        document: &EnvironmentDocument,
        changes: &[SecretChange],
        options: EnvironmentWriteOptions,
    ) -> Result<Option<(write::PreparedWrite, Fingerprint)>, CoreError> {
        let environment = document.environment()?;
        let path = self.secret_path(selected_file(&environment))?;
        // The file can have new entries of a different program, so this read is as late as possible.
        let mut secrets = DotenvDocument::load(&path)?;
        let old = secrets.text().to_owned();
        apply_secrets(&mut secrets, document, changes)?;
        if secrets.text() == old {
            return Ok(None);
        }
        if secrets.text().len() as u64 > MAX_DOTENV_FILE_BYTES {
            return Err(CoreError::LimitExceeded {
                path: relative(self.root(), &path),
                limit: Limit::FileSize,
            });
        }
        self.permit_secrets(&path, options.add_to_gitignore)?;
        let prepared = write::prepare_private(&path, secrets.text().as_bytes())?;
        Ok(Some((prepared, secrets.fingerprint())))
    }

    /// The Git rules for a secret value (files.md). `path` is the real file.
    fn permit_secrets(&self, path: &Path, add_to_gitignore: bool) -> Result<(), CoreError> {
        let shown = || relative(self.root(), path);
        let inside = path.starts_with(self.root());
        let mut state = secret_file_state(path);
        if state == SecretFileState::NotIgnored && inside && add_to_gitignore {
            self.ignore(path)?;
            // A `.gitignore` file in a lower directory can cancel the new line.
            state = secret_file_state(path);
        }
        match state {
            SecretFileState::NoRepository | SecretFileState::Ignored => Ok(()),
            SecretFileState::Tracked => Err(CoreError::SecretFileTracked { path: shown() }),
            SecretFileState::NotIgnored => Err(CoreError::SecretFileNotIgnored { path: shown() }),
            SecretFileState::Unknown => Err(CoreError::SecretFileUnchecked { path: shown() }),
        }
    }

    /// Adds the line for a file to `.gitignore` in the collection root (R6).
    fn ignore(&self, path: &Path) -> Result<(), CoreError> {
        let relative = relative(self.root(), path);
        let line = ignore_line(&relative).ok_or(CoreError::SecretFileNotIgnored {
            path: relative.clone(),
        })?;
        let mut target = self.root().join(IGNORE_FILE);
        if exists(&target) {
            target = PathAccess::default().check(self.root(), Path::new(IGNORE_FILE))?;
        }
        let old = write::read_limited(&target)?;
        let fingerprint = old.as_deref().map_or(Fingerprint::Absent, Fingerprint::of);
        let mut bytes = old.unwrap_or_default();
        let windows = bytes.windows(2).any(|pair| pair == b"\r\n");
        let end: &[u8] = if windows { b"\r\n" } else { b"\n" };
        let content = |line: &[u8]| line.strip_suffix(b"\r").unwrap_or(line).to_vec();
        if bytes
            .split(|byte| *byte == b'\n')
            .any(|old| content(old) == line.as_bytes())
        {
            return Ok(());
        }
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            bytes.extend_from_slice(end);
        }
        bytes.extend_from_slice(line.as_bytes());
        bytes.extend_from_slice(end);
        write::prepare(&target, &bytes)?
            .commit(fingerprint, NOT_YAML)
            .map(drop)
    }

    /// Creates the missing secret file of an environment. It never replaces a file. The result is
    /// its path, relative to the collection root if possible.
    pub fn create_secret_file(&self, name: &str) -> Result<PathBuf, CoreError> {
        let environment = self.open_environment(name)?.environment()?;
        let path = self.secret_path(selected_file(&environment))?;
        let shown = relative(self.root(), &path);
        if exists(&path) {
            return Err(CoreError::SecretFileInUse { path: shown });
        }
        write::prepare_private(&path, b"")?.commit(Fingerprint::Absent, NOT_YAML)?;
        Ok(shown)
    }

    /// Renames an environment and its own secret file (the table "Rename" in files.md). A damaged
    /// file gets only a new file name. An error keeps the old files.
    pub fn rename_environment(
        &self,
        from: &str,
        to: &str,
        options: EnvironmentWriteOptions,
    ) -> Result<(), CoreError> {
        let to = environment_name(to)?;
        let source = self.environment_file(from)?;
        if from == to {
            return Ok(());
        }
        // The content of a file outside the collection must not go into the collection.
        let real = PathAccess::default().check(self.root(), &source)?;
        let directory = self.environment_directory()?;
        let (old_file, new_file) = (format!("{from}.yml"), format!("{to}.yml"));
        if name_in_use(&directory, &new_file, Some(&old_file))? {
            return Err(CoreError::NameInUse { name: to });
        }
        let target = directory.join(new_file);
        let move_to = |from: &Path, to: &Path| {
            fs::rename(from, to).map_err(|error| CoreError::io(from, &error))
        };
        let document = match EnvironmentDocument::load(from, real) {
            Ok(document) => document,
            Err(
                CoreError::YamlSyntax { .. }
                | CoreError::InvalidField { .. }
                | CoreError::LimitExceeded { .. },
            ) => return move_to(&source, &target),
            Err(error) => return Err(error),
        };
        if let Some(name) = literal_secret(&document) {
            return Err(CoreError::LiteralSecret { name });
        }
        let old_bytes = write::read_limited(document.path())?.unwrap_or_default();
        if Fingerprint::of(&old_bytes) != document.fingerprint() {
            return Err(CoreError::WriteConflict { path: source });
        }
        let comments = parse(
            &write::to_text(old_bytes.clone(), document.path())?,
            document.path(),
        )?
        .comment_count;
        if comments > 0 && !options.file.allow_comment_loss {
            return Err(CoreError::CommentLoss {
                path: source,
                count: comments,
            });
        }

        let mut tree = document.tree().clone();
        set_key(&mut tree, "name", Node::string(&*to));
        let secret = self.secret_rename(from, &to)?;
        if let SecretRename::Missing { file } | SecretRename::Move { file, .. } = &secret {
            set_key(&mut tree, "dotEnvFilePath", Node::string(&**file));
        }
        let text = emit(&tree, FileKind::Environment);
        Environment::from_node(&parse(&text, &target)?.node, &target)?;
        let secret = match secret {
            SecretRename::Move { old, file } => {
                let new = self.root().join(file);
                self.check_renamed_secrets(&old, &new, options)?;
                Some((old, new))
            }
            _ => None,
        };

        if from.eq_ignore_ascii_case(&to) {
            // Both names are the same file on some systems, so each file moves directly.
            if let Some((old, new)) = &secret {
                move_to(old, new)?;
            }
            let renamed = move_to(&source, &target).and_then(|()| {
                write::replace(&target, text.as_bytes()).inspect_err(|_| {
                    let _ = fs::rename(&target, &source);
                })
            });
            if let (Err(_), Some((old, new))) = (&renamed, &secret) {
                let _ = fs::rename(new, old);
            }
            return renamed;
        }

        let copy = secret.as_ref().map(|(old, new)| copy_secrets(old, new));
        copy.transpose()?;
        let undo = || {
            if let Some((old, new)) = &secret
                && exists(old)
            {
                let _ = fs::remove_file(new);
            }
        };
        let written = write::prepare(&target, text.as_bytes())
            .and_then(|new| new.commit(Fingerprint::Absent, NOT_YAML));
        if let Err(error) = written {
            undo();
            return Err(error);
        }
        let link = is_link(&source);
        if let Err(error) = remove_file(&source) {
            let _ = fs::remove_file(&target);
            undo();
            return Err(error);
        }
        if let Some((old, _)) = &secret
            && let Err(error) = remove_file(old)
        {
            // Each old file comes back, so the environment is complete with its old name.
            if !link && write::replace(&source, &old_bytes).is_ok() {
                let _ = fs::remove_file(&target);
                undo();
            }
            return Err(error);
        }
        Ok(())
    }

    /// What a rename does with the secret file.
    fn secret_rename(&self, from: &str, to: &str) -> Result<SecretRename, CoreError> {
        let Some(summary) = self.summary_of(from)?.filter(|s| s.own_secret_file) else {
            return Ok(SecretRename::Keep);
        };
        let (old_file, file) = (format!(".env.{from}"), format!(".env.{to}"));
        let old = self.root().join(&old_file);
        let missing = !exists(&old);
        if !missing && summary.secret_file_shared {
            return Ok(SecretRename::Keep);
        }
        // The old values of a different environment must not come back with the new name.
        if name_in_use(self.root(), &file, Some(&old_file))? {
            return Err(CoreError::SecretFileInUse { path: file.into() });
        }
        Ok(if missing {
            SecretRename::Missing { file }
        } else {
            SecretRename::Move { old, file }
        })
    }

    /// The Git rules for the new name of a secret file with a value (SC-010).
    fn check_renamed_secrets(
        &self,
        old: &Path,
        new: &Path,
        options: EnvironmentWriteOptions,
    ) -> Result<(), CoreError> {
        // A link contains no value, and the real file keeps its name.
        if is_link(old) {
            return Ok(());
        }
        // A damaged secret file can contain a value.
        let has_value = match DotenvDocument::load(old) {
            Ok(secrets) => secrets.has_value(),
            Err(CoreError::DotenvSyntax { .. } | CoreError::LimitExceeded { .. }) => true,
            Err(error) => return Err(error),
        };
        if has_value {
            self.permit_secrets(new, options.add_to_gitignore)?;
        }
        Ok(())
    }

    /// Deletes an environment. `with_secret_file` also deletes its own secret file, if no other
    /// environment uses it. The target of a link stays.
    pub fn delete_environment(&self, name: &str, with_secret_file: bool) -> Result<(), CoreError> {
        let file = self.environment_file(name)?;
        let secret = if with_secret_file {
            let path = PathBuf::from(format!(".env.{name}"));
            let summary = self.summary_of(name)?;
            if !summary.is_some_and(|s| s.own_secret_file && !s.secret_file_shared) {
                return Err(CoreError::SecretFileInUse { path });
            }
            Some(self.root().join(path)).filter(|path| exists(path))
        } else {
            None
        };
        remove_file(&file)?;
        secret.map_or(Ok(()), |path| remove_file(&path))
    }
}

/// The change of the secret file during a rename.
enum SecretRename {
    /// The file is not an own file, or a different environment uses it.
    Keep,
    /// The own file does not exist. Only `dotEnvFilePath` changes.
    Missing { file: String },
    /// The own file gets the new name.
    Move { old: PathBuf, file: String },
}

/// Copies an own secret file to its new name. A link moves, so its target stays.
fn copy_secrets(old: &Path, new: &Path) -> Result<(), CoreError> {
    if is_link(old) {
        return copy_link(old, new).map_err(|error| CoreError::io(new, &error));
    }
    let io_error = |error: io::Error| CoreError::io(old, &error);
    let bytes = fs::read(old).map_err(io_error)?;
    let prepared = write::prepare_private(new, &bytes)?;
    prepared.copy_permissions(old)?;
    prepared.persist(Fingerprint::Absent, NOT_YAML).map(drop)
}

#[cfg(unix)]
fn copy_link(old: &Path, new: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(old)?, new)
}

#[cfg(windows)]
fn copy_link(old: &Path, new: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(fs::read_link(old)?, new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_valid_only_without_a_change() {
        for name in [
            "dev",
            "environments",
            "folder",
            "opencollection",
            "a b",
            "é",
            ".x",
        ] {
            assert_eq!(environment_name(name).unwrap(), name);
        }
        for name in [
            "", " ", "a/b", "a\\b", "a\nb", "a:b", "a*", "a?", "a\"", "<a", "a>", "a|b", "a.",
            "a ", " a", ".", "..", "CON", "nul.txt", "lpt1",
        ] {
            let error = environment_name(name).unwrap_err();
            assert_eq!(error.key(), "error.file.invalid_name", "{name:?}");
        }
    }

    #[test]
    fn an_ignore_line_escapes_the_special_characters() {
        let line = |path: &str| ignore_line(Path::new(path)).unwrap();
        assert_eq!(line(".env.dev"), "/.env.dev");
        assert_eq!(line("sub/.env"), "/sub/.env");
        assert_eq!(line(".env.[x]*?"), "/.env.\\[x\\]\\*\\?");
        assert_eq!(line(".env.a b"), "/.env.a b");
        assert_eq!(line("a  "), "/a\\ \\ ");
        assert_eq!(ignore_line(Path::new("a\nb")), None);
    }

    #[test]
    fn a_secret_change_hides_its_value() {
        let change = SecretChange {
            name: "token".into(),
            value: "hunter2".into(),
            replace: true,
        };
        assert!(!format!("{change:?}").contains("hunter2"));
    }
}
