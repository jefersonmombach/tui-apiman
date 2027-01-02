//! The tokens of a session. They exist only in RAM.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use apiman_core::auth::{OAuth2Config, OAuth2Token};

/// A token counts as expired this long before its expiry time (FR-033).
pub const EXPIRY_MARGIN: Duration = Duration::from_secs(10);

/// The current time. Only this function reads the clock, so that the tests can pause it (R9).
pub(crate) fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // No code panics while it holds a lock, and the content is valid after each statement.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Identifies one token: the active environment and the full resolved configuration (FR-032).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct TokenKey {
    environment: Option<String>,
    config: Arc<OAuth2Config>,
}

impl TokenKey {
    /// `config` is the resolved configuration with its prefix.
    pub(crate) fn new(environment: Option<&str>, config: OAuth2Config) -> Self {
        Self {
            environment: environment.map(str::to_owned),
            config: Arc::new(config),
        }
    }

    pub(crate) fn config(&self) -> &OAuth2Config {
        &self.config
    }
}

impl fmt::Debug for TokenKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenKey")
            .field("environment", &self.environment)
            .finish_non_exhaustive()
    }
}

/// The state of the token of one key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TokenState {
    /// The store has no token.
    #[default]
    None,
    /// The token is valid. Without an expiry time, `remaining` is `None`.
    Active { remaining: Option<Duration> },
    /// The expiry time is at most 10 seconds away, or it passed.
    Expired { can_refresh: bool },
}

/// The state, the scope, and the presence of a refresh token. It contains no token.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenSnapshot {
    pub state: TokenState,
    /// The scope that the identity provider granted. It is masked, but not sanitized.
    pub scope: Option<String>,
    pub has_refresh_token: bool,
}

/// The state of a token at one time.
pub(crate) fn state_at(token: &OAuth2Token, now: Instant) -> TokenState {
    let Some(expires_at) = token.expires_at else {
        return TokenState::Active { remaining: None };
    };
    let remaining = expires_at.saturating_duration_since(now);
    if remaining > EXPIRY_MARGIN {
        TokenState::Active {
            remaining: Some(remaining),
        }
    } else {
        TokenState::Expired {
            can_refresh: token.refresh_token.is_some(),
        }
    }
}

/// The token of one key, and the lock for its token calls.
#[derive(Default)]
pub(crate) struct Entry {
    /// A caller holds it during a token call. A second caller waits, and then it uses the
    /// result.
    pub(crate) call: tokio::sync::Mutex<()>,
    token: Mutex<Option<OAuth2Token>>,
}

impl Entry {
    pub(crate) fn token(&self) -> Option<OAuth2Token> {
        lock(&self.token).clone()
    }

    pub(crate) fn set(&self, token: Option<OAuth2Token>) {
        *lock(&self.token) = token;
    }
}

#[derive(Default)]
struct Shared {
    entries: Mutex<HashMap<TokenKey, Arc<Entry>>>,
    secrets: Mutex<BTreeSet<String>>,
}

/// A handle to the tokens of a session. All copies share the same tokens.
#[derive(Clone, Default)]
pub struct TokenStore(Arc<Shared>);

impl fmt::Debug for TokenStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenStore").finish_non_exhaustive()
    }
}

impl TokenStore {
    fn find(&self, key: &TokenKey) -> Option<OAuth2Token> {
        let entry = lock(&self.0.entries).get(key).cloned()?;
        entry.token()
    }

    /// The state of the token of a key. It does not wait for a token call.
    pub fn state(&self, key: &TokenKey) -> TokenSnapshot {
        self.find(key)
            .map(|token| TokenSnapshot {
                state: state_at(&token, now()),
                has_refresh_token: token.refresh_token.is_some(),
                scope: token.scope,
            })
            .unwrap_or_default()
    }

    /// The access token of a key, also when it is expired. It is a secret.
    pub fn access_token(&self, key: &TokenKey) -> Option<Arc<str>> {
        self.find(key).map(|token| token.access_token)
    }

    /// Deletes the tokens of one key. An active token call writes its result into the removed
    /// entry, and no later request can find it (FR-043).
    pub fn clear(&self, key: &TokenKey) {
        lock(&self.0.entries).remove(key);
    }

    /// Deletes all tokens. The mask keeps the secrets, because an active call can still use
    /// them.
    pub fn clear_all(&self) {
        lock(&self.0.entries).clear();
    }

    /// Moves the tokens of one environment to another name. The lock of each entry goes with it, so
    /// an active token call writes its result into the moved entry.
    pub(crate) fn rename_environment(&self, from: &str, to: &str) {
        let mut entries = lock(&self.0.entries);
        let moved: Vec<TokenKey> = entries
            .keys()
            .filter(|key| key.environment.as_deref() == Some(from))
            .cloned()
            .collect();
        for mut key in moved {
            if let Some(entry) = entries.remove(&key) {
                key.environment = Some(to.to_owned());
                entries.insert(key, entry);
            }
        }
    }

