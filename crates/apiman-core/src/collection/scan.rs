//! Lazy index of a collection directory.
//!
//! The scan reads only the `info` section of each file.

use std::cmp::Ordering;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use super::{IndexItem, ItemId, ItemKind, PathAccess};
use crate::error::{CoreError, Limit};
use crate::limits::{MAX_DIRECTORY_DEPTH, MAX_YAML_FILE_BYTES};
use crate::protocol::ProtocolKind;
use crate::yaml::Node;
use crate::yaml::parse::parse_section;
use crate::yaml::view::View;

const BLOCK_BYTES: usize = 1024;

/// The file of the settings of a collection, in its root folder.
pub const COLLECTION_FILE: &str = "opencollection.yml";
pub(super) const FOLDER_FILE: &str = "folder.yml";
pub(super) const ENVIRONMENT_DIR: &str = "environments";

/// The characters of a UTF-8 stream. It reads one block at a time.
struct Chars<R> {
    source: R,
    block: [u8; BLOCK_BYTES],
    start: usize,
    end: usize,
    total: u64,
    failure: Option<Failure>,
}

enum Failure {
    Io(io::Error),
    Encoding,
    TooLarge,
}

impl<R: Read> Chars<R> {
    fn new(source: R) -> Self {
        Self {
            source,
            block: [0; BLOCK_BYTES],
            start: 0,
            end: 0,
            total: 0,
            failure: None,
        }
    }

    fn byte(&mut self) -> Option<u8> {
        if self.start == self.end {
            let count = loop {
                match self.source.read(&mut self.block) {
                    Ok(count) => break count,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => {
                        self.failure = Some(Failure::Io(error));
                        return None;
                    }
                }
            };
            self.total += count as u64;
            if self.total > MAX_YAML_FILE_BYTES {
                self.failure = Some(Failure::TooLarge);
                return None;
            }
            self.start = 0;
            self.end = count;
            if count == 0 {
                return None;
            }
        }
        self.start += 1;
        Some(self.block[self.start - 1])
    }
}

impl<R: Read> Iterator for Chars<R> {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        if self.failure.is_some() {
            return None;
        }
        let first = self.byte()?;
        let length = match first {
            0x00..=0x7f => return Some(char::from(first)),
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            _ => 4,
        };
        let mut bytes = [first, 0, 0, 0];
        for slot in bytes.iter_mut().take(length).skip(1) {
            *slot = self.byte().unwrap_or_default();
        }
        let decoded = std::str::from_utf8(&bytes[..length]).ok();
        if decoded.is_none() && self.failure.is_none() {
            self.failure = Some(Failure::Encoding);
        }
        decoded.and_then(|text| text.chars().next())
    }
}

/// Reads the `info` section from a stream. `path` identifies the source in errors.
fn read_info(source: impl Read, path: &Path) -> Result<Option<Node>, CoreError> {
    let mut chars = Chars::new(source);
    let result = parse_section(&mut chars, path, "info");
    match chars.failure {
        Some(Failure::Io(error)) => Err(CoreError::io(path, &error)),
        Some(Failure::Encoding) => Err(CoreError::YamlSyntax {
            path: path.to_path_buf(),
            line: 1,
            column: 1,
        }),
        Some(Failure::TooLarge) => Err(CoreError::LimitExceeded {
            path: path.to_path_buf(),
            limit: Limit::FileSize,
        }),
        None => result,
    }
}

/// The metadata of one `info` section.
#[derive(Default)]
struct Info {
    name: Option<String>,
    kind: Option<String>,
    seq: Option<f64>,
    tags: Vec<String>,
}

impl Info {
    fn read(path: &Path) -> Result<Self, CoreError> {
        if !fs::metadata(path)
            .map_err(|error| CoreError::io(path, &error))?
            .is_file()
        {
            return Err(CoreError::NotFound {
                path: path.to_path_buf(),
            });
        }
        let file = File::open(path).map_err(|error| CoreError::io(path, &error))?;
        let Some(node) = read_info(file, path)? else {
            return Ok(Self::default());
        };
        let root = Node::Mapping(vec![("info".into(), node)]);
        let Some(info) = View::root(&root, path).get("info")? else {
            return Ok(Self::default());
        };
        let seq = info
            .get("seq")?
            .map(|seq| seq.node.as_f64().ok_or_else(|| seq.invalid()))
            .transpose()?;
        Ok(Self {
            name: info.optional_text("name")?,
            kind: info.optional_text("type")?,
            seq,
            tags: info
                .list("tags")?
                .iter()
                .map(View::text)
                .collect::<Result<_, _>>()?,
        })
    }
}

pub(super) struct Scanner<'a> {
    root: &'a Path,
    access: &'a PathAccess,
    next_id: u32,
}

/// One directory entry that becomes an item.
struct Found {
    name: OsString,
    directory: bool,
}

impl<'a> Scanner<'a> {
    pub(super) fn new(root: &'a Path, access: &'a PathAccess) -> Self {
        Self {
            root,
            access,
            next_id: 0,
        }
    }

    /// The name in `opencollection.yml`. The directory name is the default.
    pub(super) fn collection_name(&self) -> String {
        let file = Path::new(COLLECTION_FILE);
        self.access
            .check(self.root, file)
            .and_then(|path| Info::read(&path))
            .ok()
            .and_then(|info| info.name)
            .unwrap_or_else(|| file_name(self.root))
    }

