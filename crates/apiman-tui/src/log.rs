//! The log of the workspace: an entry in RAM for the log viewer, and a file (user-files.md,
//! R14, FR-046, FR-090, FR-091).

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use apiman_core::redact::Redactor;
use apiman_engine::report::Message;

use crate::paths::{UserDirs, create_private_dir};
use crate::text;

/// The file of the current log.
pub const FILE_NAME: &str = "apiman.log";
/// The file of the previous log, after a rename.
pub const ROTATED_NAME: &str = "apiman.log.1";
/// The largest size of one log file.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// The number of entries that the log viewer shows.
pub const MAX_ENTRIES: usize = 1000;

/// The level of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Info,
}

impl Level {
    /// The text of the file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warning => "WARNING",
            Self::Info => "INFO",
        }
    }
}

/// The events of the workspace, with their level and their value names (user-files.md).
pub const EVENTS: &[(&str, Level, &[&str])] = &[
    ("workspace_started", Level::Info, &["version"]),
    ("workspace_stopped", Level::Info, &["reason"]),
    ("start_warning", Level::Warning, &["error"]),
    ("collection_scanned", Level::Info, &["items", "duration_ms"]),
    ("file_failed", Level::Error, &["operation", "path", "error"]),
    (
        "run_finished",
        Level::Info,
        &["status", "steps", "duration_ms"],
    ),
    ("step_failed", Level::Warning, &["request", "error"]),
    ("editor_failed", Level::Warning, &["error"]),
    ("clipboard_failed", Level::Warning, &["error", "detail"]),
    ("terminal_failed", Level::Warning, &["error", "detail"]),
    ("git_finished", Level::Info, &["action", "duration_ms"]),
    ("git_failed", Level::Error, &["action", "error"]),
    ("token_finished", Level::Info, &["action"]),
    ("token_failed", Level::Warning, &["action", "error"]),
];

/// One entry of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    /// Seconds since the Unix epoch.
    pub time: u64,
    pub level: Level,
    pub event: &'static str,
    /// The values, redacted and sanitized.
    pub values: Vec<(&'static str, String)>,
}

impl LogEntry {
    /// The line of the file, without the line end.
    pub fn line(&self) -> String {
        let mut line = format!(
            "{} {} {}",
            format_utc(self.time),
            self.level.as_str(),
            self.event
        );
        for (name, value) in &self.values {
            line.push(' ');
            line.push_str(name);
            line.push('=');
            line.push_str(&encode_value(value));
        }
        line
    }
}

/// Keeps the entries of the workspace in RAM, and writes them to the log file.
#[derive(Debug)]
pub struct Logger {
    /// The directory of the files. `None` keeps the entries in RAM only.
    directory: Option<PathBuf>,
    entries: VecDeque<LogEntry>,
    /// False after a failed write. The file log then stops.
    file_open: bool,
}

impl Logger {
    /// A logger for the log directory of the user. Without a directory, no file is written.
    pub fn new(dirs: &UserDirs) -> Self {
        Self {
            file_open: dirs.logs.is_some(),
            directory: dirs.logs.clone(),
            entries: VecDeque::with_capacity(MAX_ENTRIES),
        }
    }

    /// The entries in RAM, the oldest first.
    pub fn entries(&self) -> impl ExactSizeIterator<Item = &LogEntry> {
        self.entries.iter()
    }

    /// Records one event. An event that is not in `EVENTS` is ignored. The values are masked
    /// and sanitized before storage. A failed write stops the file log, and the message of that
    /// failure is returned once.
    pub fn record(
        &mut self,
        event: &str,
        values: &[(&str, String)],
        redactor: &Redactor,
    ) -> Option<Message> {
        self.record_at(now_seconds(), event, values, redactor)
    }

