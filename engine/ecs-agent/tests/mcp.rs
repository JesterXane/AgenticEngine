//! The MCP server over real loopback HTTP (`DECISIONS.md`, "ECS MCP transport, Phase 4 step 9"): the
//! token, the origin check, 2026-07-28 discovery and calls, the legacy handshake and sessions, and an
//! approval put to the chat by elicitation, answered by the client's retry.
#![cfg(not(target_arch = "wasm32"))]

use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_ecs_agent::{AgentConfig, McpConfig, McpServer, Service, register_reads, register_tx};
use engine_platform::timing::Clock;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos {
    x: f32,
}

struct Still;
impl Clock for Still {
    fn now_ns(&self) -> u64 {
        0
    }
}

/// One HTTP exchange: the status, the headers (lower-case names) and the body.
fn http(
    addr: SocketAddr,
    method: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, Vec<(String, String)>, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut request = format!(
        "{method} /mcp HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        request.push_str(&format!("{k}: {v}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    (status, headers, body.to_owned())
}

/// A service and world with the read and transaction tools, its server on a free port, and a client
/// run on another thread while this one serves frames until the client is done.
fn with_server(client: impl FnOnce(SocketAddr, String) + Send + 'static) {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    world.spawn((Pos { x: 1.0 },));
    let mut service = Service::new(AgentConfig::default());
    register_reads(&mut service);
    register_tx(&mut service);
    let server = McpServer::start(
        &service,
        McpConfig {
            addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            ..McpConfig::default()
        },
    )
    .unwrap();
    let addr: SocketAddr = server
        .url()
        .trim_start_matches("http://")
        .trim_end_matches("/mcp")
        .parse()
        .unwrap();
    let token = service.token();
    let thread = std::thread::spawn(move || client(addr, token));
    while !thread.is_finished() {
        service.serve(&mut world, &Still);
        // The game window's part: approve whatever waits, after the client has had its chance.
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    thread.join().unwrap();
    server.stop();
}

const CURRENT_META: &str = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{"elicitation":{}},"io.modelcontextprotocol/clientInfo":{"name":"tester","version":"1"}}"#;

#[test]
fn the_token_and_origin_guard_every_request() {
    with_server(|addr, token| {
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        assert_eq!(http(addr, "POST", &[], body).0, 401);
        assert_eq!(
            http(addr, "POST", &[("Authorization", "Bearer wrong")], body).0,
            401
        );
        let auth = format!("Bearer {token}");
        assert_eq!(
            http(
                addr,
                "POST",
                &[("Authorization", &auth), ("Origin", "http://evil.example")],
                body
            )
            .0,
            403
        );
        assert_eq!(http(addr, "GET", &[("Authorization", &auth)], "").0, 405);
    });
}

#[test]
fn a_current_client_discovers_lists_and_calls_tools() {
    with_server(|addr, token| {
        let auth = format!("Bearer {token}");
        let headers = [
            ("Authorization", auth.as_str()),
            ("MCP-Protocol-Version", "2026-07-28"),
        ];
        let (status, _, body) = http(
            addr,
            "POST",
            &headers,
            &format!(
                r#"{{"jsonrpc":"2.0","id":"d","method":"server/discover","params":{{{CURRENT_META}}}}}"#
            ),
        );
        assert_eq!(status, 200);
        assert!(
            body.contains(r#""supportedVersions":["2026-07-28","2025-11-25","2025-06-18"]"#),
            "{body}"
        );
        let (_, _, body) = http(
            addr,
            "POST",
            &headers,
            &format!(
                r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{{{CURRENT_META}}}}}"#
            ),
        );
        assert!(
            body.contains(r#"{"name":"tx.commit","description":"#),
            "{body}"
        );
        let (_, _, body) = http(
            addr,
            "POST",
            &headers,
            &format!(
                r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"entity.get","arguments":{{"entity":"0v0"}},{CURRENT_META}}}}}"#
            ),
        );
        assert!(body.contains(r#""resultType":"complete""#), "{body}");
        assert!(body.contains(r#""isError":false"#), "{body}");
        assert!(
            body.contains(r#""structuredContent":{"entity":"0v0""#),
            "{body}"
        );
        // A tool's own failure is a result with isError, not a protocol error.
        let (_, _, body) = http(
            addr,
            "POST",
            &headers,
            &format!(
                r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"entity.get","arguments":{{"entity":"9v9"}},{CURRENT_META}}}}}"#
            ),
        );
        assert!(body.contains(r#""isError":true"#), "{body}");
        let (_, _, body) = http(
            addr,
            "POST",
            &headers,
            &format!(
                r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"nope","arguments":{{}},{CURRENT_META}}}}}"#
            ),
        );
        assert!(body.contains(r#""code":-32602"#), "{body}");
        // A version header that disagrees with _meta is refused.
        let (status, _, body) = http(
            addr,
            "POST",
            &[
                ("Authorization", auth.as_str()),
                ("MCP-Protocol-Version", "2025-11-25"),
            ],
            &format!(
                r#"{{"jsonrpc":"2.0","id":6,"method":"tools/list","params":{{{CURRENT_META}}}}}"#
            ),
        );
        assert_eq!(status, 400);
        assert!(body.contains("-32020"), "{body}");
    });
}

