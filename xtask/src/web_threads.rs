//! `cargo xtask web-ecs`: builds Swarm's two web builds (`DECISIONS.md`, "ECS on the web, step 8") and runs
//! them in the pinned Chrome through chromedriver, with and without cross-origin isolation.

use crate::{safari, web};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Shared memory's declared maximum: the owner's choice, 1 GiB.
const MAX_MEMORY: u64 = 1_073_741_824;

/// The threaded build's flags, from wasm-bindgen's threading example
/// (`docs/research/ecs-wasm-threads.md`, finding 1).
fn threaded_rustflags() -> String {
    let max = format!("--max-memory={MAX_MEMORY}");
    let mut flags = vec!["-Ctarget-feature=+atomics".to_owned()];
    for link in [
        "--shared-memory",
        &max,
        "--import-memory",
        "--export=__heap_base",
        "--export=__wasm_init_tls",
        "--export=__tls_size",
        "--export=__tls_align",
        "--export=__tls_base",
    ] {
        flags.push(format!("-Clink-args={link}"));
    }
    flags.join(" ")
}

/// `rustup`'s arguments for the threaded build.
fn threaded_build_args(toolchain: &str, package: &str) -> Vec<String> {
    [
        "run",
        toolchain,
        "cargo",
        "build",
        "-Zbuild-std=std,panic_abort",
        "--package",
        package,
        "--lib",
        "--release",
        "--target",
        "wasm32-unknown-unknown",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect()
}

/// A file's type, as a browser needs it to run a module or a wasm file.
fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// The headers that make a page cross-origin isolated, if asked for. `require-corp` is the one Safari has
/// (`docs/research/ecs-wasm-threads.md`, finding 3).
fn isolation_headers(isolated: bool) -> &'static str {
    if isolated {
        "Cross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: require-corp\r\n"
    } else {
        ""
    }
}

/// The file a request names under the served folder, or `None` if it tries to leave it.
fn served_file(dir: &Path, target: &str) -> Option<PathBuf> {
    let path = target.split(['?', '#']).next().unwrap_or("/");
    let path = path.trim_start_matches('/');
    if path.split('/').any(|part| part == "..") {
        return None;
    }
    Some(dir.join(if path.is_empty() { "index.html" } else { path }))
}

fn serve_one(mut stream: TcpStream, dir: &Path, isolated: bool) -> std::io::Result<()> {
    let mut buffer = [0u8; 4096];
    let read = stream.read(&mut buffer)?;
    let request = String::from_utf8_lossy(&buffer[..read]);
    let target = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let file = served_file(dir, &target).and_then(|path| std::fs::read(path).ok());
    let headers = isolation_headers(isolated);
    match file {
        Some(body) => {
            let kind = content_type(target.split(['?', '#']).next().unwrap_or(""));
            let kind = if target == "/" || target.starts_with("/?") {
                "text/html"
            } else {
                kind
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes())?;
            stream.write_all(&body)
        }
        None => stream.write_all(
            format!(
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n{headers}Connection: close\r\n\r\n"
            )
            .as_bytes(),
        ),
    }
}

/// Serves a folder on a free port until the process ends, returning the port.
fn serve(dir: PathBuf, isolated: bool) -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let _ = serve_one(stream, &dir, isolated);
            });
        }
    });
    Ok(port)
}

/// A request to chromedriver, returning the response's body.
fn driver_request(port: u16, method: &str, path: &str, body: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    // A page stuck on its main thread holds chromedriver's answer up, so this has to give up itself.
    stream
        .set_read_timeout(Some(Duration::from_secs(150)))
        .map_err(|e| e.to_string())?;
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| e.to_string())?;
    read_response(&mut stream)
}

/// Where a response's head ends, if that's arrived.
fn head_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}

/// Reads a response's body by its length, since a server may hold the connection open after it.
fn read_response(stream: &mut impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = head_end(&bytes) {
            let head = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|value| value.trim().parse::<usize>().ok());
            if let Some(length) = length
                && bytes.len() >= end + 4 + length
            {
                return Ok(String::from_utf8_lossy(&bytes[end + 4..end + 4 + length]).into_owned());
            }
        }
        let read = stream.read(&mut chunk).map_err(|e| e.to_string())?;
        if read == 0 {
            let end = head_end(&bytes).ok_or("the response ended before its body")?;
            return Ok(String::from_utf8_lossy(&bytes[end + 4..]).into_owned());
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
}

/// The string a JSON response holds under `key`, unescaping only what these responses use. This isn't a
/// JSON parser: it reads what chromedriver sends for a session id, and a report with no quotes in it.
fn json_string_field(json: &str, key: &str) -> Option<String> {
    let at = json.find(&format!("\"{key}\":\""))? + key.len() + 4;
    let rest = &json[at..];
    let mut value = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(value),
            '\\' => value.push(chars.next()?),
            _ => value.push(c),
        }
    }
    None
}

/// An element's id in chromedriver's answer to finding it. The key is WebDriver's fixed name for an
/// element reference, as chromedriver 156's own answer spelled it on Nov 6.
fn element_id(json: &str) -> Option<String> {
    json_string_field(json, "element-6066-11e4-a52e-4f735466cecf")
}

/// The page size the crowd's renders are taken at: the showcase's own, so the canvas has no bars.
const CROWD_VIEWPORT: (u32, u32) = (1920, 1080);

/// The window size that gives the page `want`, from a window's size and the page it gave: the browser
/// keeps the difference for itself.
fn window_for_viewport(window: (u32, u32), page: (u32, u32), want: (u32, u32)) -> (u32, u32) {
    (
        (window.0 + want.0).saturating_sub(page.0),
        (window.1 + want.1).saturating_sub(page.1),
    )
}

/// A page's size from `innerWidth x innerHeight`, as `WIDTHxHEIGHT`.
fn viewport_of(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

/// The step both web builds hold the running crowd at before drawing it, so they show one frame.
const CROWD_STOP: u64 = 240;

/// The running crowd's page, held at a step.
fn crowd_page(port: u16, stop: u64) -> String {
    format!("http://127.0.0.1:{port}/?stop={stop}")
}

/// One field of a page's report, which reads `key=value;key=value`.
fn report_field<'a>(report: &'a str, key: &str) -> Option<&'a str> {
    report
        .split(';')
        .filter_map(|field| field.split_once('='))
        .find(|(name, _)| *name == key)
        .map(|(_, value)| value)
}

/// Chromedriver, stopped when this is dropped.
struct Driver {
    child: Child,
    port: u16,
    session: String,
}

