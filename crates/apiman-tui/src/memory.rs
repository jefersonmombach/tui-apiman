//! The memory use of the process, and the prepared texts of the indicator (R17, FR-071 to FR-078).

use apiman_core::i18n::I18nCatalog;

/// Reads the memory use of this process.
pub trait MemoryReader {
    /// The bytes of the process that are in RAM. `None` hides the indicator.
    fn resident_bytes(&mut self) -> Option<u64>;
}

/// The reader of the system. A system without one gives no value.
#[derive(Clone, Copy, Debug, Default)]
pub struct System;

impl MemoryReader for System {
    #[cfg(target_os = "linux")]
    fn resident_bytes(&mut self) -> Option<u64> {
        resident_of(&std::fs::read_to_string("/proc/self/status").ok()?)
    }

    #[cfg(any(target_os = "macos", windows))]
    fn resident_bytes(&mut self) -> Option<u64> {
        let stats = memory_stats::memory_stats()?;
        u64::try_from(stats.physical_mem).ok()
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    fn resident_bytes(&mut self) -> Option<u64> {
        None
    }
}

/// The value of the line `VmRSS`. Linux gives it in kB on all processors.
#[cfg(any(target_os = "linux", test))]
fn resident_of(status: &str) -> Option<u64> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    let (number, unit) = line.trim().split_once(' ')?;
    if unit.trim() != "kB" {
        return None;
    }
    number.parse::<u64>().ok()?.checked_mul(1024)
}

/// The indicator of the status bar. Its texts change only with the visible number.
#[derive(Debug, Default)]
pub struct MemoryIndicator {
    megabytes: Option<u64>,
    full: String,
    short: String,
}

impl MemoryIndicator {
    /// Takes a new value. It returns `true` when the screen shows something different.
    pub fn set(&mut self, bytes: Option<u64>, catalog: &I18nCatalog) -> bool {
        const MEGABYTE: u64 = 1024 * 1024;
        let megabytes = bytes.map(|bytes| bytes.saturating_add(MEGABYTE / 2) / MEGABYTE);
        if megabytes == self.megabytes {
            return false;
        }
        self.megabytes = megabytes;
        if let Some(megabytes) = megabytes {
            let number = megabytes.to_string();
            let arguments = [("megabytes", number.as_str())];
            for (text, key) in [
                (&mut self.full, "tui.memory.full"),
                (&mut self.short, "tui.memory.short"),
            ] {
                text.clear();
                text.push_str(&catalog.format(key, &arguments));
            }
        }
        true
    }

    /// The full text and the short text, if there is a value.
    pub fn texts(&self) -> Option<[&str; 2]> {
        self.megabytes.map(|_| [&*self.full, &*self.short])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_the_resident_memory_is_in_kilobytes() {
        let status = "Name:\tapiman\nVmPeak:\t  9000 kB\nVmRSS:\t   12288 kB\nThreads:\t1\n";
        assert_eq!(resident_of(status), Some(12 * 1024 * 1024));
        for damaged in ["", "VmRSS:\n", "VmRSS:\t12 MB\n", "VmRSS:\tmany kB\n"] {
            assert_eq!(resident_of(damaged), None, "{damaged}");
        }
    }

    #[test]
    fn only_a_different_number_changes_the_texts() {
        let catalog = I18nCatalog::english();
        let megabytes = |count: u64| Some(count * 1024 * 1024);
        let mut indicator = MemoryIndicator::default();
        assert!(!indicator.set(None, &catalog));
        assert_eq!(indicator.texts(), None);
        assert!(indicator.set(megabytes(12), &catalog));
        assert_eq!(indicator.texts(), Some(["MEM 12 MB", "12 MB"]));
        assert!(!indicator.set(megabytes(12).map(|bytes| bytes + 500_000), &catalog));
        assert!(indicator.set(megabytes(12).map(|bytes| bytes + 524_288), &catalog));
        assert_eq!(indicator.texts(), Some(["MEM 13 MB", "13 MB"]));
        assert!(indicator.set(None, &catalog));
        assert_eq!(indicator.texts(), None);
    }

    #[test]
    fn the_system_gives_a_value() {
        let known = cfg!(any(target_os = "linux", target_os = "macos", windows));
        let value = System.resident_bytes();
        assert_eq!(value.is_some_and(|bytes| bytes > 1024 * 1024), known);
    }
}