#[test]
fn a_legacy_client_initializes_and_carries_its_session() {
    with_server(|addr, token| {
        let auth = format!("Bearer {token}");
        let (status, headers, body) = http(
            addr,
            "POST",
            &[("Authorization", &auth)],
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"old","version":"1"}}}"#,
        );
        assert_eq!(status, 200);
        assert!(body.contains(r#""protocolVersion":"2025-06-18""#), "{body}");
        let session = headers
            .iter()
            .find(|(k, _)| k == "mcp-session-id")
            .map(|(_, v)| v.clone())
            .unwrap();
        // An unknown version is answered with the newest legacy one.
        let (_, _, body) = http(
            addr,
            "POST",
            &[("Authorization", &auth)],
            r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01","capabilities":{},"clientInfo":{"name":"older","version":"1"}}}"#,
        );
        assert!(body.contains(r#""protocolVersion":"2025-11-25""#), "{body}");
        let with = [
            ("Authorization", auth.as_str()),
            ("MCP-Session-Id", session.as_str()),
        ];
        assert_eq!(
            http(
                addr,
                "POST",
                &with,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )
            .0,
            202
        );
        let (_, _, body) = http(
            addr,
            "POST",
            &with,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"schema.list","arguments":{}}}"#,
        );
        assert!(body.contains(r#""content":[{"type":"text""#), "{body}");
        assert!(!body.contains("resultType"), "{body}");
        assert_eq!(
            http(
                addr,
                "POST",
                &[("Authorization", &auth)],
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#
            )
            .0,
            400
        );
        assert_eq!(
            http(
                addr,
                "POST",
                &[
                    ("Authorization", auth.as_str()),
                    ("MCP-Session-Id", "made-up")
                ],
                r#"{"jsonrpc":"2.0","id":5,"method":"tools/list"}"#
            )
            .0,
            404
        );
        assert_eq!(http(addr, "DELETE", &with, "").0, 200);
        assert_eq!(
            http(
                addr,
                "POST",
                &with,
                r#"{"jsonrpc":"2.0","id":6,"method":"ping"}"#
            )
            .0,
            404
        );
    });
}

#[test]
fn a_write_is_put_to_the_chat_and_the_retry_gets_its_result() {
    with_server(|addr, token| {
        let auth = format!("Bearer {token}");
        let headers = [
            ("Authorization", auth.as_str()),
            ("MCP-Protocol-Version", "2026-07-28"),
        ];
        let commit = r#""name":"tx.commit","arguments":{"edits":[{"op":"set_field","entity":"0v0","path":"Pos.x","value":5}]}"#;
        let (_, _, body) = http(
            addr,
            "POST",
            &headers,
            &format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{{commit},{CURRENT_META}}}}}"#
            ),
        );
        assert!(body.contains(r#""resultType":"input_required""#), "{body}");
        assert!(body.contains(r#""method":"elicitation/create""#), "{body}");
        assert!(
            body.contains("tester asks to tx.commit: 1 component changes"),
            "{body}"
        );
        let state = body
            .split_once(r#""requestState":""#)
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(s, _)| s.to_owned())
            .unwrap();
        // A forged requestState is refused.
        let (_, _, forged) = http(
            addr,
            "POST",
            &headers,
            &format!(
                r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{{commit},"inputResponses":{{"approval":{{"action":"accept","content":{{"decision":"approve"}}}}}},"requestState":"0.0000",{CURRENT_META}}}}}"#
            ),
        );
        assert!(forged.contains("-32602"), "{forged}");
        let (_, _, body) = http(
            addr,
            "POST",
            &headers,
            &format!(
                r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{{commit},"inputResponses":{{"approval":{{"action":"accept","content":{{"decision":"approve"}}}}}},"requestState":"{state}",{CURRENT_META}}}}}"#
            ),
        );
        assert!(body.contains(r#""resultType":"complete""#), "{body}");
        assert!(
            body.contains(r#"\"tx\":0"#) || body.contains(r#""tx":0"#),
            "{body}"
        );
        assert!(body.contains(r#""isError":false"#), "{body}");
    });
}