impl Driver {
    fn start(chromedriver: &Path, chrome: &Path) -> Result<Driver, String> {
        let free = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = free.local_addr().map_err(|e| e.to_string())?.port();
        drop(free);
        let child = Command::new(chromedriver)
            .arg(format!("--port={port}"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{}: {e}", chromedriver.display()))?;
        let mut driver = Driver {
            child,
            port,
            session: String::new(),
        };
        let chrome_path = chrome.to_string_lossy().replace('\\', "\\\\");
        let args = web::CHROME_ARGS
            .iter()
            .map(|arg| format!("\"{arg}\""))
            .chain([
                "\"headless=new\"".to_owned(),
                "\"window-size=1920,1080\"".to_owned(),
            ])
            .collect::<Vec<_>>()
            .join(",");
        let capabilities = format!(
            r#"{{"capabilities":{{"alwaysMatch":{{"goog:chromeOptions":{{"binary":"{chrome_path}","args":[{args}]}}}}}}}}"#
        );
        let begun = Instant::now();
        let response = loop {
            match driver_request(port, "POST", "/session", &capabilities) {
                Ok(response) => break response,
                Err(error) if begun.elapsed().as_secs() > 30 => return Err(error),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        driver.session = json_string_field(&response, "sessionId")
            .ok_or_else(|| format!("no session in {response}"))?;
        Ok(driver)
    }

    /// Opens a page and waits for its report.
    fn report_of(&self, url: &str) -> Result<String, String> {
        let session = &self.session;
        driver_request(
            self.port,
            "POST",
            &format!("/session/{session}/url"),
            &format!(r#"{{"url":"{url}"}}"#),
        )?;
        let begun = Instant::now();
        while begun.elapsed().as_secs() < 120 {
            let response = driver_request(
                self.port,
                "POST",
                &format!("/session/{session}/execute/sync"),
                r#"{"script":"return window.__ecsCheck ?? null","args":[]}"#,
            )?;
            if let Some(report) = json_string_field(&response, "value") {
                return Ok(report);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(format!("{url} never reported"))
    }
}

impl Driver {
    fn execute(&self, script: &str) -> Result<Option<String>, String> {
        let response = driver_request(
            self.port,
            "POST",
            &format!("/session/{}/execute/sync", self.session),
            &format!(r#"{{"script":"{script}","args":[]}}"#),
        )?;
        Ok(json_string_field(&response, "value"))
    }

    /// Sizes the window until the page is `want`, starting from the window size the session began
    /// with. It needs a page open to measure.
    fn fit_viewport(&self, want: (u32, u32)) -> Result<(), String> {
        let mut window = (1920, 1080);
        let mut page = (0, 0);
        for _ in 0..3 {
            page = self
                .execute("return innerWidth + 'x' + innerHeight")?
                .as_deref()
                .and_then(viewport_of)
                .ok_or("the page gave no size")?;
            if page == want {
                return Ok(());
            }
            window = window_for_viewport(window, page, want);
            driver_request(
                self.port,
                "POST",
                &format!("/session/{}/window/rect", self.session),
                &format!(r#"{{"width":{},"height":{}}}"#, window.0, window.1),
            )?;
        }
        Err(format!(
            "the page stayed {}x{}, not {}x{}",
            page.0, page.1, want.0, want.1
        ))
    }

    /// Opens a page running a crowd, waits for its steps and saves what its canvas shows. Returns the
    /// steps it reached and which build it is.
    fn screenshot_after_steps(
        &self,
        url: &str,
        steps: u64,
        path: &Path,
    ) -> Result<(u64, String), String> {
        let session = &self.session;
        driver_request(
            self.port,
            "POST",
            &format!("/session/{session}/url"),
            &format!(r#"{{"url":"{url}"}}"#),
        )?;
        let begun = Instant::now();
        let reached = loop {
            let report = self.execute("return window.__ecsCheck ?? null")?;
            if let Some(report) = report {
                return Err(format!("{url}: {report}"));
            }
            let found = self
                .execute(
                    "const s = window.__showcase ?? window.__crowd;                      return s ? String(s.steps_run()) : null",
                )?
                .and_then(|text| text.parse::<f64>().ok())
                .map_or(0, |steps| steps as u64);
            if found >= steps {
                break found;
            }
            if begun.elapsed().as_secs() > 300 {
                return Err(format!("{url} reached only step {found}"));
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        let build = self
            .execute("return String(window.__showcaseBuild ?? window.__crowdBuild)")?
            .unwrap_or_default();
        // Long enough for a frame drawn after the last step, at any frame rate the page reaches.
        std::thread::sleep(Duration::from_millis(1000));
        let found = driver_request(
            self.port,
            "POST",
            &format!("/session/{session}/element"),
            r#"{"using":"css selector","value":"canvas"}"#,
        )?;
        let canvas = element_id(&found).ok_or_else(|| format!("no canvas on the page: {found}"))?;
        let response = driver_request(
            self.port,
            "GET",
            &format!("/session/{session}/element/{canvas}/screenshot"),
            "",
        )?;
        let image = json_string_field(&response, "value").ok_or("no screenshot came back")?;
        std::fs::write(path, decode_base64(&image)?).map_err(|e| e.to_string())?;
        Ok((reached, build))
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        let path = format!("/session/{}", self.session);
        let _ = driver_request(self.port, "DELETE", &path, "");
        let _ = self.child.kill();
    }
}

/// Runs `wasm-bindgen` on a built wasm file, into `out`.
fn bind(built: &Path, out: &Path, lib: &str) -> Result<PathBuf, String> {
    let status = Command::new("wasm-bindgen")
        .args(["--target", "web", "--no-typescript", "--out-dir"])
        .arg(out)
        .arg(built)
        .status()
        .map_err(|e| format!("could not run wasm-bindgen: {e}"))?;
    if !status.success() {
        return Err(format!("wasm-bindgen: {status}"));
    }
    Ok(out.join(format!("{lib}_bg.wasm")))
}

/// Builds a package's two web builds into `target/<package>-web`, with its page and the scripts, and
/// checks each against the Safari 26 gate.
pub fn build(cargo: &str, root: &Path, toolchain: &str, package: &str) -> Result<PathBuf, String> {
    let out = root.join(format!("target/{package}-web"));
    let lib = package.replace('-', "_");
    let status = Command::new(cargo)
        .args(["build", "--package", package, "--lib", "--release"])
        .args(["--target", "wasm32-unknown-unknown"])
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("the single-thread build: {status}"));
    }
    let threaded_target = root.join("target/wasm-threads");
    let status = Command::new("rustup")
        .args(threaded_build_args(toolchain, package))
        .env("RUSTFLAGS", threaded_rustflags())
        .env("CARGO_TARGET_DIR", &threaded_target)
        // Cargo sets these for the toolchain that started this task; the nightly needs its own.
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("CARGO")
        .env_remove("RUSTC")
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("the threaded build: {status}"));
    }
    let release = PathBuf::from(format!("wasm32-unknown-unknown/release/{lib}.wasm"));
    let single = bind(
        &root.join("target").join(&release),
        &out.join("single"),
        &lib,
    )?;
    let threaded = bind(&threaded_target.join(&release), &out.join("threaded"), &lib)?;
    safari::validate(&single, "wasm-opt")?;
    safari::validate(&threaded, "wasm-opt")?;
    let page = format!("examples/{package}/web/index.html");
    for (from, to) in [
        (page.as_str(), "index.html"),
        ("engine/host/web/ecs-loader.js", "ecs-loader.js"),
        ("engine/host/web/ecs-worker.js", "ecs-worker.js"),
    ] {
        std::fs::copy(root.join(from), out.join(to)).map_err(|e| format!("{from}: {e}"))?;
    }
    Ok(out)
}

/// Decodes standard base64, which is how chromedriver hands back a screenshot.
fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0u32);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return Err(format!("{byte} isn't base64")),
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Ok(out)
}

/// Builds the crowd's two web builds, checks they reach one hash, and has each draw the running crowd in
/// the pinned Chrome, saving what it drew in `folder` (`DECISIONS.md`, "ECS on the web, step 8").
pub fn run_crowd(cargo: &str, root: &Path, toolchain: &str, folder: &Path) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "ecs-crowd")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;

    let threaded = driver.report_of(&format!("http://127.0.0.1:{isolated}/?check"))?;
    eprintln!("isolated page: {threaded}");
    let single = driver.report_of(&format!("http://127.0.0.1:{plain}/?check"))?;
    eprintln!("plain page: {single}");
    if report_field(&threaded, "build") != Some("threaded")
        || report_field(&single, "build") != Some("single")
    {
        return Err("a page loaded the wrong build".to_owned());
    }
    if report_field(&threaded, "hash").is_none()
        || report_field(&threaded, "hash") != report_field(&single, "hash")
    {
        return Err(format!("the builds disagree: {threaded} and {single}"));
    }
    eprintln!(
        "Both builds reached hash {}.",
        report_field(&single, "hash").unwrap_or("")
    );

    driver.fit_viewport(CROWD_VIEWPORT)?;
    for (name, port) in [("threaded", isolated), ("single", plain)] {
        let (steps, text) = driver.screenshot_after_steps(
            &crowd_page(port, CROWD_STOP),
            CROWD_STOP,
            &folder.join(format!("{name}.png")),
        )?;
        eprintln!("{name}: drew the crowd at step {steps}: {text}");
    }
    Ok(())
}

/// The Family tree's stills: a name, and the step each is taken at, as `examples/ecs-family`'s
/// `STAGES` (a test checks they match).
const FAMILY_STAGES: [(&str, u64); 7] = [
    ("1-tree-and-web", 60),
    ("2-day-square", 260),
    ("3-lineage-gone", 420),
    ("4-despawn-refused", 480),
    ("5-repaint", 520),
    ("6-night", 690),
    ("7-dawn-bell", 800),
];

/// Builds the Family tree's two web builds, checks they reach the same hash at every stage, and has each
/// draw every stage in the pinned Chrome, saving what it drew in `folder` as `<build>-<stage>.png`
/// (`DECISIONS.md`, "ECS Phase 2 showcase, Family tree").
pub fn run_family(cargo: &str, root: &Path, toolchain: &str, folder: &Path) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "ecs-family")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;

    let threaded = driver.report_of(&format!("http://127.0.0.1:{isolated}/?check"))?;
    eprintln!("isolated page: {threaded}");
    let single = driver.report_of(&format!("http://127.0.0.1:{plain}/?check"))?;
    eprintln!("plain page: {single}");
    if report_field(&threaded, "build") != Some("threaded")
        || report_field(&single, "build") != Some("single")
    {
        return Err("a page loaded the wrong build".to_owned());
    }
    if report_field(&threaded, "hashes").is_none()
        || report_field(&threaded, "hashes") != report_field(&single, "hashes")
    {
        return Err(format!("the builds disagree: {threaded} and {single}"));
    }
    eprintln!(
        "Both builds reached each stage's hash: {}",
        report_field(&single, "hashes").unwrap_or("")
    );
    driver.fit_viewport(CROWD_VIEWPORT)?;
    for (name, port) in [("threaded", isolated), ("single", plain)] {
        for (stage, stop) in FAMILY_STAGES {
            let (steps, text) = driver.screenshot_after_steps(
                &crowd_page(port, stop),
                stop,
                &folder.join(format!("{name}-{stage}.png")),
            )?;
            eprintln!("{name}: drew {stage} at step {steps}: {text}");
        }
    }
    Ok(())
}

/// The Rewind showcase's stills: a name, and the tick each is taken at, as `examples/ecs-rewind`'s
/// `STAGES` (a test checks they match).
const REWIND_STAGES: [(&str, u64); 7] = [
    ("1-market-fills", 120),
    ("2-live", 600),
    ("3-scrubbed-back", 660),
    ("4-scrubbed-forward", 720),
    ("5-diff", 740),
    ("6-resumed", 861),
    ("7-save-migrate-lint", 880),
];

/// Builds the Rewind showcase's two web builds, checks they reach the same hash at every stage, and has
/// each draw every stage in the pinned Chrome, saving what it drew in `folder` as `<build>-<stage>.png`
/// (`DECISIONS.md`, "ECS Phase 3 showcase, Rewind, step 13").
pub fn run_rewind(cargo: &str, root: &Path, toolchain: &str, folder: &Path) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "ecs-rewind")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;

