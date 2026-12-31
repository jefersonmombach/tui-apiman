//! Flag table and the command line parser.
//!
//! The parser never prints a `lexopt` error. It can contain a flag value, and a value can be a
//! secret (FR-092). Each error names only the flag, and never the value.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::PathBuf;

use apiman_core::request::CallerCertificate;
use lexopt::prelude::*;

/// The commands that accept a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Every command, and the workspace without a command.
    Everywhere,
    /// The `run` command only.
    Run,
    /// The `run` command and the workspace without a command (FR-053).
    RunAndWorkspace,
    /// The workspace only.
    Workspace,
}

/// One flag of the command line.
pub struct FlagSpec {
    pub long: &'static str,
    pub short: Option<char>,
    /// The key of the value name in the catalog. `None` for a flag without a value.
    pub value: Option<&'static str>,
    /// The key of the help text in the catalog.
    pub help: &'static str,
    /// The commands that accept the flag.
    pub scope: Scope,
}

/// Every flag of the command line. The parser, the help, and the key test use this table.
pub const FLAGS: &[FlagSpec] = &[
    FlagSpec {
        long: "help",
        short: Some('h'),
        value: None,
        help: "cli.help.flag.help",
        scope: Scope::Everywhere,
    },
    FlagSpec {
        long: "version",
        short: Some('V'),
        value: None,
        help: "cli.help.flag.version",
        scope: Scope::Everywhere,
    },
    FlagSpec {
        long: "locale",
        short: None,
        value: Some("cli.help.value.code"),
        help: "cli.help.flag.locale",
        scope: Scope::Everywhere,
    },
    FlagSpec {
        long: "no-color",
        short: None,
        value: None,
        help: "cli.help.flag.no_color",
        scope: Scope::Everywhere,
    },
    FlagSpec {
        long: "quiet",
        short: None,
        value: None,
        help: "cli.help.flag.quiet",
        scope: Scope::Everywhere,
    },
    FlagSpec {
        long: "env",
        short: None,
        value: Some("cli.help.value.name_or_path"),
        help: "cli.help.flag.env",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "var",
        short: None,
        value: Some("cli.help.value.pair"),
        help: "cli.help.flag.var",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "env-file",
        short: None,
        value: Some("cli.help.value.path"),
        help: "cli.help.flag.env_file",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "allow-env",
        short: None,
        value: Some("cli.help.value.name"),
        help: "cli.help.flag.allow_env",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "stop-on-failure",
        short: None,
        value: None,
        help: "cli.help.flag.stop_on_failure",
        scope: Scope::Run,
    },
    FlagSpec {
        long: "timeout",
        short: None,
        value: Some("cli.help.value.ms"),
        help: "cli.help.flag.timeout",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "max-redirects",
        short: None,
        value: Some("cli.help.value.count"),
        help: "cli.help.flag.max_redirects",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "max-ram-bytes",
        short: None,
        value: Some("cli.help.value.bytes"),
        help: "cli.help.flag.max_ram_bytes",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "cacert",
        short: None,
        value: Some("cli.help.value.path"),
        help: "cli.help.flag.cacert",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "ignore-default-trust-store",
        short: None,
        value: None,
        help: "cli.help.flag.ignore_default_trust_store",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "client-cert",
        short: None,
        value: Some("cli.help.value.path"),
        help: "cli.help.flag.client_cert",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "client-key",
        short: None,
        value: Some("cli.help.value.path"),
        help: "cli.help.flag.client_key",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "no-proxy",
        short: None,
        value: None,
        help: "cli.help.flag.no_proxy",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "insecure",
        short: None,
        value: None,
        help: "cli.help.flag.insecure",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "disable-cookies",
        short: None,
        value: None,
        help: "cli.help.flag.disable_cookies",
        scope: Scope::RunAndWorkspace,
    },
    FlagSpec {
        long: "reporter",
        short: None,
        value: Some("cli.help.value.format"),
        help: "cli.help.flag.reporter",
        scope: Scope::Run,
    },
    FlagSpec {
        long: "reporter-skip-all-headers",
        short: None,
        value: None,
        help: "cli.help.flag.reporter_skip_all_headers",
        scope: Scope::Run,
    },
    FlagSpec {
        long: "output",
        short: None,
        value: Some("cli.help.value.path"),
        help: "cli.help.flag.output",
        scope: Scope::Run,
    },
    FlagSpec {
        long: "collection",
        short: None,
        value: Some("cli.help.value.path"),
        help: "cli.help.flag.collection",
        scope: Scope::Workspace,
    },
];

