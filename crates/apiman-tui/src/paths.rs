//! User directories of the workspace: preferences, temporary files, and logs (user-files.md).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// The name of the application directory below each base directory.
const APP: &str = "tui-apiman";

/// The directories of one user. A field is `None` when no directory is known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserDirs {
    /// The directory of the preferences.
    pub config: Option<PathBuf>,
    /// The directory of the temporary files.
    pub cache: Option<PathBuf>,
    /// The directory of the logs.
    pub logs: Option<PathBuf>,
}

impl UserDirs {
    /// The directories of the current user.
    pub fn detect() -> Self {
        let lookup = |name: &str| std::env::var_os(name);
        let home = home_directory(&lookup);
        resolve(cfg!(windows), &lookup, home.as_deref())
    }

    /// The directory of the response bodies on disk. Without a cache directory, it is the
    /// system temporary directory.
    pub fn tmp(&self) -> PathBuf {
        match &self.cache {
            Some(cache) => cache.join("tmp"),
            None => std::env::temp_dir(),
        }
    }
}

/// The home directory of the user, from the environment variables of the platform.
fn home_directory(lookup: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    absolute(lookup, variable)
}

/// The path that a user typed. A `~` at its start is the home directory, as in a shell.
pub fn typed_path(path: &Path) -> PathBuf {
    let home = home_directory(&|name| std::env::var_os(name));
    expand(path, home.as_deref())
}

fn expand(path: &Path, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) if rest.as_os_str().is_empty() => home.to_path_buf(),
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_path_buf(),
    }
}

/// A variable with an absolute path. An empty or relative value counts as not set.
fn absolute(lookup: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    lookup(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// Applies the table of user-files.md. `lookup` reads one variable, and `home` is the home
/// directory. `windows` selects the Windows column of the table.
pub fn resolve(
    windows: bool,
    lookup: &dyn Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
) -> UserDirs {
    if windows {
        let appdata = absolute(lookup, "APPDATA");
        let local = absolute(lookup, "LOCALAPPDATA");
        return UserDirs {
            config: appdata.map(|dir| dir.join(APP)),
            cache: local.as_ref().map(|dir| dir.join(APP).join("cache")),
            logs: local.map(|dir| dir.join(APP).join("logs")),
        };
    }
    let below = |variable: &str, fallback: &[&str]| {
        absolute(lookup, variable)
            .or_else(|| {
                home.map(|home| {
                    fallback
                        .iter()
                        .fold(home.to_path_buf(), |path, part| path.join(part))
                })
            })
            .map(|dir| dir.join(APP))
    };
    UserDirs {
        config: below("XDG_CONFIG_HOME", &[".config"]),
        cache: below("XDG_CACHE_HOME", &[".cache"]),
        logs: below("XDG_STATE_HOME", &[".local", "state"]),
    }
}

/// Creates a directory and its missing parents. On Unix, new directories have the mode
/// `0700`. An existing directory is not changed.
pub fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup(values: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn a_tilde_is_the_home_directory_only_at_the_start() {
        let home = Some(Path::new("/home/u"));
        for (typed, expected) in [
            ("~", "/home/u"),
            ("~/api", "/home/u/api"),
            ("~other/api", "~other/api"),
            ("/a/~/b", "/a/~/b"),
            ("api", "api"),
        ] {
            assert_eq!(expand(Path::new(typed), home), PathBuf::from(expected));
        }
        assert_eq!(expand(Path::new("~/a"), None), PathBuf::from("~/a"));
    }

    /// The absolute path of this host for a Unix path.
    fn host(path: &str) -> String {
        let drive = if cfg!(windows) { "C:" } else { "" };
        format!("{drive}{path}")
    }

    #[test]
    fn linux_uses_the_xdg_variables_when_they_are_absolute() {
        let path = |end: &str| Some(PathBuf::from(host(end)));
        let dirs = resolve(
            false,
            &lookup(&[
                ("XDG_CONFIG_HOME", &host("/x/config")),
                ("XDG_CACHE_HOME", &host("/x/cache")),
                ("XDG_STATE_HOME", &host("/x/state")),
            ]),
            Some(Path::new("/home/u")),
        );
        assert_eq!(dirs.config, path("/x/config/tui-apiman"));
        assert_eq!(dirs.cache, path("/x/cache/tui-apiman"));
        assert_eq!(dirs.logs, path("/x/state/tui-apiman"));
    }

    #[test]
    fn linux_falls_back_to_the_home_directory() {
        let dirs = resolve(false, &lookup(&[]), Some(Path::new("/home/u")));
        assert_eq!(
            dirs.config,
            Some(PathBuf::from("/home/u/.config/tui-apiman"))
        );
        assert_eq!(dirs.cache, Some(PathBuf::from("/home/u/.cache/tui-apiman")));
        assert_eq!(
            dirs.logs,
            Some(PathBuf::from("/home/u/.local/state/tui-apiman"))
        );
    }

    #[test]
    fn a_relative_or_empty_variable_counts_as_not_set() {
        let dirs = resolve(
            false,
            &lookup(&[("XDG_CONFIG_HOME", "relative/dir"), ("XDG_CACHE_HOME", "")]),
            Some(Path::new("/home/u")),
        );
        assert_eq!(
            dirs.config,
            Some(PathBuf::from("/home/u/.config/tui-apiman"))
        );
        assert_eq!(dirs.cache, Some(PathBuf::from("/home/u/.cache/tui-apiman")));
    }

    #[test]
    fn without_a_home_directory_only_absolute_variables_count() {
        let cache = host("/x/cache");
        let dirs = resolve(false, &lookup(&[("XDG_CACHE_HOME", &cache)]), None);
        assert_eq!(dirs.config, None);
        assert_eq!(dirs.cache, Some(PathBuf::from(cache).join("tui-apiman")));
        assert_eq!(dirs.logs, None);
    }

    #[test]
    fn windows_uses_the_appdata_and_localappdata_rows() {
        // The rule needs absolute paths, and each host has its own absolute paths.
        let roaming = std::env::temp_dir().join("Roaming");
        let local = std::env::temp_dir().join("Local");
        let dirs = resolve(
            true,
            &lookup(&[
                ("APPDATA", roaming.to_str().unwrap()),
                ("LOCALAPPDATA", local.to_str().unwrap()),
            ]),
            None,
        );
        assert_eq!(dirs.config, Some(roaming.join("tui-apiman")));
        assert_eq!(dirs.cache, Some(local.join("tui-apiman").join("cache")));
        assert_eq!(dirs.logs, Some(local.join("tui-apiman").join("logs")));
    }

    #[test]
    fn tmp_is_in_the_cache_directory_or_the_system_directory() {
        let dirs = UserDirs {
            cache: Some(PathBuf::from("/x/cache/tui-apiman")),
            ..UserDirs::default()
        };
        assert_eq!(dirs.tmp(), PathBuf::from("/x/cache/tui-apiman/tmp"));
        assert_eq!(UserDirs::default().tmp(), std::env::temp_dir());
    }

    #[test]
    fn a_private_directory_is_created_once() {
        let base = tempfile::tempdir().unwrap();
        let path = base.path().join("a").join("b");
        create_private_dir(&path).unwrap();
        create_private_dir(&path).unwrap();
        assert!(path.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
    }
}
