//! Executor registry.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use apiman_core::protocol::{ProtocolExecutor, ProtocolKind, ProtocolUiDescriptor};

use crate::error::EngineError;

struct Registration {
    executor: Arc<dyn ProtocolExecutor>,
    descriptor: Option<Arc<dyn ProtocolUiDescriptor>>,
}

/// Maps each protocol to one executor and an optional descriptor.
#[derive(Default)]
pub struct ExecutorRegistry {
    registrations: HashMap<ProtocolKind, Registration>,
}

impl ExecutorRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an executor for its protocol.
    pub fn register(&mut self, executor: Arc<dyn ProtocolExecutor>) -> Result<(), EngineError> {
        self.insert(executor, None)
    }

    /// Adds an executor and the descriptor of its protocol.
    pub fn register_with_descriptor(
        &mut self,
        executor: Arc<dyn ProtocolExecutor>,
        descriptor: Arc<dyn ProtocolUiDescriptor>,
    ) -> Result<(), EngineError> {
        self.insert(executor, Some(descriptor))
    }

    fn insert(
        &mut self,
        executor: Arc<dyn ProtocolExecutor>,
        descriptor: Option<Arc<dyn ProtocolUiDescriptor>>,
    ) -> Result<(), EngineError> {
        match self.registrations.entry(executor.kind()) {
            Entry::Occupied(entry) => Err(EngineError::DuplicateProtocol {
                protocol: entry.key().to_string(),
            }),
            Entry::Vacant(entry) => {
                entry.insert(Registration {
                    executor,
                    descriptor,
                });
                Ok(())
            }
        }
    }

    /// The executor of a protocol.
    pub fn executor(&self, kind: &ProtocolKind) -> Result<&Arc<dyn ProtocolExecutor>, EngineError> {
        self.registrations
            .get(kind)
            .map(|registration| &registration.executor)
            .ok_or_else(|| EngineError::UnregisteredProtocol {
                protocol: kind.to_string(),
            })
    }

    /// The descriptor of a protocol, if one exists.
    pub fn descriptor(&self, kind: &ProtocolKind) -> Option<&Arc<dyn ProtocolUiDescriptor>> {
        self.registrations.get(kind)?.descriptor.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use apiman_core::error::CoreError;
    use apiman_core::protocol::{BoxFuture, ExecutionContext};
    use apiman_core::request::RequestModel;
    use apiman_core::response::ResponseModel;

    use super::*;

    struct Idle;

    impl ProtocolExecutor for Idle {
        fn kind(&self) -> ProtocolKind {
            ProtocolKind::HTTP
        }

        fn execute<'a>(
            &'a self,
            _: &'a RequestModel,
            _: &'a ExecutionContext,
        ) -> BoxFuture<'a, Result<ResponseModel, CoreError>> {
            Box::pin(std::future::pending())
        }
    }

    #[test]
    fn keeps_the_first_registration() {
        let mut registry = ExecutorRegistry::new();
        registry.register(Arc::new(Idle)).unwrap();
        let error = registry.register(Arc::new(Idle)).unwrap_err();
        assert_eq!(error.key(), "error.engine.duplicate_protocol");
        assert!(registry.executor(&ProtocolKind::HTTP).is_ok());
        assert!(registry.descriptor(&ProtocolKind::HTTP).is_none());
    }
}
