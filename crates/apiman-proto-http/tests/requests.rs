//! SC-005, SC-006, and SC-016: request methods, payloads, and connections.

mod support;

use apiman_proto_http::HttpExecutor;
use support::{Canned, block_on, request, send, start};

#[test]
fn a_get_request_reaches_the_mock_server() {
    block_on(async {
        let mock = start(|_| Canned::new(200, "hello")).await;
        let executor = HttpExecutor::new();
        let text = format!("method: GET\nurl: {}\n", mock.url("/hello?x=1"));
        let response = send(&executor, &request(&text)).await.unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body.bytes(), Some(&b"hello"[..]));
        let seen = mock.requests();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].method, "GET");
        assert_eq!(seen[0].target, "/hello?x=1");
        assert_eq!(
            seen[0]
                .header("user-agent")
                .map(|v| v.starts_with("tui-apiman/")),
            Some(true)
        );
    });
}
