//! A fake protocol executor and a sample collection for the engine tests.

// Each test binary uses a part of this module.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::error::CoreError;
use apiman_core::protocol::{BoxFuture, ExecutionContext, ProtocolExecutor, ProtocolKind};
use apiman_core::request::RequestModel;
use apiman_core::response::{ResponseBodyWriter, ResponseModel};
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::runner::CollectionRunner;
use tempfile::TempDir;

/// The answer to one request.
pub enum Reply {
    Response {
        status: u32,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    /// The executor never completes.
    Hang,
    /// A protocol error with one `url` argument.
    Fail(String),
}

/// Counts the drops of the futures that never complete.
struct Dropped(Arc<AtomicUsize>);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// Returns scripted replies in order and records each request that it sends.
pub struct FakeExecutor {
    kind: ProtocolKind,
    replies: Mutex<VecDeque<Reply>>,
    sent: Arc<Mutex<Vec<RequestModel>>>,
    dropped: Arc<AtomicUsize>,
}

impl FakeExecutor {
    /// Without a scripted reply, the answer is status 200 with an empty body.
    pub fn new(kind: ProtocolKind, replies: impl IntoIterator<Item = Reply>) -> Self {
        Self {
            kind,
            replies: Mutex::new(replies.into_iter().collect()),
            sent: Arc::default(),
            dropped: Arc::default(),
        }
    }

    /// The number of waiting futures that the caller dropped.
    pub fn dropped(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.dropped)
    }

    /// The requests that the executor sent. The handle stays valid after registration.
    pub fn sent(&self) -> Arc<Mutex<Vec<RequestModel>>> {
        Arc::clone(&self.sent)
    }
}

impl ProtocolExecutor for FakeExecutor {
    fn kind(&self) -> ProtocolKind {
        self.kind.clone()
    }

    fn execute<'a>(
        &'a self,
        request: &'a RequestModel,
        context: &'a ExecutionContext,
    ) -> BoxFuture<'a, Result<ResponseModel, CoreError>> {
        Box::pin(async move {
            // The fake supports bearer tokens only. It must not send other types (FR-115).
            let auth = request
                .payload
                .get("auth")
                .and_then(|auth| auth.get("type"));
            if let Some(kind) = auth.and_then(|kind| kind.as_str())
                && kind != "bearer"
            {
                return Err(CoreError::Protocol {
                    key: "error.fake.unsupported_auth",
                    args: vec![("type", kind.to_owned())],
                });
            }
            self.sent.lock().unwrap().push(request.clone());
            let reply = self.replies.lock().unwrap().pop_front();
            let (status, headers, bytes) = match reply {
                Some(Reply::Response {
                    status,
                    headers,
                    body,
                }) => (status, headers, body),
                Some(Reply::Hang) => {
                    let _guard = Dropped(Arc::clone(&self.dropped));
                    return std::future::pending().await;
                }
                Some(Reply::Fail(url)) => {
                    return Err(CoreError::Protocol {
                        key: "error.fake.failed",
                        args: vec![("url", url)],
                    });
                }
                None => (200, Vec::new(), Vec::new()),
            };
            let mut writer =
                ResponseBodyWriter::new(context.ram_limit, context.temp_dir.as_deref());
            writer.write_chunk(&bytes)?;
            Ok(ResponseModel::new(
                status,
                headers,
                Duration::from_millis(1),
                writer.finish()?,
            ))
        })
    }
}

/// A reply with a JSON body.
pub fn reply(status: u32, body: &str) -> Reply {
    Reply::Response {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }
}

/// A runner with one fake HTTP executor, and the requests that it sends.
pub fn runner(
    replies: impl IntoIterator<Item = Reply>,
) -> (CollectionRunner, Arc<Mutex<Vec<RequestModel>>>) {
    let executor = FakeExecutor::new(ProtocolKind::HTTP, replies);
    let sent = executor.sent();
    let mut registry = ExecutorRegistry::new();
    registry.register(Arc::new(executor)).unwrap();
    (CollectionRunner::new(Arc::new(registry)), sent)
}

pub fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// An HTTP request file. `rest` follows the `http` section.
pub fn request(name: &str, seq: u32, rest: &str) -> String {
    format!("info:\n  name: {name}\n  type: http\n  seq: {seq}\nhttp:\n  url: u\n{rest}")
}

pub fn scan(root: &Path) -> Collection {
    Collection::scan(root, &PathAccess::default()).unwrap()
}

/// A collection with a login step, a step that uses the token, and a nested folder.
pub fn sample_collection() -> TempDir {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write(
        root,
        "opencollection.yml",
        r#"opencollection: 1.0.0
info:
  name: Sample
request:
  headers:
    - {name: X-Level, value: collection}
    - {name: X-Collection, value: "yes"}
  auth: {type: bearer, token: "{{token}}"}
  variables:
    - {name: base, value: "http://collection"}
    - {name: token, value: none}
  settings:
    http: {timeout: 7000, maxRedirects: 2}
"#,
    );
    write(
        root,
        "login.yml",
        r#"info: {name: Login, type: http, seq: 1}
http:
  method: POST
  url: "{{base}}/login"
  body: {type: json, data: '{"user": "{{user}}"}'}
runtime:
  assertions:
    - {expression: res.status, operator: eq, value: "200"}
  actions:
    - type: set-variable
      phase: after-response
      selector: {expression: res.body.token, method: jsonq}
      variable: {name: token, scope: runtime}
"#,
    );
    write(
        root,
        "profile.yml",
        r#"info: {name: Profile, type: http, seq: 2}
http:
  method: GET
  url: "{{base}}/me/{{DOTENV_ID}}"
  headers:
    - {name: x-level, value: request}
  auth: inherit
"#,
    );
    write(
        root,
        "nested/folder.yml",
        r#"info: {name: Nested, seq: 3}
request:
  headers:
    - {name: X-LEVEL, value: folder}
  variables:
    - {name: base, value: "http://folder"}
  settings:
    http: {maxRedirects: 1}
"#,
    );
    write(
        root,
        "nested/item.yml",
        r#"info: {name: Item, type: http, seq: 1}
http:
  url: "{{base}}/item"
"#,
    );
    write(
        root,
        "environments/test.yml",
        "name: test\nvariables:\n  - {name: user, value: ada}\n",
    );
    write(root, ".env", "DOTENV_ID=4242\n");
    directory
}