    /// The entry of a key. The first call creates it.
    pub(crate) fn entry(&self, key: &TokenKey) -> Arc<Entry> {
        Arc::clone(lock(&self.0.entries).entry(key.clone()).or_default())
    }

    /// Remembers secret texts for the mask until the session ends.
    pub(crate) fn add_secrets(&self, secrets: impl IntoIterator<Item = String>) {
        lock(&self.0.secrets).extend(secrets.into_iter().filter(|secret| !secret.is_empty()));
    }

    /// All secret texts that the store received in this session.
    pub(crate) fn secrets(&self) -> Vec<String> {
        lock(&self.0.secrets).iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use apiman_core::yaml::Node;

    use super::*;

    fn key(environment: Option<&str>, id: &str) -> TokenKey {
        let text = |text: &str| Node::string(text);
        let credentials = Node::Mapping(vec![
            ("clientId".into(), text("app")),
            ("clientSecret".into(), text("s3cret-client")),
        ]);
        let section = Node::Mapping(vec![
            ("type".into(), text("oauth2")),
            ("flow".into(), text("client_credentials")),
            ("accessTokenUrl".into(), text("https://id.example/token")),
            ("credentials".into(), credentials),
            (
                "tokenConfig".into(),
                Node::Mapping(vec![("id".into(), text(id))]),
            ),
        ]);
        TokenKey::new(environment, OAuth2Config::from_node(&section).unwrap())
    }

    fn token(seconds: Option<u64>, refresh: bool) -> OAuth2Token {
        OAuth2Token {
            access_token: "s3cret-access".into(),
            token_type: None,
            refresh_token: refresh.then(|| "s3cret-refresh".into()),
            scope: Some("read".into()),
            obtained_at: now(),
            expires_at: seconds.map(|seconds| now() + Duration::from_secs(seconds)),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_expires_ten_seconds_early() {
        let store = TokenStore::default();
        let key = key(None, "a");
        assert_eq!(store.state(&key), TokenSnapshot::default());
        store.entry(&key).set(Some(token(Some(60), true)));
        let snapshot = store.state(&key);
        assert_eq!(snapshot.scope.as_deref(), Some("read"));
        assert!(snapshot.has_refresh_token);
        assert!(
            matches!(snapshot.state, TokenState::Active { remaining: Some(left) }
            if left <= Duration::from_secs(60) && left > Duration::from_secs(59))
        );
        tokio::time::advance(Duration::from_secs(49)).await;
        assert!(matches!(store.state(&key).state, TokenState::Active { .. }));
        tokio::time::advance(Duration::from_secs(1)).await;
        let expired = TokenState::Expired { can_refresh: true };
        assert_eq!(store.state(&key).state, expired);
        tokio::time::advance(Duration::from_secs(100)).await;
        assert_eq!(store.state(&key).state, expired);
        // An expired token stays visible until an action deletes it.
        assert_eq!(store.access_token(&key).as_deref(), Some("s3cret-access"));
    }

    #[test]
    fn a_token_without_an_expiry_time_stays_active() {
        let store = TokenStore::default();
        let key = key(None, "a");
        store.entry(&key).set(Some(token(None, false)));
        assert_eq!(
            store.state(&key).state,
            TokenState::Active { remaining: None }
        );
    }

    #[test]
    fn each_environment_and_configuration_has_its_own_token() {
        let store = TokenStore::default();
        store
            .entry(&key(Some("dev"), "a"))
            .set(Some(token(None, false)));
        assert!(store.access_token(&key(Some("dev"), "a")).is_some());
        assert!(store.access_token(&key(Some("prod"), "a")).is_none());
        assert!(store.access_token(&key(None, "a")).is_none());
        assert!(store.access_token(&key(Some("dev"), "b")).is_none());
    }

    #[test]
    fn a_call_that_ends_after_a_clear_stores_no_token() {
        let store = TokenStore::default();
        let copy = store.clone();
        let key = key(None, "a");
        let active_call = store.entry(&key);
        copy.clear(&key);
        active_call.set(Some(token(None, false)));
        assert!(store.access_token(&key).is_none());

        let active_call = store.entry(&key);
        copy.clear_all();
        active_call.set(Some(token(None, false)));
        assert!(store.access_token(&key).is_none());
    }

    #[test]
    fn the_secrets_stay_after_a_clear() {
        let store = TokenStore::default();
        store.add_secrets(["s3cret-access".to_owned(), String::new()]);
        store.clear_all();
        assert_eq!(store.secrets(), ["s3cret-access"]);
    }

    #[test]
    fn debug_shows_no_secret() {
        let store = TokenStore::default();
        let key = key(Some("dev"), "a");
        store.entry(&key).set(Some(token(None, true)));
        store.add_secrets(["s3cret-access".to_owned()]);
        let text = format!("{store:?} {key:?} {:?}", store.state(&key));
        assert!(!text.contains("s3cret"), "{text}");
    }
}