    fn record_at(
        &mut self,
        time: u64,
        event: &str,
        values: &[(&str, String)],
        redactor: &Redactor,
    ) -> Option<Message> {
        let (name, level, names) = EVENTS.iter().find(|(name, _, _)| *name == event)?;
        let values: Vec<(&'static str, String)> = names
            .iter()
            .filter_map(|expected| {
                values
                    .iter()
                    .find(|(given, _)| given == expected)
                    .map(|(_, value)| (*expected, text::line(redactor, value, usize::MAX)))
            })
            .collect();
        let entry = LogEntry {
            time,
            level: *level,
            event: name,
            values,
        };
        let warning = self.write(&entry);
        if self.entries.len() == MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
        warning
    }

    /// Appends one line to the file, after the rotation of a full file. Returns a warning when
    /// the file log stops.
    fn write(&mut self, entry: &LogEntry) -> Option<Message> {
        if !self.file_open {
            return None;
        }
        let directory = self.directory.as_deref()?;
        let line = format!("{}\n", entry.line());
        match append(directory, line.as_bytes()) {
            Ok(()) => None,
            Err(_) => {
                self.file_open = false;
                Some(Message::new("tui.error.log_stopped", Vec::new()))
            }
        }
    }
}

/// Appends bytes to the current file. A file that would pass 1 MiB is renamed first.
fn append(directory: &Path, bytes: &[u8]) -> std::io::Result<()> {
    create_private_dir(directory)?;
    let path = directory.join(FILE_NAME);
    let size = fs::metadata(&path).map_or(0, |metadata| metadata.len());
    if size > 0 && size + bytes.len() as u64 > MAX_FILE_BYTES {
        let rotated = directory.join(ROTATED_NAME);
        // Windows does not replace a file by rename, so the old file goes first.
        let _ = fs::remove_file(&rotated);
        fs::rename(&path, &rotated)?;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    file.write_all(bytes)
}

/// The seconds since the Unix epoch.
fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// The UTC time in the form `2026-12-30T10:00:00Z`.
pub fn format_utc(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    // The civil date of a day count, by Howard Hinnant's algorithm.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Writes a value so that the line keeps one value per name. A space or an equal sign
/// is written as a percent sign and two hexadecimal digits.
fn encode_value(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            ' ' => result.push_str("%20"),
            '=' => result.push_str("%3D"),
            character => result.push(character),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redactor() -> Redactor {
        Redactor::new(
            std::iter::empty::<&str>(),
            ["hunter22"],
            std::iter::empty::<&str>(),
        )
    }

    #[test]
    fn the_utc_time_has_the_form_of_the_file() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        // 2024-02-29 is a leap day.
        assert_eq!(format_utc(1_709_210_096), "2024-02-29T12:34:56Z");
    }

    #[test]
    fn a_line_has_the_time_level_event_and_values() {
        let mut logger = Logger::new(&UserDirs::default());
        logger.record_at(
            1_798_624_800,
            "run_finished",
            &[
                ("status", "passed".into()),
                ("steps", "12".into()),
                ("duration_ms", "840".into()),
            ],
            &redactor(),
        );
        assert_eq!(
            logger.entries().next().unwrap().line(),
            "2026-12-30T10:00:00Z INFO run_finished status=passed steps=12 duration_ms=840"
        );
    }

    #[test]
    fn unknown_events_are_not_recorded() {
        let mut logger = Logger::new(&UserDirs::default());
        logger.record_at(0, "made_up", &[], &redactor());
        assert_eq!(logger.entries().len(), 0);
    }

    #[test]
    fn values_are_masked_and_sanitized_before_storage() {
        let mut logger = Logger::new(&UserDirs::default());
        logger.record_at(
            0,
            "step_failed",
            &[
                ("request", "login\u{1b}[0m".into()),
                ("error", "token hunter22".into()),
            ],
            &redactor(),
        );
        let line = logger.entries().next().unwrap().line();
        assert_eq!(
            line,
            "1970-01-01T00:00:00Z WARNING step_failed request=login\\u{1b}[0m error=token%20[REDACTED]"
        );
    }

    #[test]
    fn only_the_newest_entries_stay_in_ram() {
        let mut logger = Logger::new(&UserDirs::default());
        for index in 0..(MAX_ENTRIES + 5) {
            logger.record_at(
                index as u64,
                "workspace_started",
                &[("version", "1".into())],
                &redactor(),
            );
        }
        assert_eq!(logger.entries().len(), MAX_ENTRIES);
        assert_eq!(logger.entries().next().unwrap().time, 5);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_has_the_mode_0600() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::tempdir().unwrap();
        let dirs = UserDirs {
            logs: Some(base.path().join("logs")),
            ..UserDirs::default()
        };
        let mut logger = Logger::new(&dirs);
        assert!(
            logger
                .record_at(
                    0,
                    "workspace_started",
                    &[("version", "1".into())],
                    &redactor()
                )
                .is_none()
        );
        let mode = fs::metadata(base.path().join("logs").join(FILE_NAME))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_full_file_is_renamed_before_the_next_line() {
        let base = tempfile::tempdir().unwrap();
        let logs = base.path().join("logs");
        fs::create_dir_all(&logs).unwrap();
        let full = vec![b'x'; MAX_FILE_BYTES as usize];
        fs::write(logs.join(FILE_NAME), &full).unwrap();
        let dirs = UserDirs {
            logs: Some(logs.clone()),
            ..UserDirs::default()
        };
        let mut logger = Logger::new(&dirs);
        logger.record_at(
            0,
            "workspace_started",
            &[("version", "1".into())],
            &redactor(),
        );
        assert_eq!(
            fs::metadata(logs.join(ROTATED_NAME)).unwrap().len(),
            MAX_FILE_BYTES
        );
        let current = fs::read_to_string(logs.join(FILE_NAME)).unwrap();
        assert!(current.starts_with("1970-01-01T00:00:00Z INFO workspace_started version=1"));
    }

    #[test]
    fn a_failed_write_stops_the_file_log_with_one_warning() {
        let base = tempfile::tempdir().unwrap();
        // A file where the directory should be makes every write fail.
        let blocked = base.path().join("logs");
        fs::write(&blocked, "not a directory").unwrap();
        let dirs = UserDirs {
            logs: Some(blocked),
            ..UserDirs::default()
        };
        let mut logger = Logger::new(&dirs);
        let first = logger.record_at(
            0,
            "workspace_started",
            &[("version", "1".into())],
            &redactor(),
        );
        assert_eq!(first.unwrap().key, "tui.error.log_stopped");
        let second = logger.record_at(
            0,
            "workspace_started",
            &[("version", "1".into())],
            &redactor(),
        );
        assert!(second.is_none());
        // The entries stay in RAM for the log viewer.
        assert_eq!(logger.entries().len(), 2);
    }
}
