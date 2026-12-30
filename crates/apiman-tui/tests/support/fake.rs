//! A fake protocol for the tests of the editor. It has a descriptor with unusual fields, and an
//! executor that never runs a request. Its identifier is not a built-in protocol.

use std::sync::Arc;

use apiman_core::error::CoreError;
use apiman_core::protocol::{
    BoxFuture, EditorHint, EntryChoice, ExecutionContext, FieldCondition, FieldDescriptor,
    FieldKind, ProtocolExecutor, ProtocolKind, ProtocolUiDescriptor, TabDescriptor,
};
use apiman_core::request::RequestModel;
use apiman_core::response::ResponseModel;
use apiman_engine::registry::ExecutorRegistry;

pub fn kind() -> ProtocolKind {
    ProtocolKind::new("fake-one").unwrap()
}

/// The fields of the fake protocol. One field is secret, and one is shown only for a choice.
pub fn tabs() -> Vec<TabDescriptor> {
    vec![
        TabDescriptor {
            id: "main",
            label_key: "tui.tab.main",
            fields: vec![
                FieldDescriptor {
                    payload_path: "target",
                    label_key: "tui.field.target",
                    kind: FieldKind::Text,
                    editor: EditorHint {
                        content_type: "text",
                    },
                    secret: false,
                    visible_when: None,
                    clear_path: None,
                    entry_choice: None,
                },
                FieldDescriptor {
                    payload_path: "token",
                    label_key: "tui.field.token",
                    kind: FieldKind::Text,
                    editor: EditorHint {
                        content_type: "text",
                    },
                    secret: true,
                    visible_when: None,
                    clear_path: None,
                    entry_choice: None,
                },
                FieldDescriptor {
                    payload_path: "follow",
                    label_key: "tui.field.follow",
                    kind: FieldKind::Toggle,
                    editor: EditorHint {
                        content_type: "text",
                    },
                    secret: false,
                    visible_when: None,
                    clear_path: None,
                    entry_choice: None,
                },
                FieldDescriptor {
                    payload_path: "headers",
                    label_key: "tui.field.headers",
                    kind: FieldKind::KeyValueList,
                    editor: EditorHint {
                        content_type: "text",
                    },
                    secret: false,
                    visible_when: None,
                    clear_path: None,
                    entry_choice: Some(EntryChoice {
                        key: "kind",
                        options: &["alpha", "beta"],
                    }),
                },
            ],
        },
        TabDescriptor {
            id: "body",
            label_key: "tui.tab.body",
            fields: vec![
                FieldDescriptor {
                    payload_path: "mode",
                    label_key: "tui.field.mode",
                    kind: FieldKind::Choice {
                        options: &["none", "json", "text"],
                    },
                    editor: EditorHint {
                        content_type: "text",
                    },
                    secret: false,
                    visible_when: None,
                    clear_path: Some("payload"),
                    entry_choice: None,
                },
                FieldDescriptor {
                    payload_path: "payload",
                    label_key: "tui.field.payload",
                    kind: FieldKind::MultilineText,
                    editor: EditorHint {
                        content_type: "json",
                    },
                    secret: false,
                    visible_when: Some(FieldCondition {
                        payload_path: "mode",
                        values: &["json", "text"],
                    }),
                    clear_path: None,
                    entry_choice: None,
                },
            ],
        },
    ]
}

struct Descriptor {
    kind: ProtocolKind,
    tabs: Vec<TabDescriptor>,
}

impl ProtocolUiDescriptor for Descriptor {
    fn kind(&self) -> ProtocolKind {
        self.kind.clone()
    }

    fn label_key(&self) -> &'static str {
        "tui.protocol.fake"
    }

    fn tabs(&self) -> &[TabDescriptor] {
        &self.tabs
    }
}

struct Executor {
    kind: ProtocolKind,
}

impl ProtocolExecutor for Executor {
    fn kind(&self) -> ProtocolKind {
        self.kind.clone()
    }

    fn execute<'a>(
        &'a self,
        _request: &'a RequestModel,
        _context: &'a ExecutionContext,
    ) -> BoxFuture<'a, Result<ResponseModel, CoreError>> {
        Box::pin(std::future::ready(Err(CoreError::Protocol {
            key: "error.fake.not_run",
            args: Vec::new(),
        })))
    }
}

/// A registry with the fake protocol and its descriptor.
pub fn registry() -> ExecutorRegistry {
    registry_for(kind())
}

/// A registry with the fake descriptor under the given kind. A save writes only the built-in
/// protocols, so the save tests register the fake under the built-in kind.
pub fn registry_for(kind: ProtocolKind) -> ExecutorRegistry {
    let mut registry = ExecutorRegistry::new();
    registry
        .register_with_descriptor(
            Arc::new(Executor { kind: kind.clone() }),
            Arc::new(Descriptor { kind, tabs: tabs() }),
        )
        .unwrap();
    registry
}

/// A registry with the fake protocol and no descriptor.
pub fn registry_without_descriptor() -> ExecutorRegistry {
    let mut registry = ExecutorRegistry::new();
    registry
        .register(Arc::new(Executor { kind: kind() }))
        .unwrap();
    registry
}

/// The text of one request document, for a fake request with the given body mode.
pub fn request_text(mode: &str) -> String {
    format!(
        "info:\n  name: Fake\n  type: fake-one\n\nfake-one:\n  target: https://fake.test\n  token: secret-token\n  mode: {mode}\n  payload: body\n"
    )
}

/// The text of a request of a built-in kind, with the fake fields in its section.
pub fn request_text_as(protocol: &str, mode: &str) -> String {
    format!(
        "info:\n  name: Fake\n  type: {protocol}\n\n{protocol}:\n  method: GET\n  url: https://fake.test\n  target: https://fake.test\n  token: secret-token\n  mode: {mode}\n  payload: body\n"
    )
}
