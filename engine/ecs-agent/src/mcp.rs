//! The MCP server (`DECISIONS.md`, "ECS MCP transport, Phase 4 step 9"): the Streamable HTTP transport
//! on 127.0.0.1, written on `std::net` with the ECS's own JSON, native dev builds only. Each service
//! operation is a tool. Every request needs `Authorization: Bearer <token>` with this run's token.
//!
//! It speaks MCP 2026-07-28, where each request carries its version in `_meta` and there are no
//! sessions (https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning.md), and the
//! legacy revisions, which start with `initialize` and carry `MCP-Session-Id`
//! (https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle.md,
//! https://modelcontextprotocol.io/specification/2025-11-25/basic/transports.md). Each request gets one
//! `application/json` answer; GET is refused with 405, which both revisions allow.
//!
//! A write that waits for approval is put to a 2026-07-28 client that declares elicitation as an
//! `input_required` result carrying an `elicitation/create` form
//! (https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/mrtr.md). The game window
//! shows the same approval, and whichever answers first decides; the client's retry gets the result.
//! Other clients' writes wait on the game window.

use crate::access::random_token;
use crate::{AgentError, Handle, Service, SessionId, Ticket};
use engine_ecs::json::{self, Json, quote};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The port the server listens on unless told otherwise.
pub const DEFAULT_PORT: u16 = 7447;
/// The current revision.
pub const CURRENT: &str = "2026-07-28";
/// The legacy revisions it speaks, newest first; 2025-06-18 is answered as 2025-11-25 is.
pub const LEGACY: [&str; 2] = ["2025-11-25", "2025-06-18"];
/// How long a tool call watches for its request to need approval before it just waits.
const NOTICE: Duration = Duration::from_millis(500);
/// Headers past this many bytes are refused.
const HEADER_LIMIT: usize = 64 * 1024;

/// Where the server listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpConfig {
    pub addr: SocketAddr,
    /// The one endpoint's path.
    pub path: String,
}

impl Default for McpConfig {
    /// 127.0.0.1 on [`DEFAULT_PORT`], at `/mcp`.
    fn default() -> McpConfig {
        McpConfig {
            addr: SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT)),
            path: "/mcp".to_owned(),
        }
    }
}

/// A tool as `tools/list` gives it.
#[derive(Clone, Debug)]
struct Tool {
    name: String,
    description: &'static str,
    schema: &'static str,
}

/// What every connection's thread shares.
struct State {
    handle: Handle,
    token: String,
    path: String,
    tools: Vec<Tool>,
    /// Legacy sessions: the `MCP-Session-Id` minted at `initialize`, and the agent session it opened.
    legacy: Mutex<BTreeMap<String, SessionId>>,
    /// 2026-07-28 clients, which have no session, each by its name, with the agent session opened for it.
    clients: Mutex<BTreeMap<String, SessionId>>,
    /// Calls put to a client's chat for approval: the approval's id, its ticket, and when it was asked.
    elicited: Mutex<BTreeMap<u64, (Ticket, Instant)>>,
}

/// A running server; stops when dropped or with [`McpServer::stop`].
pub struct McpServer {
    url: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for McpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpServer").field("url", &self.url).finish()
    }
}

