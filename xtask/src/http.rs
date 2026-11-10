//! A small HTTP/1.1 client over `std::net`, for the asset pipeline's calls to ComfyUI on this
//! machine (track G, M15 wave 2; `DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q19: our own HTTP/1.1 client over Rust's standard networking, not `curl`).
//!
//! It does what those calls need and no more: plain `http://` to a host and port, `GET` and
//! `POST`, one request per connection (`Connection: close`), and a reply read by its
//! `Content-Length`, by chunks (`Transfer-Encoding: chunked`), or to the end of the connection.
//! No TLS, redirects, compression, keep-alive or proxies.
//!
//! How a reply is framed follows RFC 9112 (sections 6 and 7) as I know it; the RFC was not opened
//! for this change, so that is not confirmed. ComfyUI's recorded replies
//! (`engine/agent/tests/fixtures/comfy/`) all came with a `Content-Length`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

/// The most header bytes a reply may have.
const MAX_HEAD: usize = 64 * 1024;

/// The most body bytes a reply may have: far above any image or history, and a stop for a reply
/// that never ends.
const MAX_BODY: usize = 512 * 1024 * 1024;

/// A reply: its status, its `Content-Type` (empty if it had none) and its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl Reply {
    /// The body as text, with anything that isn't UTF-8 replaced.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Where requests go, and how long each step may take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    host: String,
    port: u16,
    /// For connecting, and for each read and write.
    pub timeout: Duration,
}

/// A request's bytes: the request line, `Host`, `Connection: close`, and for a body its type and
/// length.
pub fn request_bytes(
    method: &str,
    path: &str,
    host: &str,
    port: u16,
    body: Option<(&str, &[u8])>,
) -> Vec<u8> {
    let mut out =
        format!("{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n")
            .into_bytes();
    if let Some((content_type, bytes)) = body {
        out.extend_from_slice(
            format!(
                "Content-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
                bytes.len()
            )
            .as_bytes(),
        );
        out.extend_from_slice(bytes);
    } else {
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// One line of a reply's head, without its line end.
fn head_line<R: BufRead>(reader: &mut R, read: &mut usize) -> Result<String, String> {
    let mut line = Vec::new();
    let n = reader
        .by_ref()
        .take((MAX_HEAD - *read + 1) as u64)
        .read_until(b'\n', &mut line)
        .map_err(|e| format!("reading the reply's head: {e}"))?;
    *read += n;
    if *read > MAX_HEAD {
        return Err(format!("the reply's head is over {MAX_HEAD} bytes"));
    }
    if line.last() != Some(&b'\n') {
        return Err("the connection closed inside the reply's head".into());
    }
    line.pop();
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(String::from_utf8_lossy(&line).into_owned())
}

/// Exactly `len` bytes more of a body.
fn exact<R: BufRead>(reader: &mut R, len: usize, body: &mut Vec<u8>) -> Result<(), String> {
    if body.len() + len > MAX_BODY {
        return Err(format!("the reply's body is over {MAX_BODY} bytes"));
    }
    let start = body.len();
    body.resize(start + len, 0);
    reader.read_exact(&mut body[start..]).map_err(|e| {
        format!(
            "the connection closed before the reply's body was complete ({len} bytes expected): {e}"
        )
    })
}

/// A chunked body: each chunk is its size in hex (anything after `;` ignored), a line end, the
/// bytes and a line end; a size of 0 ends it, followed by trailer lines up to an empty one.
fn chunked<R: BufRead>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        let mut read = 0;
        let line = head_line(reader, &mut read)?;
        let size = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size, 16)
            .ok()
            .filter(|_| !size.is_empty() && size.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| format!("a chunk's size isn't hex: `{line}`"))?;
        if size == 0 {
            // Trailer lines, up to the empty line that ends the reply.
            loop {
                let mut read = 0;
                if head_line(reader, &mut read)?.is_empty() {
                    return Ok(body);
                }
            }
        }
        exact(reader, size, &mut body)?;
        let mut read = 0;
        if !head_line(reader, &mut read)?.is_empty() {
            return Err("a chunk isn't followed by a line end".into());
        }
    }
}