/// Finds a flag by its long name.
fn by_long(name: &str) -> Option<&'static FlagSpec> {
    FLAGS.iter().find(|flag| flag.long == name)
}

/// A usage error. It holds a catalog key and the flag name. It never holds a flag value.
#[derive(Debug, PartialEq, Eq)]
pub struct UsageError {
    pub key: &'static str,
    pub args: Vec<(&'static str, String)>,
}

impl UsageError {
    fn new(key: &'static str) -> Self {
        Self {
            key,
            args: Vec::new(),
        }
    }

    fn flag(key: &'static str, flag: &str) -> Self {
        Self {
            key,
            args: vec![("flag", format!("--{flag}"))],
        }
    }
}

/// The topic of a help text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTopic {
    Main,
    Run,
}

/// The report format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reporter {
    #[default]
    Text,
    Json,
    Junit,
}

/// The value of `--env`. A value with a separator or the `.yml` suffix is a path.
#[derive(Clone, PartialEq, Eq)]
pub enum EnvironmentSource {
    Name(String),
    Path(PathBuf),
}

impl fmt::Debug for EnvironmentSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(_) => f.write_str("Name(..)"),
            Self::Path(path) => f.debug_tuple("Path").field(path).finish(),
        }
    }
}

/// The flags that the `run` command and the workspace share (FR-053). Both commands convert
/// them the same way.
#[derive(Clone, PartialEq, Eq)]
pub struct SharedArgs {
    pub environment: Option<EnvironmentSource>,
    pub variables: BTreeMap<String, String>,
    pub permitted_variables: Vec<String>,
    pub dotenv_file: Option<PathBuf>,
    pub ca_path: Option<PathBuf>,
    pub ignore_default_trust_store: bool,
    pub client_certificate: Option<CallerCertificate>,
    pub no_proxy: bool,
    pub insecure: bool,
    pub disable_cookies: bool,
    pub timeout_ms: Option<u64>,
    pub max_redirects: Option<u32>,
    pub max_ram_bytes: Option<u64>,
}

impl fmt::Debug for SharedArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Variable values and secret paths stay out of the output.
        f.debug_struct("SharedArgs")
            .field("environment", &self.environment)
            .field("variables", &self.variables.keys())
            .field("permitted_variables", &self.permitted_variables)
            .field("dotenv_file", &self.dotenv_file)
            .field("ca_path", &self.ca_path)
            .field(
                "ignore_default_trust_store",
                &self.ignore_default_trust_store,
            )
            .field("client_certificate", &self.client_certificate.is_some())
            .field("no_proxy", &self.no_proxy)
            .field("insecure", &self.insecure)
            .field("disable_cookies", &self.disable_cookies)
            .field("timeout_ms", &self.timeout_ms)
            .field("max_redirects", &self.max_redirects)
            .field("max_ram_bytes", &self.max_ram_bytes)
            .finish()
    }
}

/// The arguments of `apiman run`.
#[derive(Clone, PartialEq, Eq)]
pub struct RunCommand {
    pub target: PathBuf,
    pub shared: SharedArgs,
    pub stop_on_failure: bool,
    pub reporter: Reporter,
    pub skip_all_headers: bool,
    pub output: Option<PathBuf>,
}

impl fmt::Debug for RunCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunCommand")
            .field("target", &self.target)
            .field("shared", &self.shared)
            .field("stop_on_failure", &self.stop_on_failure)
            .field("reporter", &self.reporter)
            .field("skip_all_headers", &self.skip_all_headers)
            .field("output", &self.output)
            .finish()
    }
}

/// The arguments of the workspace: the flags of a command line without a command.
#[cfg(feature = "tui")]
#[derive(Clone, PartialEq, Eq)]
pub struct WorkspaceCommand {
    /// The collection that the user selected. `None` starts in the current directory.
    pub collection: Option<PathBuf>,
    pub shared: SharedArgs,
}