impl McpServer {
    /// Starts serving a service's operations as tools. An error, such as the port being taken, leaves
    /// the game to run on without the server.
    pub fn start(service: &Service, config: McpConfig) -> std::io::Result<McpServer> {
        let listener = TcpListener::bind(config.addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let url = format!("http://{addr}{}", config.path);
        let tools = service
            .ops()
            .into_iter()
            .map(|name| {
                let (description, schema) = crate::tools::describe(&name);
                Tool {
                    name,
                    description,
                    schema,
                }
            })
            .collect();
        let state = Arc::new(State {
            handle: service.handle(),
            token: service.token(),
            path: config.path,
            tools,
            legacy: Mutex::default(),
            clients: Mutex::default(),
            elicited: Mutex::default(),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let state = Arc::clone(&state);
                        std::thread::spawn(move || {
                            let _ = connection(stream, &state);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        });
        Ok(McpServer {
            url,
            stop,
            thread: Some(thread),
        })
    }

    /// Where agents reach it.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Writes `{"url", "token"}` to a file in the user's temp folder, readable only by them where the
    /// OS allows, for an agent's MCP config to point at; returns its path.
    pub fn write_token_file(&self, service: &Service) -> std::io::Result<std::path::PathBuf> {
        service.write_token_file(Some(&self.url))
    }

    /// Stops accepting connections; calls already running finish.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.halt();
    }
}

/// One HTTP request.
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// One HTTP response.
struct Response {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: String,
}

impl Response {
    fn empty(status: u16) -> Response {
        Response {
            status,
            headers: Vec::new(),
            body: String::new(),
        }
    }

    fn json(status: u16, body: String) -> Response {
        Response {
            status,
            headers: vec![("Content-Type", "application/json".to_owned())],
            body,
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Content Too Large",
        _ => "Error",
    }
}

fn read_request(stream: &mut TcpStream, body_limit: usize) -> Result<Request, u16> {
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|_| 400u16)?;
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        if raw.len() > HEADER_LIMIT {
            return Err(413);
        }
        match stream.read(&mut byte) {
            Ok(1) => raw.push(byte[0]),
            _ => return Err(400),
        }
    }
    let head = String::from_utf8(raw).map_err(|_| 400u16)?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path) = (
        first.next().unwrap_or("").to_owned(),
        first.next().unwrap_or("").to_owned(),
    );
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .map(|(_, v)| v.parse::<usize>().map_err(|_| 400u16))
        .transpose()?;
    let body = match (method.as_str(), length) {
        ("POST", None) => return Err(411),
        (_, Some(n)) if n > body_limit => return Err(413),
        (_, Some(n)) => {
            let mut body = vec![0u8; n];
            stream.read_exact(&mut body).map_err(|_| 400u16)?;
            String::from_utf8(body).map_err(|_| 400u16)?
        }
        (_, None) => String::new(),
    };
    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

fn write_response(stream: &mut TcpStream, response: &Response) -> std::io::Result<()> {
    let mut out = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        reason(response.status),
        response.body.len()
    );
    for (k, v) in &response.headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    out.push_str(&response.body);
    stream.write_all(out.as_bytes())
}

/// One connection: one request, one response.
fn connection(mut stream: TcpStream, state: &State) -> std::io::Result<()> {
    let limit = 1 << 20;
    let response = match read_request(&mut stream, limit + 4096) {
        Ok(request) => handle_request(&request, state),
        Err(status) => Response::empty(status),
    };
    write_response(&mut stream, &response)
}

/// Whether an `Origin` header, if any, is this machine: the spec asks servers to validate it
/// (https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http.md).
fn origin_ok(request: &Request) -> bool {
    match request.header("origin") {
        None => true,
        Some(origin) => ["http://127.0.0.1", "http://localhost", "http://[::1]"]
            .iter()
            .any(|local| {
                origin == *local
                    || origin
                        .strip_prefix(local)
                        .is_some_and(|rest| rest.starts_with(':'))
            }),
    }
}

/// A JSON-RPC error answer.
fn rpc_error(status: u16, id: &str, code: i64, message: &str) -> Response {
    Response::json(
        status,
        format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":{code},\"message\":{}}}}}",
            quote(message)
        ),
    )
}

/// A JSON-RPC result answer.
fn rpc_result(id: &str, result: &str) -> Response {
    Response::json(
        200,
        format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{result}}}"),
    )
}