/// Reads one reply: its status line, its headers, then its body by whichever framing it names.
/// A coded body (such as gzip) is returned as it came; this client never asks for one.
pub fn read_reply<R: BufRead>(reader: &mut R) -> Result<Reply, String> {
    let mut read = 0;
    let status_line = head_line(reader, &mut read)?;
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    let status = parts
        .next()
        .filter(|code| code.len() == 3)
        .and_then(|code| code.parse::<u16>().ok())
        .filter(|_| version.starts_with("HTTP/1."))
        .ok_or_else(|| format!("not an HTTP/1 status line: `{status_line}`"))?;
    let mut content_type = String::new();
    let mut length = None;
    let mut is_chunked = false;
    loop {
        let line = head_line(reader, &mut read)?;
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(format!("a header without `:`: `{line}`"));
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-type" => content_type = value.to_string(),
            "content-length" => {
                length = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| format!("`Content-Length` isn't a number: `{value}`"))?,
                );
            }
            "transfer-encoding" => {
                is_chunked = value
                    .split(',')
                    .next_back()
                    .is_some_and(|last| last.trim().eq_ignore_ascii_case("chunked"));
            }
            _ => {}
        }
    }
    let body = if is_chunked {
        chunked(reader)?
    } else if let Some(length) = length {
        let mut body = Vec::new();
        exact(reader, length, &mut body)?;
        body
    } else {
        // No length given: the body is everything until the connection closes.
        let mut body = Vec::new();
        reader
            .by_ref()
            .take(MAX_BODY as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|e| format!("reading the reply's body: {e}"))?;
        if body.len() > MAX_BODY {
            return Err(format!("the reply's body is over {MAX_BODY} bytes"));
        }
        body
    };
    Ok(Reply {
        status,
        content_type,
        body,
    })
}

