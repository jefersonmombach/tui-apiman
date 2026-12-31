//! The cookie jar of one executor. It exists only in RAM (FR-046 to FR-048).

use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use cookie_store::CookieStore;
use url::Url;

/// The stored cookies of one executor.
///
/// The values never appear in `Debug` output (FR-055).
#[derive(Default)]
pub struct CookieJar {
    store: Mutex<CookieStore>,
}

impl CookieJar {
    fn lock(&self) -> MutexGuard<'_, CookieStore> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stores the `Set-Cookie` values of a response from `url`. An invalid value is ignored.
    pub fn store<'a>(&self, url: &Url, values: impl IntoIterator<Item = &'a str>) {
        let mut store = self.lock();
        for value in values {
            let _ = store.parse(value, url);
        }
    }

    /// Deletes every stored cookie.
    pub fn clear(&self) {
        *self.lock() = CookieStore::default();
    }

    /// The `Cookie` header for `url`. The caller's pairs come first. A stored cookie with a
    /// name that the caller also sends is left out, so the caller value wins (FR-095). `None`
    /// when no pair is left.
    pub fn header(&self, url: &Url, caller: Option<&str>) -> Option<String> {
        let stored: Vec<(String, String)> = self
            .lock()
            .get_request_values(url)
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        merge(caller, stored)
    }
}

impl fmt::Debug for CookieJar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CookieJar").finish_non_exhaustive()
    }
}

/// Joins the caller's pairs and the stored pairs that the caller does not name.
fn merge(caller: Option<&str>, stored: Vec<(String, String)>) -> Option<String> {
    let mut pairs: Vec<String> = Vec::new();
    let mut names: Vec<&str> = Vec::new();
    for pair in caller.unwrap_or_default().split(';') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        names.push(pair.split('=').next().unwrap_or_default().trim());
        pairs.push(pair.to_owned());
    }
    let extra: Vec<String> = stored
        .into_iter()
        .filter(|(name, _)| !names.contains(&name.as_str()))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    pairs.extend(extra);
    (!pairs.is_empty()).then(|| pairs.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn clear_deletes_every_stored_cookie() {
        let jar = CookieJar::default();
        jar.store(&url("http://example.test/login"), ["session=abc; Path=/"]);
        jar.clear();
        assert_eq!(jar.header(&url("http://example.test/next"), None), None);
    }

    #[test]
    fn a_stored_cookie_is_sent_to_its_own_host() {
        let jar = CookieJar::default();
        jar.store(&url("http://example.test/login"), ["session=abc; Path=/"]);
        assert_eq!(
            jar.header(&url("http://example.test/next"), None)
                .as_deref(),
            Some("session=abc")
        );
        assert_eq!(jar.header(&url("http://other.test/"), None), None);
    }

    #[test]
    fn the_caller_value_wins_for_the_same_name() {
        let jar = CookieJar::default();
        jar.store(
            &url("http://example.test/"),
            ["session=stored; Path=/", "theme=dark; Path=/"],
        );
        let header = jar.header(
            &url("http://example.test/"),
            Some("session=caller; lang=fr"),
        );
        assert_eq!(
            header.as_deref(),
            Some("session=caller; lang=fr; theme=dark")
        );
    }

    #[test]
    fn an_empty_jar_keeps_the_caller_header() {
        let jar = CookieJar::default();
        let header = jar.header(&url("http://example.test/"), Some("a=1"));
        assert_eq!(header.as_deref(), Some("a=1"));
    }

    #[test]
    fn debug_output_hides_the_values() {
        let jar = CookieJar::default();
        jar.store(&url("http://example.test/"), ["token=s3cret-value; Path=/"]);
        assert!(!format!("{jar:?}").contains("s3cret"));
    }
}
