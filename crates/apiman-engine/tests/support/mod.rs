//! A fake protocol executor for the engine tests.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use apiman_core::error::CoreError;
use apiman_core::protocol::{BoxFuture, ExecutionContext, ProtocolExecutor, ProtocolKind};
use apiman_core::request::RequestModel;
use apiman_core::response::{ResponseBodyWriter, ResponseModel};

/// The answer to one request.
pub enum Reply {
    Response {
        status: u32,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    /// The executor never completes.
    Hang,
}

/// Returns scripted replies in order and records each request that it sends.
pub struct FakeExecutor {
    kind: ProtocolKind,
    replies: Mutex<VecDeque<Reply>>,
    sent: Arc<Mutex<Vec<RequestModel>>>,
}

impl FakeExecutor {
    /// Without a scripted reply, the answer is status 200 with an empty body.
    pub fn new(kind: ProtocolKind, replies: impl IntoIterator<Item = Reply>) -> Self {
        Self {
            kind,
            replies: Mutex::new(replies.into_iter().collect()),
            sent: Arc::default(),
        }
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
            // The fake supports no authentication. It must not send such a request (FR-115).
            let auth = request
                .payload
                .get("auth")
                .and_then(|auth| auth.get("type"));
            if let Some(kind) = auth.and_then(|kind| kind.as_str()) {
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
                Some(Reply::Hang) => return std::future::pending().await,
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