impl Client {
    /// A client for `base`, written `http://host` or `http://host:port`, with nothing after it
    /// but an optional `/`. The port is 80 when left out.
    pub fn new(base: &str) -> Result<Client, String> {
        let bad = || format!("`{base}` must be written http://host:port, with no path");
        let rest = base.strip_prefix("http://").ok_or_else(bad)?;
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
            return Err(bad());
        }
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, port.parse::<u16>().map_err(|_| bad())?),
            None => (rest, 80),
        };
        if host.is_empty() {
            return Err(bad());
        }
        Ok(Client {
            host: host.to_string(),
            port,
            timeout: Duration::from_secs(30),
        })
    }

    /// `http://host:port`, for messages.
    pub fn base(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    fn address(&self) -> Result<SocketAddr, String> {
        (self.host.as_str(), self.port)
            .to_socket_addrs()
            .map_err(|e| format!("{}: {e}", self.base()))?
            .next()
            .ok_or_else(|| format!("{}: the host has no address", self.base()))
    }

    /// Whether anything accepts a connection there.
    pub fn is_up(&self) -> bool {
        self.address()
            .is_ok_and(|address| TcpStream::connect_timeout(&address, self.timeout).is_ok())
    }

    fn send(&self, method: &str, path: &str, body: Option<(&str, &[u8])>) -> Result<Reply, String> {
        if !path.starts_with('/') || path.contains([' ', '\r', '\n']) {
            return Err(format!("`{path}` isn't a request path"));
        }
        let at = format!("{method} {}{path}", self.base());
        let fail = |what: &str, e: std::io::Error| format!("{at}: {what}: {e}");
        let mut stream = TcpStream::connect_timeout(&self.address()?, self.timeout)
            .map_err(|e| fail("couldn't connect", e))?;
        stream
            .set_read_timeout(Some(self.timeout))
            .and_then(|()| stream.set_write_timeout(Some(self.timeout)))
            .map_err(|e| fail("couldn't set a timeout", e))?;
        stream
            .write_all(&request_bytes(method, path, &self.host, self.port, body))
            .and_then(|()| stream.flush())
            .map_err(|e| fail("couldn't send the request", e))?;
        read_reply(&mut BufReader::new(stream)).map_err(|e| format!("{at}: {e}"))
    }

    pub fn get(&self, path: &str) -> Result<Reply, String> {
        self.send("GET", path, None)
    }

    pub fn post(&self, path: &str, content_type: &str, body: &[u8]) -> Result<Reply, String> {
        self.send("POST", path, Some((content_type, body)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn reply(bytes: &[u8]) -> Result<Reply, String> {
        read_reply(&mut BufReader::new(bytes))
    }

    /// A server on a free local port that answers each connection with `canned`, and hands back
    /// the request bytes it read from the first `requests` connections.
    fn fake_server(
        canned: &'static [u8],
        requests: usize,
    ) -> (u16, std::thread::JoinHandle<Vec<Vec<u8>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for stream in listener.incoming().flatten().take(requests) {
                let mut stream = stream;
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = Vec::new();
                let mut length = 0;
                loop {
                    let mut line = Vec::new();
                    // A client that connects and leaves gives no line at all.
                    let _ = reader.read_until(b'\n', &mut line);
                    let text = String::from_utf8_lossy(&line).to_ascii_lowercase();
                    if let Some(value) = text.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    let end = line == b"\r\n" || line.is_empty();
                    request.extend_from_slice(&line);
                    if end {
                        break;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                request.extend_from_slice(&body);
                seen.push(request);
                let _ = stream.write_all(canned);
                let _ = stream.flush();
            }
            seen
        });
        (port, handle)
    }

    #[test]
    fn a_base_is_a_host_and_a_port() {
        let client = Client::new("http://127.0.0.1:8188").unwrap();
        assert_eq!(client.base(), "http://127.0.0.1:8188");
        assert_eq!(Client::new("http://127.0.0.1:8188/").unwrap(), client);
        assert_eq!(
            Client::new("http://localhost").unwrap().base(),
            "http://localhost:80"
        );
        for bad in [
            "https://127.0.0.1:8188",
            "127.0.0.1:8188",
            "http://",
            "http://:8188",
            "http://127.0.0.1:port",
            "http://127.0.0.1:99999",
            "http://127.0.0.1:8188/prompt",
            "http://user@127.0.0.1:8188",
            "http://127.0.0.1:8188?x=1",
        ] {
            let error = Client::new(bad).unwrap_err();
            assert_eq!(
                error,
                format!("`{bad}` must be written http://host:port, with no path")
            );
        }
    }

    #[test]
    fn a_request_names_its_host_and_closes_the_connection() {
        assert_eq!(
            request_bytes("GET", "/history/abc", "127.0.0.1", 8188, None),
            b"GET /history/abc HTTP/1.1\r\nHost: 127.0.0.1:8188\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(
            request_bytes(
                "POST",
                "/prompt",
                "127.0.0.1",
                8188,
                Some(("application/json", b"{\"prompt\":{}}"))
            ),
            b"POST /prompt HTTP/1.1\r\nHost: 127.0.0.1:8188\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 13\r\n\r\n{\"prompt\":{}}"
        );
    }

    #[test]
    fn a_reply_is_read_by_its_content_length() {
        let read = reply(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: 2\r\nServer: test\r\n\r\n{}and more",
        )
        .unwrap();
        assert_eq!(
            read,
            Reply {
                status: 200,
                content_type: "application/json; charset=utf-8".into(),
                body: b"{}".to_vec(),
            }
        );
        assert_eq!(read.text(), "{}");
    }

    #[test]
    fn header_names_are_read_in_any_case_and_bare_line_feeds_end_lines() {
        let read =
            reply(b"HTTP/1.0 404 Not Found\ncontent-length:0\nCONTENT-TYPE:  text/plain \n\n")
                .unwrap();
        assert_eq!(
            read,
            Reply {
                status: 404,
                content_type: "text/plain".into(),
                body: Vec::new(),
            }
        );
    }

    #[test]
    fn a_chunked_reply_is_put_back_together() {
        let read = reply(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n6;note=1\r\npedia \r\nE\r\nin \r\n\r\nchunks.\r\n0\r\nTrailer: x\r\n\r\n",
        )
        .unwrap();
        assert_eq!(read.text(), "Wikipedia in \r\n\r\nchunks.");
        assert_eq!(read.content_type, "");
        // Chunked wins over a length when a reply gives both.
        let both = reply(
            b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\nTransfer-Encoding: gzip, Chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n",
        )
        .unwrap();
        assert_eq!(both.text(), "ok");
    }

    #[test]
    fn a_reply_with_no_length_runs_to_the_end_of_the_connection() {
        let read = reply(b"HTTP/1.1 500 Internal Server Error\r\n\r\nServer got itself in trouble")
            .unwrap();
        assert_eq!(read.status, 500);
        assert_eq!(read.text(), "Server got itself in trouble");
    }

    #[test]
    fn a_broken_reply_says_what_is_wrong() {
        let cases: [(&[u8], &str); 8] = [
            (b"", "the connection closed inside the reply's head"),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 2",
                "the connection closed inside the reply's head",
            ),
            (b"hello\r\n\r\n", "not an HTTP/1 status line: `hello`"),
            (
                b"HTTP/2 200\r\n\r\n",
                "not an HTTP/1 status line: `HTTP/2 200`",
            ),
            (
                b"HTTP/1.1 20 OK\r\n\r\n",
                "not an HTTP/1 status line: `HTTP/1.1 20 OK`",
            ),
            (
                b"HTTP/1.1 200 OK\r\nno colon here\r\n\r\n",
                "a header without `:`: `no colon here`",
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: many\r\n\r\n",
                "`Content-Length` isn't a number: `many`",
            ),
            (
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
                "a chunk's size isn't hex: `zz`",
            ),
        ];
        for (bytes, expected) in cases {
            assert_eq!(reply(bytes).unwrap_err(), expected);
        }
        let short = reply(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort").unwrap_err();
        assert!(
            short.starts_with(
                "the connection closed before the reply's body was complete (10 bytes expected)"
            ),
            "{short}"
        );
        let cut =
            reply(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab").unwrap_err();
        assert!(cut.starts_with("the connection closed before"), "{cut}");
        let glued =
            reply(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nabcd\r\n0\r\n\r\n")
                .unwrap_err();
        assert_eq!(glued, "a chunk isn't followed by a line end");
    }

    #[test]
    fn a_head_that_never_ends_is_refused() {
        let mut bytes = b"HTTP/1.1 200 OK\r\n".to_vec();
        bytes.extend(std::iter::repeat_n(b'a', MAX_HEAD + 10));
        assert_eq!(
            reply(&bytes).unwrap_err(),
            format!("the reply's head is over {MAX_HEAD} bytes")
        );
    }

    #[test]
    fn get_and_post_reach_a_local_server() {
        let canned = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 15\r\n\r\n{\"prompt_id\":1}";
        let (port, server) = fake_server(canned, 2);
        let client = Client::new(&format!("http://127.0.0.1:{port}")).unwrap();

        let got = client.get("/history/abc").unwrap();
        assert_eq!(
            (got.status, got.text().as_str()),
            (200, "{\"prompt_id\":1}")
        );
        let posted = client
            .post("/prompt", "application/json", b"{\"prompt\":{}}")
            .unwrap();
        assert_eq!(posted.content_type, "application/json");

        let seen = server.join().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(
            seen[0],
            request_bytes("GET", "/history/abc", "127.0.0.1", port, None)
        );
        assert!(seen[1].starts_with(b"POST /prompt HTTP/1.1\r\n"));
    }

    #[test]
    fn a_listener_is_seen_as_up() {
        // The connection waits in the listener's queue; nothing has to accept it.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = Client::new(&format!("http://127.0.0.1:{port}")).unwrap();
        assert!(client.is_up());
    }

    #[test]
    fn a_post_sends_its_body() {
        let canned = b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n";
        let (port, server) = fake_server(canned, 1);
        let client = Client::new(&format!("http://127.0.0.1:{port}")).unwrap();
        let reply = client
            .post("/prompt", "application/json", b"{\"prompt\":{}}")
            .unwrap();
        assert_eq!((reply.status, reply.body.len()), (400, 0));
        let seen = server.join().unwrap();
        assert_eq!(
            seen[0],
            request_bytes(
                "POST",
                "/prompt",
                "127.0.0.1",
                port,
                Some(("application/json", b"{\"prompt\":{}}"))
            )
        );
    }

    #[test]
    fn nothing_listening_is_an_error_that_names_the_request() {
        // Bind a port, then free it, so nothing is listening there.
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let mut client = Client::new(&format!("http://127.0.0.1:{port}")).unwrap();
        client.timeout = Duration::from_secs(2);
        assert!(!client.is_up());
        let error = client.get("/system_stats").unwrap_err();
        assert!(
            error.starts_with(&format!(
                "GET http://127.0.0.1:{port}/system_stats: couldn't connect: "
            )),
            "{error}"
        );
    }

    #[test]
    fn a_path_must_be_a_path() {
        let client = Client::new("http://127.0.0.1:1").unwrap();
        assert_eq!(
            client.get("history").unwrap_err(),
            "`history` isn't a request path"
        );
        assert_eq!(
            client.get("/a b").unwrap_err(),
            "`/a b` isn't a request path"
        );
        assert_eq!(
            client.get("/a\r\nHost: x").unwrap_err(),
            "`/a\r\nHost: x` isn't a request path"
        );
    }
}