#[cfg(feature = "tui")]
impl fmt::Debug for WorkspaceCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceCommand")
            .field("collection", &self.collection)
            .field("shared", &self.shared)
            .finish()
    }
}

/// One parsed command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Help(HelpTopic),
    Version,
    Run(Box<RunCommand>),
    /// The workspace. Only an interactive build has it.
    #[cfg(feature = "tui")]
    Workspace(Box<WorkspaceCommand>),
}

/// The command and the flags that apply to every command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub command: Command,
    pub locale: Option<String>,
    pub no_color: bool,
    pub quiet: bool,
}

/// The locale of the first pass. It finds only `--locale` and ignores every other error.
pub fn find_locale(args: &[OsString]) -> Option<String> {
    let mut found = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let Some(text) = arg.to_str() else { continue };
        if text == "--" {
            break;
        }
        if let Some(rest) = text.strip_prefix("--") {
            let (name, inline) = match rest.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (rest, None),
            };
            let Some(spec) = by_long(name) else { continue };
            if spec.value.is_none() {
                continue;
            }
            let value = match inline {
                Some(value) => Some(value.to_owned()),
                None => iter
                    .next()
                    .and_then(|next| next.to_str().map(str::to_owned)),
            };
            if name == "locale" {
                found = value;
            }
        }
    }
    found
}

/// Parses the arguments without the program name.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Parsed, UsageError> {
    let mut parser = lexopt::Parser::from_args(args);
    let mut positional: Vec<OsString> = Vec::new();
    let mut switches = Switches::default();
    let mut locale = None;
    let mut run = RunBuilder::default();
    // The first flag of each scope that the command line uses.
    let mut run_only: Option<&'static str> = None;
    let mut workspace_only: Option<&'static str> = None;
    let mut shared: Option<&'static str> = None;

    loop {
        let arg = match parser.next() {
            Ok(Some(arg)) => arg,
            Ok(None) => break,
            Err(_) => return Err(UsageError::new("cli.usage.invalid_value")),
        };
        match arg {
            Value(value) => positional.push(value),
            Short(c) => {
                let spec = FLAGS
                    .iter()
                    .find(|flag| flag.short == Some(c))
                    .ok_or_else(|| UsageError::flag("cli.usage.unknown_flag", &format!("-{c}")))?;
                if spec.value.is_some() {
                    return Err(UsageError::flag("cli.usage.missing_value", spec.long));
                }
                switches.set(spec.long);
            }
            Long(name) => {
                let spec = by_long(name)
                    .ok_or_else(|| UsageError::flag("cli.usage.unknown_flag", name))?;
                note_scope(spec, &mut run_only, &mut workspace_only, &mut shared);
                if spec.value.is_none() {
                    if parser.optional_value().is_some() {
                        return Err(UsageError::flag("cli.usage.unexpected_value", spec.long));
                    }
                    switches.set(spec.long);
                    if spec.scope != Scope::Everywhere {
                        run.set(spec.long, OsString::new())?;
                    }
                    continue;
                }
                let value = match parser.value() {
                    Ok(value) => value,
                    Err(_) => return Err(UsageError::flag("cli.usage.missing_value", spec.long)),
                };
                match spec.long {
                    "locale" => locale = Some(text(spec.long, value)?),
                    _ => run.set(spec.long, value)?,
                }
            }
        }
    }

    let mut positional = positional.into_iter();
    let command = match positional.next() {
        None => {
            if let Some(flag) = run_only {
                return Err(UsageError::flag("cli.usage.unknown_flag", flag));
            }
            if let Some(flag) = workspace_only.or(shared)
                && !cfg!(feature = "tui")
            {
                return Err(UsageError::flag("cli.usage.unknown_flag", flag));
            }
            match switches.command(HelpTopic::Main) {
                Some(command) => command,
                None => workspace_command(&mut run, &workspace_only, &shared)?,
            }
        }
        Some(word) if word == "run" => {
            if let Some(flag) = workspace_only {
                return Err(UsageError::flag("cli.usage.unknown_flag", flag));
            }
            let target = positional.next();
            if positional.next().is_some() {
                return Err(UsageError::new("cli.usage.unexpected_argument"));
            }
            match (switches.command(HelpTopic::Run), target) {
                (Some(command), _) => command,
                (None, None) => return Err(UsageError::new("cli.usage.missing_target")),
                (None, Some(target)) => Command::Run(Box::new(run.finish_run(target)?)),
            }
        }
        Some(_) => {
            if let Some(flag) = run_only.or(workspace_only).or(shared) {
                return Err(UsageError::flag("cli.usage.unknown_flag", flag));
            }
            return Err(UsageError::new("cli.usage.unknown_command"));
        }
    };
    Ok(Parsed {
        command,
        locale,
        no_color: switches.no_color,
        quiet: switches.quiet,
    })
}