    let threaded = driver.report_of(&format!("http://127.0.0.1:{isolated}/?check"))?;
    eprintln!("isolated page: {threaded}");
    let single = driver.report_of(&format!("http://127.0.0.1:{plain}/?check"))?;
    eprintln!("plain page: {single}");
    if report_field(&threaded, "build") != Some("threaded")
        || report_field(&single, "build") != Some("single")
    {
        return Err("a page loaded the wrong build".to_owned());
    }
    if report_field(&threaded, "hashes").is_none()
        || report_field(&threaded, "hashes") != report_field(&single, "hashes")
    {
        return Err(format!("the builds disagree: {threaded} and {single}"));
    }
    eprintln!(
        "Both builds reached each stage's hash: {}",
        report_field(&single, "hashes").unwrap_or("")
    );
    driver.fit_viewport(CROWD_VIEWPORT)?;
    for (name, port) in [("threaded", isolated), ("single", plain)] {
        for (stage, stop) in REWIND_STAGES {
            let (steps, text) = driver.screenshot_after_steps(
                &crowd_page(port, stop),
                stop,
                &folder.join(format!("{name}-{stage}.png")),
            )?;
            eprintln!("{name}: drew {stage} at step {steps}: {text}");
        }
    }
    Ok(())
}

/// The Agent at the wheel showcase's stills: a name, and the tick each is taken at, as `examples/ecs-agent`'s
/// `STAGES` (a test checks they match).
const AGENT_STAGES: [(&str, u64); 6] = [
    ("1-inspect", 100),
    ("2-preview", 180),
    ("3-approval", 240),
    ("4-committed", 300),
    ("5-undone", 460),
    ("6-paused-stepped", 580),
];

/// Builds the Agent at the wheel showcase's two web builds, checks they reach the same hash at every stage, and has
/// each draw every stage in the pinned Chrome, saving what it drew in `folder` as `<build>-<stage>.png`
/// (`DECISIONS.md`, "ECS Phase 4 gate, task suite and showcase, steps 10 and 11").
pub fn run_agent(cargo: &str, root: &Path, toolchain: &str, folder: &Path) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "ecs-agent")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;

    let threaded = driver.report_of(&format!("http://127.0.0.1:{isolated}/?check"))?;
    eprintln!("isolated page: {threaded}");
    let single = driver.report_of(&format!("http://127.0.0.1:{plain}/?check"))?;
    eprintln!("plain page: {single}");
    if report_field(&threaded, "build") != Some("threaded")
        || report_field(&single, "build") != Some("single")
    {
        return Err("a page loaded the wrong build".to_owned());
    }
    if report_field(&threaded, "hashes").is_none()
        || report_field(&threaded, "hashes") != report_field(&single, "hashes")
    {
        return Err(format!("the builds disagree: {threaded} and {single}"));
    }
    eprintln!(
        "Both builds reached each stage's hash: {}",
        report_field(&single, "hashes").unwrap_or("")
    );
    driver.fit_viewport(CROWD_VIEWPORT)?;
    for (name, port) in [("threaded", isolated), ("single", plain)] {
        for (stage, stop) in AGENT_STAGES {
            let (steps, text) = driver.screenshot_after_steps(
                &crowd_page(port, stop),
                stop,
                &folder.join(format!("{name}-{stage}.png")),
            )?;
            eprintln!("{name}: drew {stage} at step {steps}: {text}");
        }
    }
    Ok(())
}

/// The Change the game while it runs showcase's stills: a name, and the tick each is taken at, as `examples/ecs-hotreload`'s
/// `STAGES` (a test checks they match).
const HOT_STAGES: [(&str, u64); 4] = [
    ("1-v1-running", 120),
    ("2-v2-reloaded", 240),
    ("3-warm-restart", 360),
    ("4-field-added", 480),
];

/// Builds the Change the game while it runs showcase's two web builds, checks they reach the same hash at every stage, and has
/// each draw every stage in the pinned Chrome, saving what it drew in `folder` as `<build>-<stage>.png`
/// (`DECISIONS.md`, "ECS Phase 5 showcase, Change the game while it runs").
pub fn run_hotreload(
    cargo: &str,
    root: &Path,
    toolchain: &str,
    folder: &Path,
) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "ecs-hotreload")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;

    let threaded = driver.report_of(&format!("http://127.0.0.1:{isolated}/?check"))?;
    eprintln!("isolated page: {threaded}");
    let single = driver.report_of(&format!("http://127.0.0.1:{plain}/?check"))?;
    eprintln!("plain page: {single}");
    if report_field(&threaded, "build") != Some("threaded")
        || report_field(&single, "build") != Some("single")
    {
        return Err("a page loaded the wrong build".to_owned());
    }
    if report_field(&threaded, "hashes").is_none()
        || report_field(&threaded, "hashes") != report_field(&single, "hashes")
    {
        return Err(format!("the builds disagree: {threaded} and {single}"));
    }
    eprintln!(
        "Both builds reached each stage's hash: {}",
        report_field(&single, "hashes").unwrap_or("")
    );
    driver.fit_viewport(CROWD_VIEWPORT)?;
    for (name, port) in [("threaded", isolated), ("single", plain)] {
        for (stage, stop) in HOT_STAGES {
            let (steps, text) = driver.screenshot_after_steps(
                &crowd_page(port, stop),
                stop,
                &folder.join(format!("{name}-{stage}.png")),
            )?;
            eprintln!("{name}: drew {stage} at step {steps}: {text}");
        }
    }
    Ok(())
}

