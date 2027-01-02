//! The responses of the last run (R7, FR-106 to FR-109).
//!
//! A run keeps one entry per step. The bodies are limited in total for a folder run or a collection
//! run. Above the total limit, the oldest body of a passed step goes first, then the oldest body of
//! another step. The result and the headers of every step stay. A run start deletes all entries.

use std::collections::BTreeSet;
use std::sync::Arc;

use apiman_core::redact::Redactor;
use apiman_core::response::{ResponseBody, ResponseBodyWriter};
use apiman_engine::report::{StepResult, StepStatus};

/// The body of one stored step.
pub enum BodyState {
    /// The bytes, in RAM or on disk. The viewer reads them on another thread, so they are shared.
    Kept(Arc<ResponseBody>),
    /// Removed to keep the total limit. The result stays, and the screen shows a notice.
    Removed,
    /// The step had no response.
    None,
}

impl BodyState {
    /// The bytes of a kept response.
    pub fn kept_len(&self) -> u64 {
        match self {
            Self::Kept(kept) => kept.len(),
            Self::Removed | Self::None => 0,
        }
    }

    fn in_ram(&self) -> u64 {
        match self {
            Self::Kept(kept) if !kept.is_on_disk() => kept.len(),
            _ => 0,
        }
    }
}

/// One stored step. The secrets are those of the session after this step.
pub struct StoredResult {
    /// The position of the step in the run.
    pub index: usize,
    /// Redacted and sanitized, as the engine reports it. A run in progress holds only the status
    /// here; `attach_results` puts the report in place when the run ends.
    pub result: StepResult,
    /// The real header names and values, for copy and reveal.
    pub headers: Vec<(String, String)>,
    pub body: BodyState,
    pub redactor: Arc<Redactor>,
}

/// The responses of one run.
pub struct ResponseStore {
    entries: Vec<StoredResult>,
    /// The positions of the steps that used a token.
    with_token: BTreeSet<usize>,
    ram_limit: u64,
    total_limit: Option<u64>,
}

impl std::fmt::Debug for ResponseStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The bodies and the headers are not shown.
        f.debug_struct("ResponseStore")
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl ResponseStore {
    /// `ram_limit` applies to all kept bodies together. `total_limit` is `None` for Send.
    pub fn new(ram_limit: u64, total_limit: Option<u64>) -> Self {
        Self {
            entries: Vec::new(),
            with_token: BTreeSet::new(),
            ram_limit,
            total_limit,
        }
    }

    /// The stored steps, in step order.
    pub fn entries(&self) -> &[StoredResult] {
        &self.entries
    }

    /// Remembers that the step at this position of the run used a token.
    pub fn mark_token(&mut self, index: usize) {
        self.with_token.insert(index);
    }

    /// True when the step used a token.
    pub fn used_token(&self, entry: &StoredResult) -> bool {
        self.with_token.contains(&entry.index)
    }

    /// The bytes that the next body may keep in RAM. The limit minus the bytes in RAM now.
    pub fn ram_left(&self) -> u64 {
        let used: u64 = self
            .entries
            .iter()
            .map(|entry| BodyState::in_ram(&entry.body))
            .sum();
        self.ram_limit.saturating_sub(used)
    }

    /// A writer for the next response. It keeps the bytes in RAM up to `ram_left`, and then on disk.
    pub fn writer(&self, temp_dir: Option<&std::path::Path>) -> ResponseBodyWriter {
        ResponseBodyWriter::new(self.ram_left(), temp_dir)
    }

    /// The bytes of all kept bodies.
    pub fn total_bytes(&self) -> u64 {
        self.entries
            .iter()
            .map(|entry| BodyState::kept_len(&entry.body))
            .sum()
    }

    /// Adds a step and removes bodies while the total is above the limit.
    pub fn push(&mut self, entry: StoredResult) {
        self.entries.push(entry);
        self.enforce_total();
    }

    /// Puts the report of each step in its entry. The entries keep their position in the run.
    pub fn attach_results(&mut self, steps: &[StepResult]) {
        for entry in &mut self.entries {
            if let Some(step) = steps.get(entry.index) {
                entry.result = step.clone();
            }
        }
    }

    /// Deletes all entries. A run start uses this.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.with_token.clear();
    }

    fn enforce_total(&mut self) {
        let Some(limit) = self.total_limit else {
            return;
        };
        while self.total_bytes() > limit {
            // The oldest body of a passed step first, then the oldest body of any other step.
            let victim = self
                .oldest_kept(|status| status == StepStatus::Passed)
                .or_else(|| self.oldest_kept(|status| status != StepStatus::Passed));
            let Some(index) = victim else {
                return;
            };
            self.entries[index].body = BodyState::Removed;
        }
    }

    fn oldest_kept(&self, matches: impl Fn(StepStatus) -> bool) -> Option<usize> {
        self.entries.iter().position(|entry| {
            matches!(entry.body, BodyState::Kept(_)) && matches(entry.result.status)
        })
    }
}

