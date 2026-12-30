//! Body plans and upload streams.
//!
//! A plan describes the parts of a body. It knows the exact length before the connect step.
//! Each part is either bytes or a file that is read again for each stream (R10).

use std::collections::VecDeque;
use std::fmt;
use std::future::Future;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use apiman_core::error::CoreError;
use apiman_core::yaml::Node;
use hyper::body::{Body, Bytes, Frame, SizeHint};
use tokio::fs::File;
use tokio::io::{AsyncRead, ReadBuf};
use url::form_urlencoded;

use crate::error;
use crate::files::{FileScope, UploadFile};

/// The content type of a file part or a file body without a content type.
const DEFAULT_FILE_TYPE: &str = "application/octet-stream";

/// The body that one request sends.
#[derive(Clone, PartialEq, Eq)]
pub enum BodyPlan {
    /// No body. The length is 0.
    Empty,
    /// Bytes with a content type.
    Bytes {
        bytes: Vec<u8>,
        content_type: &'static str,
    },
    /// The raw bytes of one file.
    File {
        file: UploadFile,
        content_type: String,
    },
    /// A `multipart/form-data` body.
    Multipart { boundary: String, parts: Vec<Part> },
}

/// One part of a multipart body.
#[derive(Clone, PartialEq, Eq)]
pub enum Part {
    /// A text field.
    Text {
        name: String,
        value: String,
        content_type: Option<String>,
    },
    /// A file field. The file name is the last component of the path.
    File {
        name: String,
        file: UploadFile,
        content_type: String,
    },
}

/// One piece of a body. A file piece is read when the stream reaches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Bytes(Vec<u8>),
    File { path: PathBuf, size: u64 },
}

impl BodyPlan {
    /// Builds the plan from the `body` node of a payload. A missing node means no body.
    ///
    /// `caller_boundary` is the boundary of a caller `multipart/form-data` header, if it has one.
    pub fn from_node(
        body: Option<&Node>,
        scope: &FileScope,
        caller_boundary: Option<&str>,
    ) -> Result<Self, CoreError> {
        let Some(body) = body.filter(|node| !node.is_null()) else {
            return Ok(Self::Empty);
        };
        let Some(variant) = select_variant(body)? else {
            return Ok(Self::Empty);
        };
        let body_type = variant
            .get("type")
            .and_then(Node::as_str)
            .ok_or_else(|| error::invalid_field("body.type"))?;
        let data = variant.get("data");
        match body_type {
            "json" => text_body(data, "application/json"),
            "xml" => text_body(data, "application/xml"),
            "text" => text_body(data, "text/plain"),
            "sparql" => text_body(data, "application/sparql-query"),
            "form-urlencoded" => form_body(data),
            "multipart-form" => multipart_body(data, scope, caller_boundary),
            "file" => file_body(data, scope),
            other => Err(error::unsupported_body(other)),
        }
    }

    /// The `Content-Type` value of the body, if it has one.
    pub fn content_type(&self) -> Option<String> {
        match self {
            Self::Empty => None,
            Self::Bytes { content_type, .. } => Some((*content_type).to_owned()),
            Self::File { content_type, .. } => Some(content_type.clone()),
            Self::Multipart { boundary, .. } => {
                Some(format!("multipart/form-data; boundary={boundary}"))
            }
        }
    }

    /// The pieces of the body in the order of the wire format.
    pub fn segments(&self) -> Vec<Segment> {
        match self {
            Self::Empty => Vec::new(),
            Self::Bytes { bytes, .. } => vec![Segment::Bytes(bytes.clone())],
            Self::File { file, .. } => vec![file_segment(file)],
            Self::Multipart { boundary, parts } => multipart_segments(boundary, parts),
        }
    }

    /// The exact number of body bytes. The executor sends this as `Content-Length`.
    pub fn length(&self) -> u64 {
        self.segments()
            .iter()
            .map(|segment| match segment {
                Segment::Bytes(bytes) => bytes.len() as u64,
                Segment::File { size, .. } => *size,
            })
            .sum()
    }
}