fn handle_request(request: &Request, state: &State) -> Response {
    if !origin_ok(request) {
        return Response::empty(403);
    }
    if request.path != state.path {
        return Response::empty(404);
    }
    if request.header("authorization") != Some(format!("Bearer {}", state.token).as_str()) {
        let mut response = Response::empty(401);
        response
            .headers
            .push(("WWW-Authenticate", "Bearer".to_owned()));
        return response;
    }
    match request.method.as_str() {
        "POST" => {}
        "DELETE" => {
            // A legacy session's end.
            let Some(id) = request.header("mcp-session-id") else {
                return Response::empty(405);
            };
            let ended = lock(&state.legacy).remove(id);
            return match ended {
                Some(session) => {
                    state.handle.close_session(session);
                    Response::empty(200)
                }
                None => Response::empty(404),
            };
        }
        _ => return Response::empty(405),
    }
    let Ok(message) = json::parse(&request.body) else {
        return rpc_error(400, "null", -32700, "the body isn't JSON");
    };
    let Some(method) = message.get("method").and_then(Json::as_str) else {
        return rpc_error(400, "null", -32600, "a request names a method");
    };
    let params = message
        .get("params")
        .cloned()
        .unwrap_or(Json::Object(Vec::new()));
    let meta = params.get("_meta");
    let meta_version = meta
        .and_then(|m| m.get("io.modelcontextprotocol/protocolVersion"))
        .and_then(Json::as_str);
    let header_version = request.header("mcp-protocol-version");
    let current = meta_version == Some(CURRENT) || header_version == Some(CURRENT);
    if let (Some(a), Some(b)) = (meta_version, header_version)
        && a != b
    {
        return rpc_error(400, "null", -32020, "the version header and _meta disagree");
    }
    let Some(id) = message.get("id").map(Json::to_text) else {
        // A notification, such as notifications/initialized.
        return Response::empty(202);
    };
    if current {
        let who = meta
            .and_then(|m| m.get("io.modelcontextprotocol/clientInfo"))
            .and_then(|c| c.get("name"))
            .and_then(Json::as_str)
            .unwrap_or("agent")
            .to_owned();
        let elicits = meta
            .and_then(|m| m.get("io.modelcontextprotocol/clientCapabilities"))
            .and_then(|c| c.get("elicitation"))
            .is_some();
        let session = {
            let mut clients = lock(&state.clients);
            match clients.get(&who) {
                Some(s) => *s,
                None => match state.handle.open_session(&state.token, &who) {
                    Ok(s) => {
                        clients.insert(who.clone(), s);
                        s
                    }
                    Err(e) => return rpc_error(400, &id, -32600, &e.to_string()),
                },
            }
        };
        return match method {
            "server/discover" => rpc_result(
                &id,
                &format!(
                    "{{\"resultType\":\"complete\",\"supportedVersions\":[\"{CURRENT}\",\"{}\",\"{}\"],\"capabilities\":{{\"tools\":{{}}}},\"instructions\":{},\"ttlMs\":60000,\"cacheScope\":\"private\",\"_meta\":{{\"io.modelcontextprotocol/serverInfo\":{{\"name\":\"agenticengine\",\"version\":\"{}\"}}}}}}",
                    LEGACY[0],
                    LEGACY[1],
                    quote(INSTRUCTIONS),
                    env!("CARGO_PKG_VERSION")
                ),
            ),
            "ping" => rpc_result(&id, "{\"resultType\":\"complete\"}"),
            "tools/list" => rpc_result(
                &id,
                &format!(
                    "{{\"resultType\":\"complete\",\"tools\":{}}}",
                    tools_json(state)
                ),
            ),
            "tools/call" => call(state, session, &id, &params, true, elicits),
            _ => rpc_error(404, &id, -32601, &format!("no method `{method}`")),
        };
    }
    // Legacy: a session from `initialize`, carried in `MCP-Session-Id`.
    if method == "initialize" {
        let asked = params
            .get("protocolVersion")
            .and_then(Json::as_str)
            .unwrap_or(LEGACY[0]);
        // The spec answers an unsupported version with one it supports, its latest.
        let version = if LEGACY.contains(&asked) {
            asked
        } else {
            LEGACY[0]
        };
        let who = params
            .get("clientInfo")
            .and_then(|c| c.get("name"))
            .and_then(Json::as_str)
            .unwrap_or("agent");
        let session = match state.handle.open_session(&state.token, who) {
            Ok(s) => s,
            Err(e) => return rpc_error(400, &id, -32600, &e.to_string()),
        };
        let minted = random_token();
        lock(&state.legacy).insert(minted.clone(), session);
        let mut response = rpc_result(
            &id,
            &format!(
                "{{\"protocolVersion\":\"{version}\",\"capabilities\":{{\"tools\":{{\"listChanged\":false}}}},\"serverInfo\":{{\"name\":\"agenticengine\",\"version\":\"{}\"}},\"instructions\":{}}}",
                env!("CARGO_PKG_VERSION"),
                quote(INSTRUCTIONS)
            ),
        );
        response.headers.push(("MCP-Session-Id", minted));
        return response;
    }
    let Some(session_id) = request.header("mcp-session-id") else {
        return rpc_error(400, &id, -32600, "a session starts with `initialize`");
    };
    let Some(session) = lock(&state.legacy).get(session_id).copied() else {
        return Response::empty(404);
    };
    match method {
        "ping" => rpc_result(&id, "{}"),
        "tools/list" => rpc_result(&id, &format!("{{\"tools\":{}}}", tools_json(state))),
        "tools/call" => call(state, session, &id, &params, false, false),
        _ => rpc_error(200, &id, -32601, &format!("no method `{method}`")),
    }
}

/// What the server tells an agent about itself.
const INSTRUCTIONS: &str = "The running AgenticEngine game. Read freely (schema.list, world.query, entity.get, systems.graph); preview edits with tx.preview; tx.commit applies them once the person approves, and tx.undo reverts them.";

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn tools_json(state: &State) -> String {
    let tools: Vec<String> = state
        .tools
        .iter()
        .map(|t| {
            format!(
                "{{\"name\":{},\"description\":{},\"inputSchema\":{}}}",
                quote(&t.name),
                quote(t.description),
                t.schema
            )
        })
        .collect();
    format!("[{}]", tools.join(","))
}

