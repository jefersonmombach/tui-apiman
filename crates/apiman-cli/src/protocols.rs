//! The protocols that the cargo features enable. Only this file names a protocol crate (FR-004).

use apiman_engine::registry::ExecutorRegistry;

/// The executors of the enabled protocols.
pub fn registry() -> ExecutorRegistry {
    #[cfg_attr(not(feature = "http"), expect(unused_mut))]
    let mut registry = ExecutorRegistry::new();
    #[cfg(feature = "http")]
    {
        use std::sync::Arc;

        use apiman_proto_http::{HttpExecutor, HttpUiDescriptor};

        // The registry only fails for a duplicate protocol, and this list has none.
        let _ = registry.register_with_descriptor(
            Arc::new(HttpExecutor::new()),
            Arc::new(HttpUiDescriptor::new()),
        );
    }
    registry
}

#[cfg(test)]
mod tests {
    use apiman_core::protocol::ProtocolKind;

    #[test]
    fn the_http_feature_registers_one_http_executor() {
        let registry = super::registry();
        let http = registry.executor(&ProtocolKind::HTTP).is_ok();
        assert_eq!(http, cfg!(feature = "http"));
    }
}