impl fmt::Debug for BodyPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The body can hold secrets, so only the shape and the length appear here.
        match self {
            Self::Empty => f.write_str("Empty"),
            other => f
                .debug_struct("Body")
                .field("length", &other.length())
                .finish(),
        }
    }
}

impl fmt::Debug for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text { name, .. } => f.debug_struct("Text").field("name", name).finish(),
            Self::File { name, file, .. } => f
                .debug_struct("File")
                .field("name", name)
                .field("size", &file.size)
                .finish(),
        }
    }
}

/// Chooses the variant with `selected: true`, or the first one. A list without variants has
/// no body.
fn select_variant(body: &Node) -> Result<Option<&Node>, CoreError> {
    let Some(variants) = body.as_sequence() else {
        return Ok(Some(body));
    };
    let chosen = variants
        .iter()
        .find(|variant| variant.get("selected").and_then(Node::as_bool) == Some(true))
        .or_else(|| variants.first());
    match chosen {
        None => Ok(None),
        Some(variant) => variant
            .get("body")
            .map(Some)
            .ok_or_else(|| error::invalid_field("body")),
    }
}

/// The text of a data field. A null value is empty text.
fn data_text(data: Option<&Node>) -> Result<String, CoreError> {
    match data {
        None => Ok(String::new()),
        Some(node) if node.is_null() => Ok(String::new()),
        Some(node) => node
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| error::invalid_field("body.data")),
    }
}

/// The entries of a list field. A missing or null list is empty.
fn entries(data: Option<&Node>) -> Result<&[Node], CoreError> {
    match data {
        None => Ok(&[]),
        Some(node) if node.is_null() => Ok(&[]),
        Some(node) => node
            .as_sequence()
            .ok_or_else(|| error::invalid_field("body.data")),
    }
}

/// True for an entry that the user disabled.
fn is_disabled(entry: &Node) -> bool {
    entry.get("disabled").and_then(Node::as_bool) == Some(true)
}

/// The text of a required entry field.
fn required_text(entry: &Node, field: &str) -> Result<String, CoreError> {
    entry
        .get(field)
        .and_then(Node::as_str)
        .map(str::to_owned)
        .ok_or_else(|| error::invalid_field(&format!("body.data.{field}")))
}

/// The text of an optional entry field.
fn optional_text(entry: &Node, field: &str) -> Result<Option<String>, CoreError> {
    match entry.get(field) {
        None => Ok(None),
        Some(node) if node.is_null() => Ok(None),
        Some(node) => node
            .as_str()
            .map(|text| Some(text.to_owned()))
            .ok_or_else(|| error::invalid_field(&format!("body.data.{field}"))),
    }
}

fn text_body(data: Option<&Node>, content_type: &'static str) -> Result<BodyPlan, CoreError> {
    Ok(BodyPlan::Bytes {
        bytes: data_text(data)?.into_bytes(),
        content_type,
    })
}

fn form_body(data: Option<&Node>) -> Result<BodyPlan, CoreError> {
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    for entry in entries(data)? {
        if is_disabled(entry) {
            continue;
        }
        let name = required_text(entry, "name")?;
        let value = optional_text(entry, "value")?.unwrap_or_default();
        serializer.append_pair(&name, &value);
    }
    Ok(BodyPlan::Bytes {
        bytes: serializer.finish().into_bytes(),
        content_type: "application/x-www-form-urlencoded",
    })
}