/// The scale showcase's stills: the page's scene name, its file stem's, and frames before the still, as
/// `examples/ecs-scale/src/show.rs`'s `stages` makes them.
const SCALE_SCENES: [(&str, &str, u64); 3] = [
    ("village", "village", 62),
    ("churn", "particles-churn", 30),
    ("pooled", "particles-pooled", 30),
];

/// Builds the Every target, every tier showcase's two web builds and draws each scene at each size
/// (`DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9"). A still that can't be drawn, such as a size past the
/// browser's memory, is reported and the rest go on.
pub fn run_scale(
    cargo: &str,
    root: &Path,
    toolchain: &str,
    folder: &Path,
    only: Option<&str>,
    skip_1m: bool,
) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "ecs-scale")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    // Fitting the window measures a page, so one is opened first.
    driver_request(
        driver.port,
        "POST",
        &format!("/session/{}/url", driver.session),
        &format!(r#"{{"url":"http://127.0.0.1:{plain}/?scene=churn&size=10000&stop=1"}}"#),
    )?;
    std::thread::sleep(Duration::from_secs(2));
    driver.fit_viewport(CROWD_VIEWPORT)?;
    let mut missed = Vec::new();
    for (name, port) in [("threaded", isolated), ("single", plain)] {
        if only.is_some_and(|o| o != name) {
            continue;
        }
        for (scene, stem, stop) in SCALE_SCENES {
            for size in BENCH_SIZES {
                // The single-thread build's 1M stills are skipped (`DECISIONS.md`, "ECS Phase 7 showcase,
                // the single-thread build's 1M stills").
                if size == 1_000_000 && (name == "single" || skip_1m) {
                    continue;
                }
                let url = format!("http://127.0.0.1:{port}/?scene={scene}&size={size}&stop={stop}");
                let path = folder.join(format!("{name}-{stem}-{size}.png"));
                match driver.screenshot_after_steps(&url, stop, &path) {
                    Ok((steps, text)) => {
                        eprintln!("{name}: drew {stem} at {size}, frame {steps}: {text}")
                    }
                    Err(error) => {
                        eprintln!("{name}: {stem} at {size} not drawn: {error}");
                        missed.push(format!("{name} {stem} {size}"));
                    }
                }
            }
        }
    }
    if missed.is_empty() {
        Ok(())
    } else {
        Err(format!("not drawn: {}", missed.join(", ")))
    }
}

/// The sample game's drawn checkpoints, as its drawn tests' (`tests/common`).
const SAMPLE_CHECKPOINTS: [u64; 6] = [1, 30, 57, 115, 180, 415];

/// Builds the sample game's two web builds and draws the scripted playthrough at each checkpoint in
/// both (`DECISIONS.md`, "ECS Phase 6, the engine port": the showcase).
pub fn run_sample(cargo: &str, root: &Path, toolchain: &str, folder: &Path) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "sample-game")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    driver_request(
        driver.port,
        "POST",
        &format!("/session/{}/url", driver.session),
        &format!(r#"{{"url":"http://127.0.0.1:{plain}/?stop=1"}}"#),
    )?;
    std::thread::sleep(Duration::from_secs(2));
    driver.fit_viewport(CROWD_VIEWPORT)?;
    for (name, port) in [("threaded", isolated), ("single", plain)] {
        for stop in SAMPLE_CHECKPOINTS {
            let url = format!("http://127.0.0.1:{port}/?stop={stop}");
            let path = folder.join(format!("{name}-step-{stop:03}.png"));
            let (steps, text) = driver.screenshot_after_steps(&url, stop, &path)?;
            eprintln!("{name}: drew step {steps}: {text}");
        }
    }
    Ok(())
}

/// The Living Minds showcase's stills: each stage of its script, by name, and the steps the
/// stage plays (`examples/minds-village/src/script.rs`; a test checks they match).
const MINDS_VILLAGE_STAGES: [(&str, u64); 17] = [
    ("01-an-ordinary-day", 1_800),
    ("02-the-wolf", 45),
    ("03-a-steadier-witness", 2),
    ("04-a-fearful-witness", 2),
    ("05-the-news-spreads", 900),
    ("06-an-elders-mind", 2),
    ("07-the-long-way-round", 1_800),
    ("08-an-ill-witness-an-hour-on", 1_800),
    ("09-a-well-witness-an-hour-on", 2),
    ("10-the-fear-fades", 3_600),
    ("11-a-quarrel", 400),
    ("12-an-onlooker", 45),
    ("13-a-word-of-peace", 155),
    ("14-a-tale", 10),
    ("15-making-up", 1_190),
    ("16-kindness-after-the-wolf", 75),
    ("17-a-belief", 25),
];

/// The stage the script's second pass starts at: the page plays it from the village's
/// beginning again, so the steps to wait for start again from nothing (the script's
/// `SECOND_PASS`; the same test checks it).
const MINDS_VILLAGE_SECOND_PASS: usize = 10;

/// The walkable village's map stills: each stage of the map's script, by name, and the steps
/// all its parts play (`examples/minds-village/src/map_script.rs`, map build 8; a test checks
/// they match). One pass: the page plays it from the beginning each time.
/// Since Nov 18 the script keeps stills 1, 2 and 7 ("Keep 1, 2 and 7 only").
const MINDS_VILLAGE_MAP_STAGES: [(&str, u64); 3] = [
    ("01-walking", 570),
    ("02-into-the-inn", 484),
    ("07-the-plan", 2),
];

/// The routines demo's stills (`DECISIONS.md`, Nov 18, "A demo script of its own"): each stage
/// of `examples/minds-village/src/routines_script.rs`, by name, and the steps all its parts play
/// (a test checks they match). One pass, at `?routines_stage=<n>`.
const MINDS_VILLAGE_ROUTINES_STAGES: [(&str, u64); 7] = [
    ("01-the-plan-by-day", 600),
    ("02-the-plan-at-night", 900),
    ("03-a-sleepers-mind", 92),
    ("04-sleeping-out", 90),
    ("05-the-mill-asleep", 1),
    ("06-the-wolf-wakes-the-mill", 8),
    ("07-breakfast", 182),
];

/// Build 8's demo stills (`DECISIONS.md`, Nov 19, "build 8's demo document"): each stage of
/// `examples/minds-village/src/gatherings_script.rs`, by name, and the steps all its parts play
/// (a test checks they match). One pass, at `?gatherings_stage=<n>`.
const MINDS_VILLAGE_GATHERINGS_STAGES: [(&str, u64); 8] = [
    ("01-planning", 19),
    ("02-word", 23),
    ("03-market", 5439),
    ("04-the-plan", 1),
    ("05-celebration", 13718),
    ("06-parade-on-the-green", 4721),
    ("07-parade-at-the-chapel", 309),
    ("08-contest", 752),
];

/// Builds the Living Minds showcase for the web and draws each still of its script: the page
/// is asked for each stage in turn (`?stage=<n>`, or with `map` the map's script's
/// `?map_stage=<n>`), plays the script to it by itself, and holds. The stills come from the
/// single-thread build; the showcase's village runs on one thread.
pub fn run_minds_village(
    cargo: &str,
    root: &Path,
    toolchain: &str,
    folder: &Path,
    map: bool,
    routines: bool,
    gatherings: bool,
) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "minds-village")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    driver_request(
        driver.port,
        "POST",
        &format!("/session/{}/url", driver.session),
        &format!(r#"{{"url":"http://127.0.0.1:{plain}/?stage=1"}}"#),
    )?;
    std::thread::sleep(Duration::from_secs(2));
    driver.fit_viewport(CROWD_VIEWPORT)?;
    if gatherings {
        let mut steps = 0;
        for (index, (name, stage_steps)) in MINDS_VILLAGE_GATHERINGS_STAGES.iter().enumerate() {
            steps += stage_steps;
            let url = format!("http://127.0.0.1:{plain}/?gatherings_stage={}", index + 1);
            let path = folder.join(format!("{name}.png"));
            let (reached, text) = driver.screenshot_after_steps(&url, steps, &path)?;
            eprintln!("{name}: drew step {reached}: {text}");
        }
        return Ok(());
    }
    if routines {
        let mut steps = 0;
        for (index, (name, stage_steps)) in MINDS_VILLAGE_ROUTINES_STAGES.iter().enumerate() {
            steps += stage_steps;
            let url = format!("http://127.0.0.1:{plain}/?routines_stage={}", index + 1);
            let path = folder.join(format!("{name}.png"));
            let (reached, text) = driver.screenshot_after_steps(&url, steps, &path)?;
            eprintln!("{name}: drew step {reached}: {text}");
        }
        return Ok(());
    }
    if map {
        let mut steps = 0;
        for (index, (name, stage_steps)) in MINDS_VILLAGE_MAP_STAGES.iter().enumerate() {
            steps += stage_steps;
            let url = format!("http://127.0.0.1:{plain}/?map_stage={}", index + 1);
            let path = folder.join(format!("{name}.png"));
            let (reached, text) = driver.screenshot_after_steps(&url, steps, &path)?;
            eprintln!("{name}: drew step {reached}: {text}");
        }
        return Ok(());
    }
    let mut steps = 0;
    for (index, (name, stage_steps)) in MINDS_VILLAGE_STAGES.iter().enumerate() {
        if index == MINDS_VILLAGE_SECOND_PASS {
            steps = 0;
        }
        steps += stage_steps;
        let url = format!("http://127.0.0.1:{plain}/?stage={}", index + 1);
        let path = folder.join(format!("{name}.png"));
        let (reached, text) = driver.screenshot_after_steps(&url, steps, &path)?;
        eprintln!("{name}: drew step {reached}: {text}");
    }
    Ok(())
}