/// Records the first flag of each scope that is not everywhere.
fn note_scope(
    spec: &FlagSpec,
    run_only: &mut Option<&'static str>,
    workspace_only: &mut Option<&'static str>,
    shared: &mut Option<&'static str>,
) {
    let slot = match spec.scope {
        Scope::Everywhere => return,
        Scope::Run => run_only,
        Scope::Workspace => workspace_only,
        Scope::RunAndWorkspace => shared,
    };
    slot.get_or_insert(spec.long);
}

/// The command without a word. An interactive build opens the workspace. A headless build has
/// no workspace, so the flags are already rejected by the caller.
fn workspace_command(
    run: &mut RunBuilder,
    workspace_only: &Option<&'static str>,
    shared: &Option<&'static str>,
) -> Result<Command, UsageError> {
    let _ = (workspace_only, shared);
    #[cfg(feature = "tui")]
    {
        let collection = run.collection.take();
        let shared = run.finish_shared()?;
        Ok(Command::Workspace(Box::new(WorkspaceCommand {
            collection,
            shared,
        })))
    }
    #[cfg(not(feature = "tui"))]
    {
        let _ = run;
        Ok(Command::Help(HelpTopic::Main))
    }
}

/// The flags that need no value. Help wins over version.
#[derive(Default)]
struct Switches {
    help: bool,
    version: bool,
    no_color: bool,
    quiet: bool,
}

impl Switches {
    fn set(&mut self, long: &str) {
        match long {
            "help" => self.help = true,
            "version" => self.version = true,
            "no-color" => self.no_color = true,
            "quiet" => self.quiet = true,
            _ => {}
        }
    }

    /// The command that a help or version flag selects, if any.
    fn command(&self, topic: HelpTopic) -> Option<Command> {
        if self.help {
            Some(Command::Help(topic))
        } else if self.version {
            Some(Command::Version)
        } else {
            None
        }
    }
}

fn text(flag: &str, value: OsString) -> Result<String, UsageError> {
    value
        .into_string()
        .map_err(|_| UsageError::flag("cli.usage.invalid_value", flag))
}