fn multipart_body(
    data: Option<&Node>,
    scope: &FileScope,
    caller_boundary: Option<&str>,
) -> Result<BodyPlan, CoreError> {
    let mut parts = Vec::new();
    for entry in entries(data)? {
        if is_disabled(entry) {
            continue;
        }
        let name = required_text(entry, "name")?;
        let kind = required_text(entry, "type")?;
        let values = value_list(entry)?;
        match kind.as_str() {
            "text" => {
                let content_type = optional_text(entry, "contentType")?;
                if let Some(text) = &content_type {
                    crate::payload::header_value(text)?;
                }
                for value in values {
                    parts.push(Part::Text {
                        name: name.clone(),
                        value,
                        content_type: content_type.clone(),
                    });
                }
            }
            "file" => {
                let content_type = optional_text(entry, "contentType")?
                    .unwrap_or_else(|| DEFAULT_FILE_TYPE.to_owned());
                crate::payload::header_value(&content_type)?;
                for value in values {
                    let file = scope.open_upload(&PathBuf::from(value))?;
                    parts.push(Part::File {
                        name: name.clone(),
                        file,
                        content_type: content_type.clone(),
                    });
                }
            }
            _ => return Err(error::invalid_field("body.data.type")),
        }
    }
    Ok(BodyPlan::Multipart {
        boundary: caller_boundary.map_or_else(generate_boundary, str::to_owned),
        parts,
    })
}

/// The value of a part. It is either one string or a list of strings.
fn value_list(entry: &Node) -> Result<Vec<String>, CoreError> {
    match entry.get("value") {
        None => Ok(vec![String::new()]),
        Some(node) if node.is_null() => Ok(vec![String::new()]),
        Some(node) => match node.as_sequence() {
            Some(items) => items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| error::invalid_field("body.data.value"))
                })
                .collect(),
            None => node
                .as_str()
                .map(|text| vec![text.to_owned()])
                .ok_or_else(|| error::invalid_field("body.data.value")),
        },
    }
}

fn file_body(data: Option<&Node>, scope: &FileScope) -> Result<BodyPlan, CoreError> {
    let variants = entries(data)?;
    let chosen = variants
        .iter()
        .find(|variant| variant.get("selected").and_then(Node::as_bool) == Some(true))
        .or_else(|| variants.first())
        .ok_or_else(|| error::invalid_field("body.data"))?;
    let path = required_text(chosen, "filePath")?;
    let content_type =
        optional_text(chosen, "contentType")?.unwrap_or_else(|| DEFAULT_FILE_TYPE.to_owned());
    let file = scope.open_upload(&PathBuf::from(path))?;
    Ok(BodyPlan::File { file, content_type })
}

fn file_segment(file: &UploadFile) -> Segment {
    Segment::File {
        path: file.path.clone(),
        size: file.size,
    }
}

/// The wire format of a multipart body: each part has a header, a blank line, and its bytes.
fn multipart_segments(boundary: &str, parts: &[Part]) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut pending = Vec::new();
    for part in parts {
        pending.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match part {
            Part::Text {
                name,
                value,
                content_type,
            } => {
                pending.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{}\"\r\n",
                        escape(name)
                    )
                    .as_bytes(),
                );
                if let Some(content_type) = content_type {
                    pending
                        .extend_from_slice(format!("Content-Type: {content_type}\r\n").as_bytes());
                }
                pending.extend_from_slice(b"\r\n");
                pending.extend_from_slice(value.as_bytes());
            }
            Part::File {
                name,
                file,
                content_type,
            } => {
                let file_name = file
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                pending.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\n",
                        escape(name),
                        escape(&file_name)
                    )
                    .as_bytes(),
                );
                pending
                    .extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
                segments.push(Segment::Bytes(std::mem::take(&mut pending)));
                segments.push(file_segment(file));
            }
        }
        pending.extend_from_slice(b"\r\n");
    }
    pending.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    segments.push(Segment::Bytes(pending));
    segments
}

