//! The scripted agent task suite (`DECISIONS.md`, "ECS Phase 4 gate, task suite and showcase, steps 10
//! and 11"): a real MCP client over loopback against a running scene, doing what an agent at the wheel
//! does: find and inspect; preview, commit with approval and undo; watch and pause; and being refused
//! where it should be. The scene steps every frame and the service serves after its steps, as a game
//! would; a scripted person approves from the "game window" when asked.
#![cfg(not(target_arch = "wasm32"))]

use engine_ecs::query::Query;
use engine_ecs::schedule::{Phase, Phases};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_ecs_agent::{
    AgentConfig, McpConfig, McpServer, Service, register_reads, register_snapshots, register_time,
    register_tx, register_watch,
};
use engine_platform::timing::Clock;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos {
    x: f32,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Coins(u32);

fn drift(mut walkers: Query<&mut Pos>) {
    walkers.for_each(|p| p.x += 1.0);
}

/// Real time, so approvals time out by the clock as they would in a game.
struct Wall(std::time::Instant);
impl Clock for Wall {
    fn now_ns(&self) -> u64 {
        u64::try_from(self.0.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

fn post(addr: SocketAddr, headers: &[(&str, &str)], body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\n",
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
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body.to_owned())
}

/// A 2026-07-28 client named `who`, with or without elicitation.
struct Client {
    addr: SocketAddr,
    auth: String,
    meta: String,
    next: u64,
}

impl Client {
    fn new(addr: SocketAddr, token: &str, who: &str, elicits: bool) -> Client {
        let capabilities = if elicits {
            r#"{"elicitation":{}}"#
        } else {
            "{}"
        };
        Client {
            addr,
            auth: format!("Bearer {token}"),
            meta: format!(
                r#""_meta":{{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{capabilities},"io.modelcontextprotocol/clientInfo":{{"name":"{who}","version":"1"}}}}"#
            ),
            next: 0,
        }
    }

    /// Calls a tool; `extra` adds members to the params, such as a retry's inputResponses.
    fn call(&mut self, tool: &str, arguments: &str, extra: &str) -> String {
        self.next += 1;
        let body = format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"{tool}","arguments":{arguments},{extra}{}}}}}"#,
            self.next, self.meta
        );
        let (status, answer) = post(
            self.addr,
            &[
                ("Authorization", self.auth.as_str()),
                ("MCP-Protocol-Version", "2026-07-28"),
            ],
            &body,
        );
        assert_eq!(status, 200, "{answer}");
        answer
    }
}

