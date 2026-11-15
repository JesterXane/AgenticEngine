//! The itch.io page's Wasm download bar, checked in headless Chrome (track G, M16;
//! `DECISIONS.md`, "Track G wave 1, the builders' questions": a headless Chrome test serves the
//! page from a local server and checks the bar reaches 100%).
//!
//! [`serve`] is a small static HTTP/1.1 server over `std::net` for the upload's files (no new
//! dependency). [`check_page`] loads the page (the look test's with `?look`, a game's with no
//! query) in the pinned Chrome for Testing with `--dump-dom` and reads the bar's `data-progress` from the page it prints. That `--virtual-time-budget`
//! keeps Chrome waiting for the page's fetch before it prints is my reading of Chrome's flag; it
//! is not confirmed.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;

/// How long, in virtual milliseconds, Chrome lets the page run before printing it.
pub const VIRTUAL_TIME_MS: u32 = 30_000;

/// The media type a file is served with: the Wasm must be `application/wasm` for
/// `WebAssembly.instantiateStreaming` (MDN).
pub fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "pck" => "application/octet-stream",
        _ => "application/octet-stream",
    }
}

/// The file a request path names: the path without its query, `/` as `index.html`.
pub fn requested_name(target: &str) -> String {
    let path = target.split(['?', '#']).next().unwrap_or("");
    let name = path.trim_start_matches('/');
    if name.is_empty() {
        "index.html".into()
    } else {
        name.into()
    }
}

/// The bar's progress (0 to 100) in a printed page: the `data-progress` of `id="loader"`.
pub fn bar_progress(dom: &str) -> Option<u32> {
    let at = dom.find(r#"id="loader""#)?;
    let tag_end = dom[at..].find('>')? + at;
    let tag = &dom[at..tag_end];
    let key = r#"data-progress=""#;
    let start = tag.find(key)? + key.len();
    let end = tag[start..].find('"')? + start;
    tag[start..end].parse().ok()
}

/// Chrome's arguments for printing `url` once it has loaded.
pub fn chrome_args(url: &str) -> Vec<String> {
    vec![
        "--headless=new".into(),
        "--no-first-run".into(),
        "--disable-gpu-sandbox".into(),
        format!("--virtual-time-budget={VIRTUAL_TIME_MS}"),
        "--dump-dom".into(),
        url.into(),
    ]
}

/// A server for `files` (published name, source path) on a free local port, answering in a
/// background thread until the process ends. Returns the port.
pub fn serve(files: Vec<(String, PathBuf)>) -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = answer(stream, &files);
        }
    });
    Ok(port)
}

fn answer(mut stream: TcpStream, files: &[(String, PathBuf)]) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    // The headers aren't needed; read them off.
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }
    let target = request.split(' ').nth(1).unwrap_or("/");
    let name = requested_name(target);
    let found = files
        .iter()
        .find(|(n, _)| *n == name)
        .and_then(|(_, path)| std::fs::read(path).ok());
    let (status, kind, body) = match found {
        Some(body) => ("200 OK", content_type(&name), body),
        None => ("404 Not Found", "text/plain", b"not found".to_vec()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)?;
    stream.flush()
}

/// The query the look test's start page is opened with, to start the look test.
pub const LOOK_TEST_QUERY: &str = "?look";

/// The local server's page URL with the page's `query`: empty for none, with or without its `?`.
pub fn page_url(port: u16, query: &str) -> String {
    let query = match query {
        "" => String::new(),
        q if q.starts_with('?') => q.to_owned(),
        q => format!("?{q}"),
    };
    format!("http://127.0.0.1:{port}/{query}")
}

/// Serves the upload's `files`, loads its page in `chrome` with `query` (the look test's
/// [`LOOK_TEST_QUERY`], or none for a game's page), and checks the download bar reached 100%.
pub fn check_page(chrome: &Path, files: Vec<(String, PathBuf)>, query: &str) -> Result<(), String> {
    let port = serve(files)?;
    let url = page_url(port, query);
    let output = Command::new(chrome)
        .args(chrome_args(&url))
        .output()
        .map_err(|e| format!("{}: {e}", chrome.display()))?;
    let dom = String::from_utf8_lossy(&output.stdout);
    match bar_progress(&dom) {
        Some(100) => Ok(()),
        Some(n) => Err(format!("the page's download bar stopped at {n}%")),
        None => Err(format!(
            "no download bar in the printed page ({} bytes; stderr: {})",
            dom.len(),
            String::from_utf8_lossy(&output.stderr).trim()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_wasm_is_served_as_application_wasm() {
        assert_eq!(content_type("look_test_bg.wasm"), "application/wasm");
        assert_eq!(content_type("index.html"), "text/html; charset=utf-8");
        assert_eq!(content_type("loader.js"), "text/javascript; charset=utf-8");
        assert_eq!(content_type("title.pck"), "application/octet-stream");
    }

    #[test]
    fn a_request_names_its_file_without_the_query() {
        assert_eq!(requested_name("/?look"), "index.html");
        assert_eq!(requested_name("/"), "index.html");
        assert_eq!(requested_name("/loader.js"), "loader.js");
        assert_eq!(
            requested_name("/look_test_bg.wasm?v=2"),
            "look_test_bg.wasm"
        );
    }

    #[test]
    fn the_bar_is_read_from_the_printed_page() {
        let page = r#"<body><div id="loader" data-progress="100" role="progressbar"><div id="loader-fill"></div></div></body>"#;
        assert_eq!(bar_progress(page), Some(100));
        assert_eq!(
            bar_progress(r#"<div id="loader" data-progress="37">"#),
            Some(37)
        );
        assert_eq!(bar_progress("<body></body>"), None);
        assert_eq!(
            bar_progress(r#"<div id="loader"></div><p data-progress="100">"#),
            None,
            "only the bar's own attribute"
        );
    }

    #[test]
    fn the_page_is_loaded_with_its_own_query_or_none() {
        // The look test's start page opens the look test with `?look`; a game's page needs no
        // query (track G, packaging a game outside the engine, step E2).
        assert_eq!(page_url(8123, "?look"), "http://127.0.0.1:8123/?look");
        assert_eq!(page_url(8123, ""), "http://127.0.0.1:8123/");
        assert_eq!(
            page_url(8123, "look"),
            "http://127.0.0.1:8123/?look",
            "the question mark is added when it is left out"
        );
        assert_eq!(LOOK_TEST_QUERY, "?look");
    }

    #[test]
    fn chrome_prints_the_page_after_a_virtual_time_budget() {
        let args = chrome_args("http://127.0.0.1:1/?look");
        assert!(args.contains(&"--dump-dom".to_string()));
        assert!(args.contains(&"--headless=new".to_string()));
        assert!(args.contains(&format!("--virtual-time-budget={VIRTUAL_TIME_MS}")));
        assert_eq!(args.last().unwrap(), "http://127.0.0.1:1/?look");
    }

    fn get(port: u16, path: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    #[test]
    fn the_server_answers_with_the_files_and_404_for_others() {
        let dir = std::env::temp_dir().join(format!("itch-page-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("page.html"), "<p>hi</p>").unwrap();
        let port = serve(vec![("index.html".into(), dir.join("page.html"))]).unwrap();
        let page = get(port, "/?look");
        assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
        assert!(
            page.contains("Content-Type: text/html; charset=utf-8\r\n"),
            "{page}"
        );
        assert!(page.contains("Content-Length: 9\r\n"), "{page}");
        assert!(page.ends_with("\r\n\r\n<p>hi</p>"), "{page}");
        assert!(get(port, "/missing.js").starts_with("HTTP/1.1 404 Not Found\r\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
