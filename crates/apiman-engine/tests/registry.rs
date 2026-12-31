//! User Story 2: a new protocol needs no edits in `apiman-core`.

mod support;

use std::sync::Arc;

use apiman_core::protocol::{
    EditorHint, ExecutionContext, FieldDescriptor, FieldKind, ProtocolExecutor, ProtocolKind,
    ProtocolUiDescriptor, TabDescriptor,
};
use apiman_core::request::RequestModel;
use apiman_core::response::DEFAULT_RAM_LIMIT;
use apiman_core::yaml::Node;
use apiman_engine::registry::ExecutorRegistry;

use support::{FakeExecutor, Reply};

struct FakeDescriptor {
    tabs: Vec<TabDescriptor>,
}

impl ProtocolUiDescriptor for FakeDescriptor {
    fn kind(&self) -> ProtocolKind {
        custom()
    }

    fn label_key(&self) -> &'static str {
        "protocol.fake"
    }

    fn tabs(&self) -> &[TabDescriptor] {
        &self.tabs
    }
}

fn custom() -> ProtocolKind {
    ProtocolKind::new("fake-mq").unwrap()
}

fn descriptor() -> Arc<FakeDescriptor> {
    Arc::new(FakeDescriptor {
        tabs: vec![TabDescriptor {
            id: "message",
            label_key: "tab.message",
            fields: vec![FieldDescriptor {
                payload_path: "message.data",
                label_key: "field.data",
                kind: FieldKind::MultilineText,
                editor: EditorHint {
                    content_type: "json",
                },
                secret: false,
                visible_when: None,
                clear_path: None,
                entry_choice: None,
            }],
        }],
    })
}

fn context() -> ExecutionContext {
    ExecutionContext {
        ram_limit: DEFAULT_RAM_LIMIT,
        temp_dir: None,
        collection_root: None,
    }
}

#[tokio::test]
async fn a_custom_protocol_registers_and_runs() {
    let reply = Reply::Response {
        status: 7,
        headers: Vec::new(),
        body: b"ok".to_vec(),
    };
    let executor = FakeExecutor::new(custom(), [reply]);
    let sent = executor.sent();
    let mut registry = ExecutorRegistry::new();
    registry
        .register_with_descriptor(Arc::new(executor), descriptor())
        .unwrap();

    let request = RequestModel::new("publish", custom());
    let context = context();
    let response = registry
        .executor(&custom())
        .unwrap()
        .execute(&request, &context)
        .await
        .unwrap();

    assert_eq!(response.status, 7);
    assert_eq!(response.body.bytes(), Some(&b"ok"[..]));
    assert_eq!(*sent.lock().unwrap(), [request]);
}

#[test]
fn the_descriptor_gives_metadata() {
    let mut registry = ExecutorRegistry::new();
    registry
        .register_with_descriptor(Arc::new(FakeExecutor::new(custom(), [])), descriptor())
        .unwrap();
    let found = registry.descriptor(&custom()).unwrap();
    assert_eq!(found.label_key(), "protocol.fake");
    assert_eq!(found.tabs()[0].fields[0].payload_path, "message.data");
}

#[test]
fn a_second_registration_fails() {
    let mut registry = ExecutorRegistry::new();
    let executor = || -> Arc<dyn ProtocolExecutor> { Arc::new(FakeExecutor::new(custom(), [])) };
    registry.register(executor()).unwrap();
    let error = registry.register(executor()).unwrap_err();
    assert_eq!(error.key(), "error.engine.duplicate_protocol");
    assert_eq!(error.args(), vec![("protocol", "fake-mq".to_owned())]);
}

#[test]
fn a_missing_kind_is_an_error() {
    let registry = ExecutorRegistry::new();
    let error = registry.executor(&ProtocolKind::GRPC).err().unwrap();
    assert_eq!(error.key(), "error.engine.unregistered_protocol");
    assert!(registry.descriptor(&ProtocolKind::GRPC).is_none());
}

#[tokio::test]
async fn unsupported_authentication_is_not_sent() {
    let executor = FakeExecutor::new(custom(), []);
    let sent = executor.sent();
    let mut request = RequestModel::new("publish", custom());
    request.payload.insert_ordered(
        "auth",
        Node::Mapping(vec![("type".to_owned(), Node::plain("digest"))]),
        &[],
    );
    let error = executor.execute(&request, &context()).await.unwrap_err();
    assert_eq!(error.key(), "error.fake.unsupported_auth");
    assert!(sent.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_fake_executor_can_wait_without_an_end() {
    let executor = FakeExecutor::new(custom(), [Reply::Hang]);
    let request = RequestModel::new("publish", custom());
    let context = context();
    let wait = std::time::Duration::from_secs(3600);
    let result = tokio::time::timeout(wait, executor.execute(&request, &context)).await;
    assert!(result.is_err());
}

struct NamedDescriptor(ProtocolKind);

impl ProtocolUiDescriptor for NamedDescriptor {
    fn kind(&self) -> ProtocolKind {
        self.0.clone()
    }

    fn label_key(&self) -> &'static str {
        "protocol.named"
    }

    fn tabs(&self) -> &[TabDescriptor] {
        &[]
    }
}

#[test]
fn descriptors_are_sorted_and_only_listed_when_present() {
    let mut registry = ExecutorRegistry::new();
    for name in ["zeta-mq", "alpha-mq"] {
        let kind = ProtocolKind::new(name).unwrap();
        registry
            .register_with_descriptor(
                Arc::new(FakeExecutor::new(kind.clone(), [])),
                Arc::new(NamedDescriptor(kind)),
            )
            .unwrap();
    }
    registry
        .register(Arc::new(FakeExecutor::new(ProtocolKind::GRPC, [])))
        .unwrap();

    let kinds: Vec<String> = registry
        .descriptors()
        .iter()
        .map(|descriptor| descriptor.kind().to_string())
        .collect();
    assert_eq!(kinds, ["alpha-mq", "zeta-mq"]);
}