/// A tool reply's result, without the JSON-RPC envelope: two replies always differ in their
/// request ids, so comparing whole replies says nothing about what they hold.
fn structured(reply: &str) -> &str {
    let at = reply
        .find(r#""structuredContent":"#)
        .unwrap_or_else(|| panic!("no structured result: {reply}"));
    &reply[at..]
}

/// The scene, its service and server; runs the client on its own thread while this one steps the scene,
/// serves, and plays the person: approving whatever waits when `approve` is set.
fn run(client: impl FnOnce(SocketAddr, String, Arc<AtomicBool>) + Send + 'static) -> Service {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    world.register::<Coins>().unwrap();
    for i in 0..500 {
        world.spawn((Pos { x: i as f32 }, Coins(i % 7)));
    }
    let mut phases = Phases::new();
    phases.add(Phase::Physics, drift);
    phases.build(&mut world).unwrap();
    let mut service = Service::new(AgentConfig {
        approval_timeout_ns: 2_000_000_000,
        ..AgentConfig::default()
    });
    register_reads(&mut service);
    register_watch(&mut service);
    register_snapshots(&mut service);
    register_tx(&mut service);
    register_time(&mut service);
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
    let approve = Arc::new(AtomicBool::new(false));
    let person = Arc::clone(&approve);
    let token = service.token();
    let thread = std::thread::spawn(move || client(addr, token, person));
    let clock = Wall(std::time::Instant::now());
    let handle = service.handle();
    while !thread.is_finished() {
        if !service.is_paused() || service.take_step() {
            phases.run_step(&mut world);
        }
        service.serve_phases(&mut world, &phases, &clock);
        if approve.load(Ordering::Relaxed) {
            for waiting in handle.approvals() {
                handle.approve(waiting.id, false);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    thread.join().unwrap();
    server.stop();
    service
}

#[test]
fn find_and_inspect() {
    run(|addr, token, _| {
        let mut agent = Client::new(addr, &token, "inspector", false);
        assert!(
            agent
                .call("schema.list", "{}", "")
                .contains(r#"\"name\":\"Coins\""#)
        );
        let page = agent.call(
            "world.query",
            r#"{"query":"Pos, Coins","fields":["Coins"],"page":50}"#,
            "",
        );
        assert!(
            page.contains(r#"\"total\":500"#) && page.contains(r#"\"next\":\"50\""#),
            "{page}"
        );
        let next = agent.call(
            "world.query",
            r#"{"query":"Pos, Coins","fields":["Coins"],"page":50,"cursor":"50"}"#,
            "",
        );
        assert!(next.contains(r#"\"next\":\"100\""#), "{next}");
        assert!(
            agent
                .call("entity.get", r#"{"entity":"3v0"}"#, "")
                .contains(r#"\"Coins\":3"#)
        );
        assert!(agent.call("systems.graph", "{}", "").contains("drift"));
        assert!(
            agent
                .call("profile.capture", "{}", "")
                .contains("occupancy")
        );
    });
}

#[test]
fn preview_commit_with_approval_both_ways_and_undo() {
    run(|addr, token, person| {
        let mut agent = Client::new(addr, &token, "editor", true);
        let edits = r#"{"edits":[{"op":"set_field","entity":"0v0","path":"Coins.0","value":99},{"op":"spawn","components":{"Coins":1}}]}"#;
        let preview = agent.call("tx.preview", edits, "");
        assert!(preview.contains("\\\"to\\\":99"), "{preview}");
        assert!(
            agent
                .call("entity.get", r#"{"entity":"0v0"}"#, "")
                .contains(r#"\"Coins\":0"#)
        );
        // By chat: the commit comes back input_required; the retry approves it.
        let asked = agent.call("tx.commit", edits, "");
        assert!(
            asked.contains(r#""resultType":"input_required""#),
            "{asked}"
        );
        let state = asked
            .split_once(r#""requestState":""#)
            .and_then(|(_, r)| r.split_once('"'))
            .map(|(s, _)| s.to_owned())
            .unwrap();
        let done = agent.call(
            "tx.commit",
            edits,
            &format!(r#""inputResponses":{{"approval":{{"action":"accept","content":{{"decision":"approve"}}}}}},"requestState":"{state}","#),
        );
        assert!(done.contains(r#"\"tx\":0"#), "{done}");
        assert!(
            agent
                .call("entity.get", r#"{"entity":"0v0"}"#, "")
                .contains(r#"\"Coins\":99"#)
        );
        assert!(
            agent
                .call("tx.undo", "{}", "")
                .contains(r#"input_required"#)
        );
        // By the game window: a client without elicitation waits, and the person approves.
        person.store(true, Ordering::Relaxed);
        let mut plain = Client::new(addr, &token, "plain", false);
        assert!(plain.call("tx.commit", edits, "").contains(r#"\"tx\":1"#));
        assert!(plain.call("tx.undo", "{}", "").contains(r#"\"undone\":1"#));
        let journal = plain.call("tx.journal", "{}", "");
        assert!(
            journal.contains(r#"\"who\":\"plain\""#) && journal.contains(r#"\"who\":\"editor\""#),
            "{journal}"
        );
    });
}

#[test]
fn watch_while_running_and_pause_and_step() {
    run(|addr, token, person| {
        person.store(true, Ordering::Relaxed);
        let mut agent = Client::new(addr, &token, "watcher", false);
        let opened = agent.call("world.watch", r#"{"query":"Pos","fields":["Pos.x"]}"#, "");
        assert!(opened.contains(r#"\"watch\":0"#), "{opened}");
        std::thread::sleep(std::time::Duration::from_millis(50));
        let poll = agent.call("world.watch.poll", r#"{"watch":0}"#, "");
        assert!(
            poll.contains(r#"\"changed\":[{"#),
            "the scene moved: {poll}"
        );
        assert!(
            agent
                .call("time.pause", "{}", "")
                .contains(r#"\"paused\":true"#)
        );
        let before = agent.call("entity.get", r#"{"entity":"0v0"}"#, "");
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(
            structured(&agent.call("entity.get", r#"{"entity":"0v0"}"#, "")),
            structured(&before),
            "paused"
        );
        assert!(
            agent
                .call("time.step", r#"{"count":3}"#, "")
                .contains(r#"\"steps_owed\":3"#)
        );
        std::thread::sleep(std::time::Duration::from_millis(30));
        let after = agent.call("entity.get", r#"{"entity":"0v0"}"#, "");
        assert_ne!(structured(&after), structured(&before), "three steps ran");
        assert!(
            agent
                .call("time.pause", r#"{"paused":false}"#, "")
                .contains(r#"\"paused\":false"#)
        );
    });
}

#[test]
fn refusals_where_they_should_be() {
    let service = run(|addr, token, person| {
        let (status, _) = post(
            addr,
            &[("Authorization", "Bearer nope")],
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        );
        assert_eq!(status, 401);
        let mut agent = Client::new(addr, &token, "refused", false);
        let edits = r#"{"edits":[{"op":"set_field","entity":"0v0","path":"Coins.0","value":5}]}"#;
        // Nobody answers: timed out after the test's 2 s.
        let late = agent.call("tx.commit", edits, "");
        assert!(
            late.contains(r#""isError":true"#) && late.contains("in 2 s"),
            "{late}"
        );
        person.store(true, Ordering::Relaxed);
        let fine = agent.call("tx.commit", edits, "");
        assert!(fine.contains(r#""isError":false"#), "{fine}");
    });
    // The budget log has a row a frame, with its header.
    let log = service.budget_log_csv();
    assert!(log.starts_with("frame,served,waiting,used_ns,over_budget_ns\n"));
    assert!(log.lines().count() > 2);
}