/// A tool's result: its text, the JSON as structured content when it's an object, and whether it's an
/// error.
fn tool_result(answer: Result<String, AgentError>, current: bool) -> String {
    let complete = if current {
        "\"resultType\":\"complete\","
    } else {
        ""
    };
    match answer {
        Ok(text) => {
            let structured = if text.starts_with('{') {
                format!(",\"structuredContent\":{text}")
            } else {
                String::new()
            };
            format!(
                "{{{complete}\"content\":[{{\"type\":\"text\",\"text\":{}}}]{structured},\"isError\":false}}",
                quote(&text)
            )
        }
        Err(error) => format!(
            "{{{complete}\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"isError\":true}}",
            quote(&error.to_string())
        ),
    }
}

/// The signature on a `requestState`, which the spec says to treat as attacker-controlled: a hash of
/// the run's token and the approval's id.
fn sign(token: &str, approval: u64) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    token.hash(&mut hasher);
    approval.hash(&mut hasher);
    format!("{approval}.{:016x}", hasher.finish())
}

fn call(
    state: &State,
    session: SessionId,
    id: &str,
    params: &Json,
    current: bool,
    elicits: bool,
) -> Response {
    let Some(name) = params.get("name").and_then(Json::as_str) else {
        return rpc_error(400, id, -32602, "`name` names the tool");
    };
    if !state.tools.iter().any(|t| t.name == name) {
        return rpc_error(200, id, -32602, &format!("Unknown tool: {name}"));
    }
    // A retry answering an approval put to the chat.
    if current && let Some(responses) = params.get("inputResponses") {
        let Some(signed) = params.get("requestState").and_then(Json::as_str) else {
            return rpc_error(400, id, -32602, "a retry carries its requestState");
        };
        let Some(approval) = signed
            .split_once('.')
            .and_then(|(n, _)| n.parse::<u64>().ok())
            .filter(|n| sign(&state.token, *n) == signed)
        else {
            return rpc_error(
                400,
                id,
                -32602,
                "the requestState isn't one this server gave",
            );
        };
        let answer = responses.get("approval");
        let action = answer
            .and_then(|a| a.get("action"))
            .and_then(Json::as_str)
            .unwrap_or("cancel");
        let decision = answer
            .and_then(|a| a.get("content"))
            .and_then(|c| c.get("decision"))
            .and_then(Json::as_str)
            .unwrap_or("deny");
        // If the game window answered first, the approval is gone and these do nothing.
        match (action, decision) {
            ("accept", "approve") => {
                state.handle.approve(approval, false);
            }
            ("accept", "allow this session") => {
                state.handle.approve(approval, true);
            }
            _ => {
                state.handle.deny(approval);
            }
        }
        let Some((ticket, _)) = lock(&state.elicited).remove(&approval) else {
            return rpc_error(400, id, -32602, "that approval was already answered");
        };
        return rpc_result(id, &tool_result(ticket.wait(), current));
    }
    let arguments = params
        .get("arguments")
        .map_or_else(|| "{}".to_owned(), Json::to_text);
    let ticket = state.handle.send_as(session, name, &arguments);
    if current && elicits {
        // Watch briefly for the call to need approval, and put it to the chat if it does.
        let began = Instant::now();
        while began.elapsed() < NOTICE {
            if let Some(answer) = ticket.try_take() {
                return rpc_result(id, &tool_result(answer, current));
            }
            let waiting = state
                .handle
                .approvals()
                .into_iter()
                .filter(|a| a.session == session && a.op == name)
                .rfind(|a| !lock(&state.elicited).contains_key(&a.id));
            if let Some(approval) = waiting {
                let signed = sign(&state.token, approval.id);
                let message = approval.summary.clone();
                lock(&state.elicited).insert(approval.id, (ticket, Instant::now()));
                return rpc_result(
                    id,
                    &format!(
                        "{{\"resultType\":\"input_required\",\"inputRequests\":{{\"approval\":{{\"method\":\"elicitation/create\",\"params\":{{\"mode\":\"form\",\"message\":{},\"requestedSchema\":{{\"type\":\"object\",\"properties\":{{\"decision\":{{\"type\":\"string\",\"enum\":[\"approve\",\"allow this session\",\"deny\"]}}}},\"required\":[\"decision\"]}}}}}}}},\"requestState\":{}}}",
                        quote(&message),
                        quote(&signed)
                    ),
                );
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    // Drop chat approvals nobody retried, long after the game's own timeout refused them.
    lock(&state.elicited).retain(|_, (_, asked)| asked.elapsed() < Duration::from_secs(300));
    rpc_result(id, &tool_result(ticket.wait(), current))
}