/// The benchmark's sizes, as `benches/ecs-compare/src/lib.rs`'s `SIZES` (a test checks they match).
const BENCH_SIZES: [u64; 3] = [10_000, 100_000, 1_000_000];

/// The benchmark's web modes; relations need flecs_ecs, which builds natively only.
const BENCH_MODES: [&str; 4] = ["main", "snapshots", "budgets", "scheduling"];

/// How long one mode at one size may take in the page: 1M entities run for minutes.
const BENCH_PAGE_LIMIT: Duration = Duration::from_secs(3 * 60 * 60);

/// What `cargo xtask bench-ecs-web` was asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BenchWeb {
    pub folder: String,
    pub device: Option<String>,
    pub rounds: Option<u32>,
    pub save: bool,
    pub check: bool,
}

impl BenchWeb {
    /// `<folder> [--device <name>] [--rounds <n>] [--save] [--check]`.
    pub fn parse(args: &[String]) -> Result<BenchWeb, String> {
        let mut out = BenchWeb::default();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            match arg.as_str() {
                "--device" => {
                    out.device = Some(rest.next().ok_or("--device takes a name")?.clone())
                }
                "--rounds" => {
                    out.rounds = Some(
                        rest.next()
                            .and_then(|n| n.parse().ok())
                            .ok_or("--rounds takes a count")?,
                    )
                }
                "--save" => out.save = true,
                "--check" => out.check = true,
                folder if out.folder.is_empty() && !folder.starts_with("--") => {
                    out.folder = folder.to_owned()
                }
                other => return Err(format!("unexpected {other}")),
            }
        }
        if out.folder.is_empty() {
            return Err("bench-ecs-web needs a folder for its reports".to_owned());
        }
        Ok(out)
    }
}

/// The benchmark's main-comparison medians from a page's report: its `LINE name value` lines, as
/// baseline lines.
fn bench_lines(report: &str) -> String {
    report
        .lines()
        .filter_map(|line| line.strip_prefix("LINE "))
        .map(|line| format!("{line}\n"))
        .collect()
}

/// Builds `benches/ecs-compare` for the web, both builds, into `target/ecs-bench-web` beside its page.
fn build_bench(cargo: &str, root: &Path, toolchain: &str) -> Result<PathBuf, String> {
    let bench = root.join("benches/ecs-compare");
    let manifest = bench.join("Cargo.toml");
    let out = bench.join("target/ecs-bench-web");
    let lib = "ecs_compare";
    let status = Command::new(cargo)
        .args([
            "build",
            "--lib",
            "--release",
            "--target",
            "wasm32-unknown-unknown",
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("the single-thread build: {status}"));
    }
    let threaded_target = bench.join("target/wasm-threads");
    let status = Command::new("rustup")
        .args([
            "run",
            toolchain,
            "cargo",
            "build",
            "-Zbuild-std=std,panic_abort",
            "--lib",
            "--release",
            "--target",
            "wasm32-unknown-unknown",
            "--manifest-path",
        ])
        .arg(&manifest)
        .env("RUSTFLAGS", threaded_rustflags())
        .env("CARGO_TARGET_DIR", &threaded_target)
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("CARGO")
        .env_remove("RUSTC")
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("the threaded build: {status}"));
    }
    let release = PathBuf::from(format!("wasm32-unknown-unknown/release/{lib}.wasm"));
    bind(
        &bench.join("target").join(&release),
        &out.join("single"),
        lib,
    )?;
    bind(&threaded_target.join(&release), &out.join("threaded"), lib)?;
    for (from, to) in [
        (bench.join("web/index.html"), "index.html"),
        (root.join("engine/host/web/ecs-loader.js"), "ecs-loader.js"),
        (root.join("engine/host/web/ecs-worker.js"), "ecs-worker.js"),
    ] {
        std::fs::copy(&from, out.join(to)).map_err(|e| format!("{}: {e}", from.display()))?;
    }
    Ok(out)
}