/// Parses an unsigned number with a minimum. A value above the maximum of the type is the
/// maximum.
fn number(flag: &str, value: &OsStr, minimum: u64) -> Result<u64, UsageError> {
    let text = value
        .to_str()
        .filter(|text| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(|| UsageError::flag("cli.usage.invalid_number", flag))?;
    let number = text.parse::<u64>().unwrap_or(u64::MAX);
    if number < minimum {
        return Err(UsageError {
            key: "cli.usage.invalid_number",
            args: vec![
                ("flag", format!("--{flag}")),
                ("minimum", minimum.to_string()),
            ],
        });
    }
    Ok(number)
}

fn absolute(flag: &str, value: OsString) -> Result<PathBuf, UsageError> {
    std::path::absolute(PathBuf::from(value))
        .map_err(|_| UsageError::flag("cli.usage.invalid_value", flag))
}

/// Collects the run flags. The values of repeated flags replace earlier values.
#[derive(Default)]
struct RunBuilder {
    collection: Option<PathBuf>,
    environment: Option<EnvironmentSource>,
    variables: BTreeMap<String, String>,
    permitted_variables: Vec<String>,
    dotenv_file: Option<PathBuf>,
    ca_path: Option<PathBuf>,
    ignore_default_trust_store: bool,
    client_cert: Option<PathBuf>,
    client_key: Option<PathBuf>,
    no_proxy: bool,
    insecure: bool,
    disable_cookies: bool,
    timeout_ms: Option<u64>,
    max_redirects: Option<u32>,
    max_ram_bytes: Option<u64>,
    stop_on_failure: bool,
    reporter: Reporter,
    skip_all_headers: bool,
    output: Option<PathBuf>,
}

impl RunBuilder {
    fn set(&mut self, flag: &'static str, value: OsString) -> Result<(), UsageError> {
        match flag {
            "env" => {
                let text = text(flag, value)?;
                self.environment = Some(if text.contains(['/', '\\']) || text.ends_with(".yml") {
                    EnvironmentSource::Path(PathBuf::from(text))
                } else {
                    EnvironmentSource::Name(text)
                });
            }
            "var" => {
                let text = text(flag, value)?;
                let (name, value) = text
                    .split_once('=')
                    .filter(|(name, _)| !name.is_empty())
                    .ok_or_else(|| UsageError::flag("cli.usage.invalid_variable", flag))?;
                self.variables.insert(name.to_owned(), value.to_owned());
            }
            "env-file" => self.dotenv_file = Some(absolute(flag, value)?),
            "allow-env" => {
                let name = text(flag, value)?;
                let valid = !name.is_empty()
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte));
                if !valid {
                    return Err(UsageError::flag("cli.usage.invalid_name", flag));
                }
                if !self.permitted_variables.contains(&name) {
                    self.permitted_variables.push(name);
                }
            }
            "stop-on-failure" => self.stop_on_failure = true,
            "timeout" => self.timeout_ms = Some(number(flag, &value, 1)?),
            "max-redirects" => {
                self.max_redirects = Some(number(flag, &value, 0)?.min(u64::from(u32::MAX)) as u32);
            }
            "max-ram-bytes" => self.max_ram_bytes = Some(number(flag, &value, 0)?),
            "cacert" => self.ca_path = Some(absolute(flag, value)?),
            "ignore-default-trust-store" => self.ignore_default_trust_store = true,
            "client-cert" => self.client_cert = Some(absolute(flag, value)?),
            "client-key" => self.client_key = Some(absolute(flag, value)?),
            "no-proxy" => self.no_proxy = true,
            "insecure" => self.insecure = true,
            "disable-cookies" => self.disable_cookies = true,
            "reporter" => {
                self.reporter = match text(flag, value)?.as_str() {
                    "text" => Reporter::Text,
                    "json" => Reporter::Json,
                    "junit" => Reporter::Junit,
                    _ => return Err(UsageError::flag("cli.usage.invalid_reporter", flag)),
                };
            }
            "reporter-skip-all-headers" => self.skip_all_headers = true,
            "output" => self.output = Some(absolute(flag, value)?),
            "collection" => self.collection = Some(absolute(flag, value)?),
            _ => return Err(UsageError::flag("cli.usage.unknown_flag", flag)),
        }
        Ok(())
    }

    /// The checks and the conversion of the flags that both commands share.
    fn finish_shared(&mut self) -> Result<SharedArgs, UsageError> {
        let ignore_trust = self.ignore_default_trust_store;
        if ignore_trust && self.ca_path.is_none() {
            return Err(UsageError {
                key: "cli.usage.requires",
                args: vec![
                    ("flag", "--ignore-default-trust-store".into()),
                    ("required", "--cacert".into()),
                ],
            });
        }
        let client_certificate = match (self.client_cert.take(), self.client_key.take()) {
            (Some(certificate), Some(private_key)) => Some(CallerCertificate {
                certificate,
                private_key,
            }),
            (None, None) => None,
            (Some(_), None) => {
                return Err(UsageError {
                    key: "cli.usage.requires",
                    args: vec![
                        ("flag", "--client-cert".into()),
                        ("required", "--client-key".into()),
                    ],
                });
            }
            (None, Some(_)) => {
                return Err(UsageError {
                    key: "cli.usage.requires",
                    args: vec![
                        ("flag", "--client-key".into()),
                        ("required", "--client-cert".into()),
                    ],
                });
            }
        };
        Ok(SharedArgs {
            environment: self.environment.take(),
            variables: std::mem::take(&mut self.variables),
            permitted_variables: std::mem::take(&mut self.permitted_variables),
            dotenv_file: self.dotenv_file.take(),
            ca_path: self.ca_path.take(),
            ignore_default_trust_store: ignore_trust,
            client_certificate,
            no_proxy: self.no_proxy,
            insecure: self.insecure,
            disable_cookies: self.disable_cookies,
            timeout_ms: self.timeout_ms,
            max_redirects: self.max_redirects,
            max_ram_bytes: self.max_ram_bytes,
        })
    }

    fn finish_run(mut self, target: OsString) -> Result<RunCommand, UsageError> {
        let target = absolute("target", target)?;
        let shared = self.finish_shared()?;
        Ok(RunCommand {
            target,
            shared,
            stop_on_failure: self.stop_on_failure,
            reporter: self.reporter,
            skip_all_headers: self.skip_all_headers,
            output: self.output,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    fn run(words: &[&str]) -> RunCommand {
        match parse(args(words)).unwrap().command {
            Command::Run(run) => *run,
            other => panic!("not a run: {other:?}"),
        }
    }

    fn usage(words: &[&str]) -> UsageError {
        parse(args(words)).unwrap_err()
    }

    #[test]
    fn help_and_version_have_their_own_forms() {
        // An interactive build opens the workspace without a command. A headless build prints
        // the main help.
        #[cfg(feature = "tui")]
        let without_command = matches!(parse(args(&[])).unwrap().command, Command::Workspace(_));
        #[cfg(not(feature = "tui"))]
        let without_command = parse(args(&[])).unwrap().command == Command::Help(HelpTopic::Main);
        assert!(without_command);
        for words in [&["--help"][..], &["-h"]] {
            assert_eq!(
                parse(args(words)).unwrap().command,
                Command::Help(HelpTopic::Main)
            );
        }
        assert_eq!(
            parse(args(&["run", "--help"])).unwrap().command,
            Command::Help(HelpTopic::Run)
        );
        assert_eq!(parse(args(&["-V"])).unwrap().command, Command::Version);
    }

    #[test]
    fn equal_and_separate_values_are_the_same() {
        let a = run(&["run", "--timeout", "5", "t"]);
        let b = run(&["run", "--timeout=5", "t"]);
        assert_eq!(a.shared.timeout_ms, Some(5));
        assert_eq!(a, b);
    }

    #[test]
    fn the_last_value_of_a_flag_applies() {
        let parsed = run(&["run", "--reporter", "json", "--reporter=junit", "t"]);
        assert_eq!(parsed.reporter, Reporter::Junit);
    }

    #[test]
    fn global_flags_work_before_and_after_run() {
        let before = parse(args(&["--locale", "de", "--no-color", "run", "t"])).unwrap();
        let after = parse(args(&["run", "t", "--locale", "de", "--no-color"])).unwrap();
        assert_eq!(before.locale.as_deref(), Some("de"));
        assert!(before.no_color && after.no_color);
        assert_eq!(before.command, after.command);
    }

    #[test]
    fn double_dash_ends_the_flags() {
        let parsed = run(&["run", "--", "--odd-name"]);
        assert_eq!(parsed.target, std::path::absolute("--odd-name").unwrap());
    }

    #[test]
    fn environment_values_split_names_from_paths() {
        let name = run(&["run", "--env", "dev", "t"]);
        assert_eq!(
            name.shared.environment,
            Some(EnvironmentSource::Name("dev".into()))
        );
        let path = run(&["run", "--env", "envs/dev.yml", "t"]);
        assert!(matches!(
            path.shared.environment,
            Some(EnvironmentSource::Path(_))
        ));
    }

    #[test]
    fn variables_keep_the_last_value_and_hide_it_in_debug() {
        let parsed = run(&["run", "--var", "a=1", "--var", "a=s3cret", "t"]);
        assert_eq!(parsed.shared.variables["a"], "s3cret");
        assert!(!format!("{parsed:?}").contains("s3cret"));
    }

    #[test]
    fn numbers_have_minimums_and_saturate() {
        assert_eq!(
            run(&["run", "--timeout", "99999999999999999999999", "t"])
                .shared
                .timeout_ms,
            Some(u64::MAX)
        );
        assert_eq!(
            run(&["run", "--max-redirects", "0", "t"])
                .shared
                .max_redirects,
            Some(0)
        );
        let error = usage(&["run", "--timeout", "0", "t"]);
        assert_eq!(error.key, "cli.usage.invalid_number");
        assert_eq!(error.args[1], ("minimum", "1".to_owned()));
        assert_eq!(
            usage(&["run", "--timeout", "-3", "t"]).key,
            "cli.usage.invalid_number"
        );
    }

    #[test]
    fn pairs_need_both_certificate_flags_and_a_ca_file() {
        assert_eq!(
            usage(&["run", "--client-cert", "c.pem", "t"]).key,
            "cli.usage.requires"
        );
        assert_eq!(
            usage(&["run", "--ignore-default-trust-store", "t"]).key,
            "cli.usage.requires"
        );
        let both = run(&[
            "run",
            "--client-cert",
            "c.pem",
            "--client-key",
            "k.pem",
            "t",
        ]);
        assert!(both.shared.client_certificate.is_some());
    }

    #[test]
    fn usage_errors_never_hold_a_value() {
        let error = usage(&["run", "--var", "tokenvalue", "t"]);
        assert_eq!(error.key, "cli.usage.invalid_variable");
        assert!(!format!("{error:?}").contains("tokenvalue"));
        assert_eq!(
            usage(&["run", "--reporter", "xml", "t"]).key,
            "cli.usage.invalid_reporter"
        );
        assert_eq!(
            usage(&["run", "--allow-env", "a b", "t"]).key,
            "cli.usage.invalid_name"
        );
        assert!(parse(args(&["run", "--allow-env", "A_1.x-y", "t"])).is_ok());
    }

    #[test]
    fn structural_errors_have_their_keys() {
        assert_eq!(usage(&["frob"]).key, "cli.usage.unknown_command");
        assert_eq!(usage(&["run"]).key, "cli.usage.missing_target");
        assert_eq!(
            usage(&["run", "a", "b"]).key,
            "cli.usage.unexpected_argument"
        );
        assert_eq!(usage(&["run", "--nope", "t"]).key, "cli.usage.unknown_flag");
        assert_eq!(usage(&["run", "--env"]).key, "cli.usage.missing_value");
        assert_eq!(
            usage(&["run", "--no-proxy=yes", "t"]).key,
            "cli.usage.unexpected_value"
        );
        assert_eq!(
            usage(&["frob", "--env", "dev"]).key,
            "cli.usage.unknown_flag"
        );
    }

    #[test]
    fn a_run_flag_without_a_command_is_a_usage_error() {
        assert_eq!(usage(&["--stop-on-failure"]).key, "cli.usage.unknown_flag");
        assert_eq!(
            usage(&["--output", "out.txt"]).key,
            "cli.usage.unknown_flag"
        );
    }

    #[test]
    fn a_collection_flag_belongs_to_the_workspace_only() {
        assert_eq!(
            usage(&["run", "--collection", "c", "t"]).key,
            "cli.usage.unknown_flag"
        );
        assert_eq!(
            usage(&["frob", "--collection", "c"]).key,
            "cli.usage.unknown_flag"
        );
    }

    #[cfg(feature = "tui")]
    #[test]
    fn the_workspace_takes_the_shared_flags_and_the_last_collection() {
        let Command::Workspace(workspace) = parse(args(&[
            "--collection",
            "first",
            "--collection=second",
            "--env",
            "dev",
            "--timeout",
            "5",
        ]))
        .unwrap()
        .command
        else {
            panic!("not a workspace");
        };
        assert_eq!(
            workspace.collection,
            Some(std::path::absolute("second").unwrap())
        );
        assert_eq!(
            workspace.shared.environment,
            Some(EnvironmentSource::Name("dev".into()))
        );
        assert_eq!(workspace.shared.timeout_ms, Some(5));
    }

    #[cfg(not(feature = "tui"))]
    #[test]
    fn a_headless_build_rejects_the_workspace_flags_without_a_command() {
        assert_eq!(usage(&["--collection", "c"]).key, "cli.usage.unknown_flag");
        assert_eq!(usage(&["--env", "dev"]).key, "cli.usage.unknown_flag");
    }
}