#[cfg(test)]
mod tests {
    use apiman_core::response::DEFAULT_RAM_LIMIT;

    use super::*;

    fn redactor() -> Arc<Redactor> {
        Arc::new(Redactor::new(
            Vec::<&str>::new(),
            Vec::<&str>::new(),
            Vec::<&str>::new(),
        ))
    }

    fn body(size: usize, ram_limit: u64) -> ResponseBody {
        let mut writer = ResponseBodyWriter::new(ram_limit, None);
        writer.write_chunk(&vec![b'x'; size]).unwrap();
        writer.finish().unwrap()
    }

    fn step(name: &str, status: StepStatus, size: usize) -> StoredResult {
        StoredResult {
            index: 0,
            result: StepResult {
                name: name.to_owned(),
                path: format!("{name}.yml"),
                protocol: "fake".to_owned(),
                status,
                response: None,
                assertions: Vec::new(),
                captures: Vec::new(),
                warnings: Vec::new(),
                error: None,
            },
            headers: vec![("x-name".to_owned(), name.to_owned())],
            body: BodyState::Kept(Arc::new(body(size, DEFAULT_RAM_LIMIT))),
            redactor: redactor(),
        }
    }

    fn kept(store: &ResponseStore) -> Vec<&str> {
        store
            .entries()
            .iter()
            .filter(|entry| matches!(entry.body, BodyState::Kept(_)))
            .map(|entry| entry.result.name.as_str())
            .collect()
    }

    #[test]
    fn above_the_total_the_oldest_passed_body_goes_first() {
        let mut store = ResponseStore::new(DEFAULT_RAM_LIMIT, Some(30));
        store.push(step("a", StepStatus::Passed, 10));
        store.push(step("b", StepStatus::Failed, 10));
        store.push(step("c", StepStatus::Passed, 10));
        assert_eq!(kept(&store), vec!["a", "b", "c"]);
        // 40 bytes: the oldest passed body, "a", goes.
        store.push(step("d", StepStatus::Failed, 10));
        assert_eq!(kept(&store), vec!["b", "c", "d"]);
        // Still above: "c" is the oldest passed body left.
        store.push(step("e", StepStatus::Error, 10));
        assert_eq!(kept(&store), vec!["b", "d", "e"]);
    }

    #[test]
    fn with_no_passed_body_left_the_oldest_other_body_goes() {
        let mut store = ResponseStore::new(DEFAULT_RAM_LIMIT, Some(20));
        store.push(step("f1", StepStatus::Failed, 10));
        store.push(step("f2", StepStatus::Error, 10));
        store.push(step("f3", StepStatus::Cancelled, 10));
        assert_eq!(kept(&store), vec!["f2", "f3"]);
    }

    #[test]
    fn a_removed_body_keeps_its_result_and_headers() {
        let mut store = ResponseStore::new(DEFAULT_RAM_LIMIT, Some(10));
        store.push(step("old", StepStatus::Passed, 10));
        store.push(step("new", StepStatus::Passed, 10));
        let old = &store.entries()[0];
        assert!(matches!(old.body, BodyState::Removed));
        assert_eq!(old.result.name, "old");
        assert_eq!(old.headers[0].1, "old");
        assert_eq!(store.total_bytes(), 10);
    }

    #[test]
    fn without_a_total_limit_nothing_is_removed() {
        let mut store = ResponseStore::new(DEFAULT_RAM_LIMIT, None);
        for number in 0..5 {
            store.push(step(&number.to_string(), StepStatus::Passed, 1000));
        }
        assert_eq!(kept(&store).len(), 5);
        assert_eq!(store.total_bytes(), 5000);
    }

    #[test]
    fn clear_deletes_all_entries() {
        let mut store = ResponseStore::new(DEFAULT_RAM_LIMIT, None);
        store.push(step("a", StepStatus::Passed, 4));
        store.clear();
        assert!(store.entries().is_empty());
        assert_eq!(store.total_bytes(), 0);
    }

    #[test]
    fn the_ram_left_is_the_limit_minus_the_bytes_in_ram() {
        let mut store = ResponseStore::new(100, None);
        assert_eq!(store.ram_left(), 100);
        store.push(step("a", StepStatus::Passed, 30));
        assert_eq!(store.ram_left(), 70);
        // A body on disk is not counted in RAM.
        let directory = tempfile::tempdir().unwrap();
        let mut writer = ResponseBodyWriter::new(0, Some(directory.path()));
        writer.write_chunk(&[0; 50]).unwrap();
        store.push(StoredResult {
            body: BodyState::Kept(Arc::new(writer.finish().unwrap())),
            ..step("disk", StepStatus::Passed, 0)
        });
        assert_eq!(store.ram_left(), 70);
        assert_eq!(store.total_bytes(), 80);
    }
}