impl Driver {
    /// Opens the benchmark page and waits for its report, however long the run blocks the page: a poll
    /// that fails while the page is busy is tried again.
    fn bench_report_of(&self, url: &str) -> Result<(String, String), String> {
        let session = &self.session;
        driver_request(
            self.port,
            "POST",
            &format!("/session/{session}/url"),
            &format!(r#"{{"url":"{url}"}}"#),
        )?;
        let begun = Instant::now();
        while begun.elapsed() < BENCH_PAGE_LIMIT {
            std::thread::sleep(Duration::from_secs(2));
            // The driver's JSON reader keeps an escape's letter, not its meaning, so lines travel joined
            // by `~~`, which the report never holds.
            let Ok(Some(text)) = self.execute(
                "return window.__benchText == null ? null : window.__benchText.split('\\\\n').join('~~')",
            ) else {
                continue;
            };
            let text = text.replace("~~", "\n");
            let build = self
                .execute("return String(window.__benchBuild)")?
                .unwrap_or_default();
            return Ok((build, text));
        }
        Err(format!("{url} never reported"))
    }
}

/// Runs the benchmark suite in both web builds, each mode at each size a page load, and writes each
/// build's report and its main-comparison lines to `folder`. With `--save` or `--check`, the native
/// benchmark judges each build's lines against `<device>--web-<build>.txt` (`DECISIONS.md`, "ECS Phase 7
/// step 4").
pub fn run_bench(
    cargo: &str,
    root: &Path,
    toolchain: &str,
    asked: &BenchWeb,
) -> Result<(), String> {
    let out = build_bench(cargo, root, toolchain)?;
    let folder = Path::new(&asked.folder);
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    let rounds = asked
        .rounds
        .map_or(String::new(), |n| format!("&rounds={n}"));
    let mut failed = Vec::new();
    for (build, port) in [("threaded", isolated), ("single", plain)] {
        let (mut report, mut lines) = (String::new(), String::new());
        for size in BENCH_SIZES {
            for mode in BENCH_MODES {
                eprintln!("{build}: {mode} at {size}");
                let url = format!("http://127.0.0.1:{port}/?mode={mode}&size={size}{rounds}");
                let (ran, text) = driver.bench_report_of(&url)?;
                if ran != build {
                    return Err(format!("{url} ran the {ran} build, not {build}"));
                }
                report.push_str(&format!("=== {mode} at {size}\n{text}\n"));
                lines.push_str(&bench_lines(&text));
                if text.starts_with("ERROR") || text.contains("MET false") {
                    failed.push(format!("{build} {mode} {size}"));
                }
            }
        }
        std::fs::write(folder.join(format!("{build}.txt")), &report).map_err(|e| e.to_string())?;
        let lines_file = folder.join(format!("{build}-lines.txt"));
        std::fs::write(&lines_file, &lines).map_err(|e| e.to_string())?;
        if asked.save || asked.check {
            let mut judge = Command::new(cargo);
            judge
                .args(["run", "--release", "--manifest-path"])
                .arg(root.join("benches/ecs-compare/Cargo.toml"))
                .args(["--", "--from"])
                .arg(&lines_file)
                .args(["--build", &format!("web-{build}")]);
            if let Some(device) = &asked.device {
                judge.args(["--device", device]);
            }
            if asked.save {
                judge.arg("--save");
            }
            if asked.check {
                judge.arg("--check");
            }
            let status = judge.status().map_err(|e| e.to_string())?;
            if !status.success() {
                failed.push(format!("{build} baseline check"));
            }
        }
    }
    if failed.is_empty() {
        eprintln!("Both web builds ran every mode at every size.");
        Ok(())
    } else {
        // The limits report reads which sizes didn't fit; this lists them.
        Err(format!("missed or didn't run: {}", failed.join(", ")))
    }
}

/// The one web build Living Minds' benchmark has: one thread, as its CPU backend and its village
/// both run (`DECISIONS.md`, "Living Minds CPU backend, SIMD on").
const MINDS_BENCH_BUILD: &str = "single";

/// The cargo arguments that build Living Minds' benchmark library for the web.
fn minds_bench_build() -> [&'static str; 7] {
    [
        "build",
        "-p",
        "minds-bench",
        "--lib",
        "--release",
        "--target",
        "wasm32-unknown-unknown",
    ]
}

/// The benchmark page's address on a local port, with the rounds asked for.
fn minds_bench_url(port: u16, rounds: Option<u32>) -> String {
    match rounds {
        Some(rounds) => format!("http://127.0.0.1:{port}/?rounds={rounds}"),
        None => format!("http://127.0.0.1:{port}/"),
    }
}

/// Runs Living Minds' benchmark in the pinned Chrome (`DECISIONS.md`, "Living Minds mind networks,
/// step 14"): builds `benches/minds` for the web into `target/minds-bench-web`, checks it against
/// the Safari 26 gate, loads its page, and writes the report and its lines to `folder`. With
/// `--save` or `--check`, the native benchmark judges the lines against `<device>--web-single.txt`.
pub fn run_minds_bench(cargo: &str, root: &Path, asked: &BenchWeb) -> Result<(), String> {
    let status = Command::new(cargo)
        .args(minds_bench_build())
        .current_dir(root)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("the web build: {status}"));
    }
    let out = root.join("target/minds-bench-web");
    let bound = bind(
        &root.join("target/wasm32-unknown-unknown/release/minds_bench.wasm"),
        &out.join(MINDS_BENCH_BUILD),
        "minds_bench",
    )?;
    safari::validate(&bound, "wasm-opt")?;
    let page = root.join("benches/minds/web/index.html");
    std::fs::copy(&page, out.join("index.html")).map_err(|e| format!("{}: {e}", page.display()))?;

    let folder = Path::new(&asked.folder);
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let port = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;
    let url = minds_bench_url(port, asked.rounds);
    let (ran, text) = driver.bench_report_of(&url)?;
    if ran != MINDS_BENCH_BUILD {
        return Err(format!(
            "{url} ran the {ran} build, not {MINDS_BENCH_BUILD}"
        ));
    }
    std::fs::write(folder.join(format!("{MINDS_BENCH_BUILD}.txt")), &text)
        .map_err(|e| e.to_string())?;
    let lines_file = folder.join(format!("{MINDS_BENCH_BUILD}-lines.txt"));
    std::fs::write(&lines_file, bench_lines(&text)).map_err(|e| e.to_string())?;
    if text.starts_with("ERROR") {
        return Err(format!("the page failed: {text}"));
    }
    if asked.save || asked.check {
        let mut judge = Command::new(cargo);
        judge
            .args([
                "run",
                "--release",
                "-p",
                "minds-bench",
                "--bin",
                "bench-minds",
            ])
            .args(["--", "--from"])
            .arg(&lines_file)
            .args(["--build", &format!("web-{MINDS_BENCH_BUILD}")])
            .current_dir(root);
        if let Some(device) = &asked.device {
            judge.args(["--device", device]);
        }
        if asked.save {
            judge.arg("--save");
        }
        if asked.check {
            judge.arg("--check");
        }
        let status = judge.status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("the baseline check".to_owned());
        }
    }
    eprintln!("The web build ran the benchmark.");
    Ok(())
}

/// Compares what a page reported with what it should have, returning its hash.
fn expect_report(label: &str, report: &str, build: &str) -> Result<u64, String> {
    eprintln!("{label}: {report}");
    if let Some(error) = report_field(report, "error") {
        return Err(format!("{label}: the page failed: {error}"));
    }
    let found = report_field(report, "build").unwrap_or("nothing");
    if found != build {
        return Err(format!("{label}: loaded the {found} build, not {build}"));
    }
    let result = report_field(report, "result").ok_or(format!("{label}: no result"))?;
    let (hash, ran_on) = result
        .split_once(',')
        .ok_or(format!("{label}: bad result"))?;
    let ran_on: u32 = ran_on.parse().map_err(|_| format!("{label}: bad result"))?;
    let threads: u32 = report_field(report, "threads")
        .and_then(|value| value.parse().ok())
        .ok_or(format!("{label}: no thread count"))?;
    if build == "threaded" && (threads < 2 || ran_on < 2) {
        return Err(format!(
            "{label}: {threads} threads, and chunks ran on {ran_on}"
        ));
    }
    if build == "single" && ran_on != 1 {
        return Err(format!("{label}: one thread, but chunks ran on {ran_on}"));
    }
    hash.parse().map_err(|_| format!("{label}: bad hash"))
}