/// Escapes a name for a `Content-Disposition` header: quotes and line breaks become
/// percent-encoded text.
fn escape(text: &str) -> String {
    text.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Creates a boundary with random bits from the standard library. It needs no new crate.
fn generate_boundary() -> String {
    let first = RandomState::new().hash_one(0u8);
    let second = RandomState::new().hash_one(1u8);
    format!("apiman{first:016x}{second:016x}")
}

/// The largest read of one file piece. It bounds the memory of one upload.
const CHUNK_SIZE: u64 = 64 * 1024;

/// The body of one upload. It reads each file in chunks when `hyper` asks for the next frame.
///
/// The stream holds no task. A dropped stream closes its files (FR-037).
pub struct UploadBody {
    segments: VecDeque<Segment>,
    length: u64,
    state: StreamState,
    /// Set when the last frame was taken, so that the executor knows the upload is complete.
    finished: Arc<AtomicBool>,
}

enum StreamState {
    /// The next segment starts with the next poll.
    Ready,
    /// A file is being opened.
    Opening {
        future: Pin<Box<dyn Future<Output = io::Result<File>> + Send>>,
        path: PathBuf,
        size: u64,
    },
    /// A file is being read. `remaining` counts the bytes that the plan still needs.
    Reading {
        file: File,
        path: PathBuf,
        remaining: u64,
    },
}

impl UploadBody {
    fn new(segments: Vec<Segment>, length: u64) -> Self {
        Self {
            segments: segments.into(),
            length,
            state: StreamState::Ready,
            finished: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A handle that reads true once the stream has sent its last frame.
    pub fn finished_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.finished)
    }
}

impl Body for UploadBody {
    type Data = Bytes;
    type Error = CoreError;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, CoreError>>> {
        let this = self.get_mut();
        loop {
            match std::mem::replace(&mut this.state, StreamState::Ready) {
                StreamState::Ready => {
                    let Some(segment) = this.segments.pop_front() else {
                        this.finished.store(true, Ordering::Release);
                        return Poll::Ready(None);
                    };
                    match segment {
                        Segment::Bytes(bytes) => {
                            return Poll::Ready(Some(Ok(Frame::data(Bytes::from(bytes)))));
                        }
                        Segment::File { path, size } => {
                            this.state = StreamState::Opening {
                                future: Box::pin(File::open(path.clone())),
                                path,
                                size,
                            };
                        }
                    }
                }
                StreamState::Opening {
                    mut future,
                    path,
                    size,
                } => match future.as_mut().poll(cx) {
                    Poll::Pending => {
                        this.state = StreamState::Opening { future, path, size };
                        return Poll::Pending;
                    }
                    Poll::Ready(Ok(file)) => {
                        this.state = StreamState::Reading {
                            file,
                            path,
                            remaining: size,
                        };
                    }
                    Poll::Ready(Err(error)) => {
                        return Poll::Ready(Some(Err(io_error(&path, &error))));
                    }
                },
                StreamState::Reading {
                    mut file,
                    path,
                    remaining,
                } => {
                    if remaining == 0 {
                        continue;
                    }
                    let wanted = remaining.min(CHUNK_SIZE);
                    let mut chunk = vec![0; usize::try_from(wanted).unwrap_or(usize::MAX)];
                    let mut buffer = ReadBuf::new(&mut chunk);
                    match Pin::new(&mut file).poll_read(cx, &mut buffer) {
                        Poll::Pending => {
                            this.state = StreamState::Reading {
                                file,
                                path,
                                remaining,
                            };
                            return Poll::Pending;
                        }
                        Poll::Ready(Err(error)) => {
                            return Poll::Ready(Some(Err(io_error(&path, &error))));
                        }
                        Poll::Ready(Ok(())) => {
                            let filled = buffer.filled().len();
                            if filled == 0 {
                                // The file is shorter than the planned length.
                                return Poll::Ready(Some(Err(error::upload_changed(
                                    &path.display().to_string(),
                                ))));
                            }
                            chunk.truncate(filled);
                            this.state = StreamState::Reading {
                                file,
                                path,
                                remaining: remaining - filled as u64,
                            };
                            return Poll::Ready(Some(Ok(Frame::data(Bytes::from(chunk)))));
                        }
                    }
                }
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        // `hyper` never polls an empty body, so the stream reports its end here.
        let finished = self.segments.is_empty() && matches!(self.state, StreamState::Ready);
        if finished {
            self.finished.store(true, Ordering::Release);
        }
        finished
    }

    fn size_hint(&self) -> SizeHint {
        // An empty body has no length header, so it reports no size.
        if self.length == 0 {
            SizeHint::default()
        } else {
            SizeHint::with_exact(self.length)
        }
    }
}

fn io_error(path: &Path, error: &io::Error) -> CoreError {
    CoreError::io(path, error)
}

impl BodyPlan {
    /// Creates a new stream of this body. Each redirect step uses a new stream.
    pub fn stream(&self) -> UploadBody {
        UploadBody::new(self.segments(), self.length())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use apiman_core::yaml::parse::parse;

    use super::*;

    fn node(text: &str) -> Node {
        parse(text, Path::new("body.yml")).unwrap().node
    }

    fn plan(text: &str) -> Result<BodyPlan, CoreError> {
        let scope = FileScope::new(None, &[]);
        BodyPlan::from_node(Some(&node(text)), &scope, None)
    }

    fn bytes_of(plan: &BodyPlan) -> Vec<u8> {
        plan.segments()
            .into_iter()
            .flat_map(|segment| match segment {
                Segment::Bytes(bytes) => bytes,
                Segment::File { .. } => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn missing_body_is_empty() {
        let scope = FileScope::new(None, &[]);
        let plan = BodyPlan::from_node(None, &scope, None).unwrap();
        assert_eq!(plan, BodyPlan::Empty);
        assert_eq!(plan.length(), 0);
        assert_eq!(plan.content_type(), None);
    }

    #[test]
    fn raw_bodies_use_their_default_content_type() {
        for (kind, content_type) in [
            ("json", "application/json"),
            ("xml", "application/xml"),
            ("text", "text/plain"),
            ("sparql", "application/sparql-query"),
        ] {
            let plan = plan(&format!("type: {kind}\ndata: hello\n")).unwrap();
            assert_eq!(plan.content_type().as_deref(), Some(content_type));
            assert_eq!(plan.length(), 5);
        }
    }

    #[test]
    fn form_fields_are_encoded_and_disabled_fields_are_skipped() {
        let plan = plan(
            "type: form-urlencoded\ndata:\n  - name: a b\n    value: x&y\n  - name: off\n    value: z\n    disabled: true\n",
        )
        .unwrap();
        assert_eq!(bytes_of(&plan), b"a+b=x%26y");
        assert_eq!(
            plan.content_type().as_deref(),
            Some("application/x-www-form-urlencoded")
        );
    }

    #[test]
    fn variant_selection_takes_the_selected_or_first_variant() {
        let text = "- title: one\n  body:\n    type: text\n    data: first\n- title: two\n  selected: true\n  body:\n    type: text\n    data: second\n";
        assert_eq!(bytes_of(&plan(text).unwrap()), b"second");
        let text = "- title: one\n  body:\n    type: text\n    data: first\n- title: two\n  body:\n    type: text\n    data: second\n";
        assert_eq!(bytes_of(&plan(text).unwrap()), b"first");
    }

    #[test]
    fn unsupported_and_invalid_bodies_are_rejected() {
        assert_eq!(
            plan("type: yaml\ndata: x\n").unwrap_err().key(),
            "error.http.unsupported_body"
        );
        assert_eq!(
            plan("data: x\n").unwrap_err().key(),
            "error.http.invalid_field"
        );
        assert_eq!(
            plan("type: json\ndata:\n  nested: 1\n").unwrap_err().key(),
            "error.http.invalid_field"
        );
    }

    #[test]
    fn multipart_text_parts_have_exact_length() {
        let boundary = "b0";
        let parts = vec![Part::Text {
            name: "field".to_owned(),
            value: "hi".to_owned(),
            content_type: None,
        }];
        let plan = BodyPlan::Multipart {
            boundary: boundary.to_owned(),
            parts,
        };
        let expected =
            "--b0\r\nContent-Disposition: form-data; name=\"field\"\r\n\r\nhi\r\n--b0--\r\n";
        assert_eq!(bytes_of(&plan), expected.as_bytes());
        assert_eq!(plan.length(), expected.len() as u64);
        assert_eq!(
            plan.content_type().as_deref(),
            Some("multipart/form-data; boundary=b0")
        );
    }

    #[test]
    fn multipart_names_escape_quotes_and_line_breaks() {
        assert_eq!(escape("a\"b\r\nc"), "a%22b%0D%0Ac");
    }

    #[test]
    fn multipart_file_parts_stream_the_file_with_its_length() {
        let base = tempfile::tempdir().unwrap();
        let file = base.path().join("doc.txt");
        fs::write(&file, b"12345").unwrap();
        let scope = FileScope::new(None, &[base.path().to_path_buf()]);
        let body = node(&format!(
            "type: multipart-form\ndata:\n  - name: upload\n    type: file\n    value: {}\n",
            file.display()
        ));
        let plan = BodyPlan::from_node(Some(&body), &scope, Some("xyz")).unwrap();
        let header_bytes = bytes_of(&plan).len() as u64;
        assert_eq!(plan.length(), header_bytes + 5);
        let file_pieces = plan
            .segments()
            .iter()
            .filter(|segment| matches!(segment, Segment::File { size: 5, .. }))
            .count();
        assert_eq!(file_pieces, 1);
        let text = String::from_utf8(bytes_of(&plan)).unwrap();
        assert!(text.contains("filename=\"doc.txt\""));
        assert!(text.contains("Content-Type: application/octet-stream"));
        assert!(text.ends_with("--xyz--\r\n"));
    }

    #[test]
    fn file_body_uses_the_file_content_type() {
        let base = tempfile::tempdir().unwrap();
        let file = base.path().join("a.bin");
        fs::write(&file, b"abc").unwrap();
        let scope = FileScope::new(None, &[base.path().to_path_buf()]);
        let body = node(&format!(
            "type: file\ndata:\n  - filePath: {}\n    contentType: image/png\n    selected: true\n",
            file.display()
        ));
        let plan = BodyPlan::from_node(Some(&body), &scope, None).unwrap();
        assert_eq!(plan.length(), 3);
        assert_eq!(plan.content_type().as_deref(), Some("image/png"));
    }

    #[test]
    fn generated_boundaries_differ() {
        assert_ne!(generate_boundary(), generate_boundary());
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    /// Reads every frame of a stream and returns the data bytes.
    async fn collect(body: &mut UploadBody) -> Result<(Vec<u8>, usize), CoreError> {
        let mut data = Vec::new();
        let mut frames = 0;
        while let Some(frame) = std::future::poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx)).await
        {
            let frame = frame?;
            frames += 1;
            if let Some(bytes) = frame.data_ref() {
                data.extend_from_slice(bytes);
            }
        }
        Ok((data, frames))
    }

    #[test]
    fn stream_sends_the_file_in_chunks_with_the_exact_bytes() {
        let base = tempfile::tempdir().unwrap();
        let file = base.path().join("big.bin");
        let content: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(&file, &content).unwrap();
        let scope = FileScope::new(None, &[base.path().to_path_buf()]);
        let plan = BodyPlan::File {
            file: scope.open_upload(&file).unwrap(),
            content_type: DEFAULT_FILE_TYPE.to_owned(),
        };
        let mut body = plan.stream();
        let (data, frames) = run(collect(&mut body)).unwrap();
        assert_eq!(data, content);
        assert!(frames > 1, "{frames} frame");
        assert_eq!(data.len() as u64, plan.length());
    }

    #[test]
    fn a_shorter_file_gives_upload_changed() {
        let base = tempfile::tempdir().unwrap();
        let file = base.path().join("short.bin");
        fs::write(&file, b"12345").unwrap();
        let plan = BodyPlan::File {
            file: UploadFile {
                path: file,
                size: 10,
            },
            content_type: DEFAULT_FILE_TYPE.to_owned(),
        };
        let mut body = plan.stream();
        let error = run(collect(&mut body)).unwrap_err();
        assert_eq!(error.key(), "error.http.upload_changed");
    }

    #[test]
    fn a_bytes_body_streams_in_one_frame() {
        let plan = BodyPlan::Bytes {
            bytes: b"hello".to_vec(),
            content_type: "text/plain",
        };
        let mut body = plan.stream();
        assert_eq!(body.size_hint().exact(), Some(5));
        let (data, frames) = run(collect(&mut body)).unwrap();
        assert_eq!((data.as_slice(), frames), (&b"hello"[..], 1));
    }
}