    /// The items of one directory. `relative` starts at the collection root.
    pub(super) fn directory(
        &mut self,
        relative: &Path,
        depth: usize,
    ) -> Result<Vec<IndexItem>, CoreError> {
        let directory = self.root.join(relative);
        let io_error = |error: io::Error| CoreError::io(&directory, &error);
        let mut found = Vec::new();
        for entry in fs::read_dir(&directory).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let name = entry.file_name();
            let text = name.to_string_lossy();
            if text.starts_with('.') || text == "node_modules" {
                continue;
            }
            let kind = entry.file_type().map_err(io_error)?;
            // The type of a link is not "directory", so the scan does not follow it.
            if kind.is_dir() {
                if !(relative.as_os_str().is_empty() && text == ENVIRONMENT_DIR) {
                    found.push(Found {
                        name,
                        directory: true,
                    });
                }
            } else if Path::new(&name).extension().is_some_and(|ext| ext == "yml")
                && text != COLLECTION_FILE
                && text != FOLDER_FILE
            {
                if kind.is_symlink() && !self.accepts_link(&relative.join(&name)) {
                    continue;
                }
                found.push(Found {
                    name,
                    directory: false,
                });
            }
        }
        // A fixed order before the identifiers gives equal results on all file systems.
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let mut items: Vec<_> = found
            .into_iter()
            .map(|entry| {
                let path = relative.join(&entry.name);
                if entry.directory {
                    self.folder(path, depth + 1)
                } else {
                    self.request(path)
                }
            })
            .collect();
        items.sort_by(compare);
        Ok(items)
    }

    /// A link to a file is valid when its target is a permitted file.
    fn accepts_link(&self, relative: &Path) -> bool {
        self.access
            .check(self.root, relative)
            .is_ok_and(|target| target.is_file())
    }

    fn id(&mut self) -> ItemId {
        self.next_id += 1;
        ItemId(self.next_id - 1)
    }

    fn folder(&mut self, path: PathBuf, depth: usize) -> IndexItem {
        let id = self.id();
        let mut error = None;
        let mut info = Info::default();
        let file = path.join(FOLDER_FILE);
        if fs::symlink_metadata(self.root.join(&file)).is_ok() {
            match self
                .access
                .check(self.root, &file)
                .and_then(|file| Info::read(&file))
            {
                Ok(read) => info = read,
                Err(failure) => error = Some(failure),
            }
        }
        let children = if depth > MAX_DIRECTORY_DEPTH {
            error = Some(CoreError::LimitExceeded {
                path: path.clone(),
                limit: Limit::DirectoryDepth,
            });
            Vec::new()
        } else {
            self.directory(&path, depth).unwrap_or_else(|failure| {
                error = Some(failure);
                Vec::new()
            })
        };
        IndexItem {
            id,
            kind: ItemKind::Folder,
            name: info.name.unwrap_or_else(|| file_name(&path)),
            path,
            protocol: None,
            seq: info.seq,
            tags: info.tags,
            error,
            children,
        }
    }

    fn request(&mut self, path: PathBuf) -> IndexItem {
        let id = self.id();
        let file = self.root.join(&path);
        let (info, protocol, error) = match Info::read(&file) {
            Ok(info) => {
                let protocol = info
                    .kind
                    .as_deref()
                    .and_then(|kind| ProtocolKind::new(kind).ok());
                let error = protocol.is_none().then(|| CoreError::InvalidField {
                    path: file.clone(),
                    field: "info.type".into(),
                });
                (info, protocol, error)
            }
            Err(error) => (Info::default(), None, Some(error)),
        };
        let stem = path.file_stem().unwrap_or_default();
        IndexItem {
            id,
            kind: ItemKind::Request,
            name: info
                .name
                .unwrap_or_else(|| stem.to_string_lossy().into_owned()),
            path,
            protocol,
            seq: info.seq,
            tags: info.tags,
            error,
            children: Vec::new(),
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Items sort by `seq` and then by file name. Items without `seq` come last.
fn compare(a: &IndexItem, b: &IndexItem) -> Ordering {
    let by_seq = match (a.seq, b.seq) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    by_seq.then_with(|| a.path.file_name().cmp(&b.path.file_name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Counting<'a> {
        data: &'a [u8],
        count: &'a mut usize,
    }

    impl Read for Counting<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let read = self.data.read(buffer)?;
            *self.count += read;
            Ok(read)
        }
    }

    fn info_of(text: &str) -> (Option<Node>, usize) {
        let mut count = 0;
        let source = Counting {
            data: text.as_bytes(),
            count: &mut count,
        };
        let node = read_info(source, Path::new("a.yml")).unwrap();
        (node, count)
    }

    #[test]
    fn stops_at_most_one_block_after_info() {
        for name_length in [1, 1000, 1024, 5000] {
            let info = format!("info:\n  name: {}\n  type: http\n", "é".repeat(name_length));
            let text = format!(
                "{info}\nhttp:\n  body: |\n{}",
                "    data data\n".repeat(20_000)
            );
            let (node, count) = info_of(&text);
            assert_eq!(node.unwrap().get("type"), Some(&Node::plain("http")));
            // The block that holds the end of `info`, and at most one more block.
            let limit = info.len().next_multiple_of(BLOCK_BYTES) + BLOCK_BYTES;
            assert!(count <= limit, "{count} {}", info.len());
        }
    }

    #[test]
    fn discards_the_sections_before_info() {
        let text = "http:\n  info: no\n  list: [1, {a: b}]\nother: x\ninfo:\n  name: n\n";
        let (node, _) = info_of(text);
        assert_eq!(node.unwrap().get("name"), Some(&Node::plain("n")));
        assert_eq!(info_of("http: {}\n").0, None);
        assert_eq!(info_of("").0, None);
        assert_eq!(info_of("- a\n").0, None);
    }
}