/// Builds both web builds and runs them: threaded on an isolated page, single-thread on a plain page, and
/// falling back when the threaded build can't load. All three have to agree on the hash.
pub fn run(cargo: &str, root: &Path, toolchain: &str) -> Result<(), String> {
    let out = build(cargo, root, toolchain, "ecs-swarm")?;
    let (chrome, chromedriver) = web::chrome_paths(root, web::platform());
    let isolated = serve(out.clone(), true)?;
    let plain = serve(out, false)?;
    let driver = Driver::start(&chromedriver, &chrome)?;

    let threaded = driver.report_of(&format!("http://127.0.0.1:{isolated}/?check"))?;
    let threaded = expect_report("isolated page", &threaded, "threaded")?;
    let single = driver.report_of(&format!("http://127.0.0.1:{plain}/?check"))?;
    let single = expect_report("plain page", &single, "single")?;
    let fallback = driver.report_of(&format!(
        "http://127.0.0.1:{isolated}/?check&threaded=./missing.js"
    ))?;
    let reason = report_field(&fallback, "reason").unwrap_or("").to_owned();
    if !reason.contains("failed") {
        return Err(format!("the fallback gave no reason: {fallback}"));
    }
    let fallback = expect_report("isolated page, threaded build missing", &fallback, "single")?;

    // A worker dying mid-task would otherwise leave the main thread spinning forever.
    let failed = driver.report_of(&format!("http://127.0.0.1:{isolated}/?check&worker_panic"))?;
    eprintln!("isolated page, a worker panics: {failed}");
    if report_field(&failed, "error").is_none() {
        return Err(format!("a worker's panic didn't reach the page: {failed}"));
    }

    if threaded != single || fallback != single {
        return Err(format!(
            "the builds disagree: threaded {threaded}, single {single}, fallback {fallback}"
        ));
    }
    eprintln!("All three reached hash {single}.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_familys_stills_are_its_stages() {
        // This crate doesn't depend on the showcase, so it checks its copy against the source.
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/ecs-family/src/sim.rs"),
        )
        .unwrap();
        let compact: String = source.split_whitespace().collect();
        for (name, step) in FAMILY_STAGES {
            assert!(
                compact.contains(&format!("(\"{name}\",{step})")),
                "{name} at {step}"
            );
        }
    }

    #[test]
    fn the_minds_village_stills_are_its_scripts_stages() {
        // This crate doesn't depend on the showcase, so it checks its copy against the source.
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/minds-village/src/script.rs"),
        )
        .unwrap();
        let compact: String = source
            .split_whitespace()
            .collect::<String>()
            .replace('_', "");
        assert!(compact.contains("pubconstSTAGES:[Stage;17]"));
        assert!(compact.contains(&format!(
            "pubconstSECONDPASS:usize={MINDS_VILLAGE_SECOND_PASS};"
        )));
        let mut after = 0;
        for (name, steps) in MINDS_VILLAGE_STAGES {
            let named = format!("name:\"{name}\",");
            let at = compact[after..]
                .find(&named)
                .unwrap_or_else(|| panic!("{name} isn't the next stage of the script"))
                + after;
            let rest = &compact[at..];
            let end = rest.find("},").expect("the stage ends");
            assert!(
                rest[..end].ends_with(&format!("steps:{steps},")),
                "{name} plays {steps} steps"
            );
            after = at + named.len();
        }
        assert_eq!(
            MINDS_VILLAGE_STAGES
                .iter()
                .map(|stage| stage.1)
                .sum::<u64>(),
            // 9,953 in the wolf's ten and 1,900 in the second pass's seven.
            11_853
        );
    }

    #[test]
    fn the_minds_village_routines_stills_are_its_routines_scripts_stages() {
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../examples/minds-village/src/routines_script.rs"),
        )
        .unwrap();
        let compact: String = source
            .split_whitespace()
            .collect::<String>()
            .replace('_', "");
        assert!(compact.contains("pubconstROUTINESSTAGES:[MapStage;7]"));
        let named: Vec<usize> = MINDS_VILLAGE_ROUTINES_STAGES
            .iter()
            .map(|(name, _)| {
                compact
                    .find(&format!("name:\"{name}\","))
                    .unwrap_or_else(|| panic!("{name} is a stage of the routines script"))
            })
            .collect();
        assert!(named.windows(2).all(|pair| pair[0] < pair[1]), "in order");
        let end = compact.find("pubfnplayto").expect("the stages end");
        for (at, (name, steps)) in MINDS_VILLAGE_ROUTINES_STAGES.iter().enumerate() {
            let stop = named.get(at + 1).copied().unwrap_or(end);
            let total: u64 = compact[named[at]..stop]
                .split("steps:")
                .skip(1)
                .map(|rest| rest[..rest.find(',').unwrap()].parse::<u64>().unwrap())
                .sum();
            assert_eq!(total, *steps, "{name}");
        }
    }

    #[test]
    fn the_minds_village_gatherings_stills_are_its_gatherings_scripts_stages() {
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../examples/minds-village/src/gatherings_script.rs"),
        )
        .unwrap();
        let compact: String = source
            .split_whitespace()
            .collect::<String>()
            .replace('_', "");
        assert!(compact.contains("pubconstGATHERINGSSTAGES:[MapStage;8]"));
        let named: Vec<usize> = MINDS_VILLAGE_GATHERINGS_STAGES
            .iter()
            .map(|(name, _)| {
                compact
                    .find(&format!("name:\"{name}\","))
                    .unwrap_or_else(|| panic!("{name} is a stage of the gatherings script"))
            })
            .collect();
        assert!(named.windows(2).all(|pair| pair[0] < pair[1]), "in order");
        let end = compact.find("pubfnplayto").expect("the stages end");
        for (at, (name, steps)) in MINDS_VILLAGE_GATHERINGS_STAGES.iter().enumerate() {
            let stop = named.get(at + 1).copied().unwrap_or(end);
            let total: u64 = compact[named[at]..stop]
                .split("steps:")
                .skip(1)
                .map(|rest| rest[..rest.find(',').unwrap()].parse::<u64>().unwrap())
                .sum();
            assert_eq!(total, *steps, "{name}");
        }
    }

    #[test]
    fn the_minds_village_map_stills_are_its_map_scripts_stages() {
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../examples/minds-village/src/map_script.rs"),
        )
        .unwrap();
        let compact: String = source
            .split_whitespace()
            .collect::<String>()
            .replace('_', "");
        assert!(compact.contains("pubconstMAPSTAGES:[MapStage;3]"));
        let named: Vec<usize> = MINDS_VILLAGE_MAP_STAGES
            .iter()
            .map(|(name, _)| {
                compact
                    .find(&format!("name:\"{name}\","))
                    .unwrap_or_else(|| panic!("{name} is a stage of the map's script"))
            })
            .collect();
        assert!(named.windows(2).all(|pair| pair[0] < pair[1]), "in order");
        let end = compact.find("pubfnkeys").expect("the stages end");
        for (at, (name, steps)) in MINDS_VILLAGE_MAP_STAGES.iter().enumerate() {
            let stop = named.get(at + 1).copied().unwrap_or(end);
            let total: u64 = compact[named[at]..stop]
                .split("steps:")
                .skip(1)
                .map(|rest| rest[..rest.find(',').unwrap()].parse::<u64>().unwrap())
                .sum();
            assert_eq!(total, *steps, "{name}");
        }
    }

    #[test]
    fn the_sample_stills_are_its_drawn_checkpoints() {
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../examples/sample-game/tests/common/mod.rs"),
        )
        .unwrap();
        assert!(source.contains("pub const CHECKPOINTS: [usize; 6] = [1, 30, 57, 115, 180, 415];"));
        assert_eq!(SAMPLE_CHECKPOINTS, [1, 30, 57, 115, 180, 415]);
    }

    #[test]
    fn the_scale_stills_are_the_showcases() {
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/ecs-scale/src/show.rs"),
        )
        .unwrap();
        assert!(source.contains("Scene::Village { 62 } else { 30 }"));
        assert_eq!(SCALE_SCENES.map(|s| s.2), [62, 30, 30]);
    }

    #[test]
    fn the_bench_sizes_are_the_benchmarks() {
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../benches/ecs-compare/src/lib.rs"),
        )
        .unwrap();
        assert!(source.contains("pub const SIZES: [u64; 3] = [10_000, 100_000, 1_000_000];"));
        assert_eq!(BENCH_SIZES, [10_000, 100_000, 1_000_000]);
    }

    #[test]
    fn bench_web_reads_its_arguments() {
        let args: Vec<String> = ["out", "--device", "laptop", "--rounds", "3", "--check"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            BenchWeb::parse(&args),
            Ok(BenchWeb {
                folder: "out".into(),
                device: Some("laptop".into()),
                rounds: Some(3),
                save: false,
                check: true,
            })
        );
        assert!(BenchWeb::parse(&[]).is_err());
        assert!(BenchWeb::parse(&["out".into(), "--rounds".into()]).is_err());
    }

    #[test]
    fn the_minds_benchmark_page_is_asked_for_its_rounds() {
        assert_eq!(minds_bench_url(8080, None), "http://127.0.0.1:8080/");
        assert_eq!(
            minds_bench_url(8080, Some(3)),
            "http://127.0.0.1:8080/?rounds=3"
        );
    }

    #[test]
    fn the_minds_benchmark_builds_its_library_for_the_web() {
        assert_eq!(
            minds_bench_build(),
            [
                "build",
                "-p",
                "minds-bench",
                "--lib",
                "--release",
                "--target",
                "wasm32-unknown-unknown"
            ]
        );
    }

    /// This crate doesn't depend on the benchmark, so it checks the page against the source: the
    /// page calls what the library exports, and leaves its report where the driver reads it.
    #[test]
    fn the_minds_benchmark_page_calls_what_the_library_exports() {
        let bench = Path::new(env!("CARGO_MANIFEST_DIR")).join("../benches/minds");
        let page = std::fs::read_to_string(bench.join("web/index.html")).unwrap();
        let library = std::fs::read_to_string(bench.join("src/web.rs")).unwrap();
        assert!(library.contains("pub fn run_minds_bench(rounds: f64) -> String"));
        assert!(page.contains("run_minds_bench(Number(params.get('rounds') ?? '0'))"));
        assert!(page.contains(&format!("./{MINDS_BENCH_BUILD}/minds_bench.js")));
        assert!(page.contains("window.__benchText = text"));
        assert!(page.contains(&format!("window.__benchBuild = '{MINDS_BENCH_BUILD}'")));
    }

    #[test]
    fn only_line_rows_become_baseline_lines() {
        let report = "scenario | x\nLINE insert 10000 56.700\nMET true\nLINE iterate 10000 0.400\n";
        assert_eq!(
            bench_lines(report),
            "insert 10000 56.700\niterate 10000 0.400\n"
        );
    }

    #[test]
    fn the_hotreload_showcases_stills_are_its_stages() {
        // This crate doesn't depend on the showcase, so it checks its copy against the source.
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/ecs-hotreload/src/sim.rs"),
        )
        .unwrap();
        let compact: String = source.split_whitespace().collect();
        for (name, tick) in HOT_STAGES {
            assert!(
                compact.contains(&format!("(\"{name}\",{tick})")),
                "{name} at {tick}"
            );
        }
    }

    #[test]
    fn the_agent_showcases_stills_are_its_stages() {
        // This crate doesn't depend on the showcase, so it checks its copy against the source.
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/ecs-agent/src/sim.rs"),
        )
        .unwrap();
        let compact: String = source.split_whitespace().collect();
        for (name, tick) in AGENT_STAGES {
            assert!(
                compact.contains(&format!("(\"{name}\",{tick})")),
                "{name} at {tick}"
            );
        }
    }

    #[test]
    fn the_rewind_showcases_stills_are_its_stages() {
        // This crate doesn't depend on the showcase, so it checks its copy against the source.
        let source = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/ecs-rewind/src/sim.rs"),
        )
        .unwrap();
        let compact: String = source.split_whitespace().collect();
        for (name, tick) in REWIND_STAGES {
            assert!(
                compact.contains(&format!("(\"{name}\",{tick})")),
                "{name} at {tick}"
            );
        }
    }

    #[test]
    fn the_threaded_flags_declare_the_owners_maximum_and_what_workers_need() {
        let flags = threaded_rustflags();
        for wanted in [
            "+atomics",
            "--shared-memory",
            "--max-memory=1073741824",
            "--import-memory",
            "--export=__wasm_init_tls",
            "--export=__tls_base",
        ] {
            assert!(flags.contains(wanted), "{wanted}: {flags}");
        }
    }

    #[test]
    fn the_threaded_build_is_on_the_toolchain_it_was_given_with_build_std() {
        let args = threaded_build_args("nightly-x", "some-game");
        assert_eq!(&args[..2], ["run", "nightly-x"]);
        assert!(args.contains(&"some-game".to_owned()));
        assert!(args.contains(&"-Zbuild-std=std,panic_abort".to_owned()));
    }

    #[test]
    fn only_the_isolated_server_sends_the_headers() {
        assert!(isolation_headers(true).contains("Cross-Origin-Opener-Policy: same-origin"));
        assert!(isolation_headers(true).contains("Cross-Origin-Embedder-Policy: require-corp"));
        assert_eq!(isolation_headers(false), "");
    }

    #[test]
    fn modules_and_wasm_get_the_types_browsers_need() {
        assert_eq!(content_type("/a/b.js"), "text/javascript");
        assert_eq!(content_type("/a/b_bg.wasm"), "application/wasm");
        assert_eq!(content_type("/index.html"), "text/html");
    }

    #[test]
    fn requests_stay_in_the_served_folder() {
        let dir = Path::new("/srv");
        assert_eq!(served_file(dir, "/"), Some(dir.join("index.html")));
        assert_eq!(served_file(dir, "/?check"), Some(dir.join("index.html")));
        assert_eq!(served_file(dir, "/a/b.js?x"), Some(dir.join("a/b.js")));
        assert_eq!(served_file(dir, "/../secret"), None);
        assert_eq!(served_file(dir, "/a/../../secret"), None);
    }

    #[test]
    fn a_session_and_a_report_read_out_of_chromedriver_json() {
        let json = r#"{"value":{"capabilities":{},"sessionId":"abc123"}}"#;
        assert_eq!(
            json_string_field(json, "sessionId").as_deref(),
            Some("abc123")
        );
        assert_eq!(json_string_field(r#"{"value":null}"#, "value"), None);
        let json = r#"{"value":"build=threaded;reason=a \"b\" c"}"#;
        assert_eq!(
            json_string_field(json, "value").as_deref(),
            Some(r#"build=threaded;reason=a "b" c"#)
        );
    }

    #[test]
    fn an_elements_id_reads_out_of_chromedriver_json() {
        // Chromedriver 156's answer, as it came back.
        let json = r#"{"value":{"element-6066-11e4-a52e-4f735466cecf":"f.33D9249EA284F3BE29A21CAB54C035A5.d.B0401A937AB3875C6A033A014C246A24.e.2"}}"#;
        assert_eq!(
            element_id(json).as_deref(),
            Some("f.33D9249EA284F3BE29A21CAB54C035A5.d.B0401A937AB3875C6A033A014C246A24.e.2")
        );
        let json = r#"{"value":{"element-6066-11e4-a52e-4f735466cecf":"f.1.d.e-7"}}"#;
        assert_eq!(element_id(json).as_deref(), Some("f.1.d.e-7"));
        assert_eq!(element_id(r#"{"value":{"error":"no such element"}}"#), None);
    }

    #[test]
    fn the_window_grows_by_what_the_browser_keeps_for_itself() {
        // Measured: a 1920x1080 window gave the page 1894x867.
        assert_eq!(
            window_for_viewport((1920, 1080), (1894, 867), (1920, 1080)),
            (1946, 1293)
        );
        assert_eq!(
            window_for_viewport((1946, 1293), (1920, 1080), (1920, 1080)),
            (1946, 1293)
        );
        assert_eq!(viewport_of("1894x867"), Some((1894, 867)));
        assert_eq!(viewport_of("nonsense"), None);
    }

    #[test]
    fn both_builds_draw_the_crowd_stopped_at_one_step() {
        assert_eq!(
            crowd_page(8080, CROWD_STOP),
            "http://127.0.0.1:8080/?stop=240"
        );
        let dir = Path::new("/srv");
        assert_eq!(served_file(dir, "/?stop=240"), Some(dir.join("index.html")));
    }

    #[test]
    fn a_response_ends_at_its_length_even_on_an_open_connection() {
        /// Gives its bytes and then would block, as a server holding the connection open does.
        struct Open(std::io::Cursor<&'static [u8]>);
        impl Read for Open {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                match self.0.read(buffer)? {
                    0 => panic!("read past the response's length"),
                    read => Ok(read),
                }
            }
        }
        let response = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
        let mut open = Open(std::io::Cursor::new(response));
        assert_eq!(read_response(&mut open).as_deref(), Ok("hello"));
    }

    #[test]
    fn a_response_with_no_length_ends_with_its_connection() {
        let mut closed = std::io::Cursor::new(b"HTTP/1.1 200 OK\r\n\r\nhello".as_slice());
        assert_eq!(read_response(&mut closed).as_deref(), Ok("hello"));
    }

    #[test]
    fn base64_decodes_with_and_without_padding() {
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64("aGVsbG8h").unwrap(), b"hello!");
        assert_eq!(decode_base64("").unwrap(), b"");
        assert!(decode_base64("a?").is_err());
    }

    #[test]
    fn a_reports_fields_read_by_name() {
        let report = "build=single;reason=;result=12,1";
        assert_eq!(report_field(report, "build"), Some("single"));
        assert_eq!(report_field(report, "reason"), Some(""));
        assert_eq!(report_field(report, "result"), Some("12,1"));
        assert_eq!(report_field(report, "nope"), None);
    }

    #[test]
    fn a_report_has_to_match_its_build() {
        let report = |build: &str, threads: u32, ran_on: u32| {
            format!("build={build};threads={threads};result=7,{ran_on}")
        };
        assert_eq!(
            expect_report("t", &report("threaded", 4, 3), "threaded"),
            Ok(7)
        );
        assert_eq!(expect_report("t", &report("single", 1, 1), "single"), Ok(7));
        assert!(expect_report("t", &report("single", 1, 1), "threaded").is_err());
        assert!(expect_report("t", &report("threaded", 4, 1), "threaded").is_err());
        assert!(expect_report("t", &report("threaded", 1, 1), "threaded").is_err());
        assert!(expect_report("t", "error=boom", "single").is_err());
    }
}
