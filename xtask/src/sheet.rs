//! The contact sheet's server (track G, M15 wave 2): `cargo xtask asset-sheet <art>` serves a
//! game's contact sheets on this machine, and writes what the owner marks into each recipe's
//! provenance log.
//!
//! Decided in `DECISIONS.md`, 2026-11-10: "Track G wave 2, M15 the asset pipeline" (Q32: a local
//! page served by xtask; keep, reject and a note per tile are posted back and written as the
//! owner's events; this server is the only code that writes an owner's event, and a test checks
//! no other source builds one; a PNG of each sheet is kept) and "Track G, M15 the model test's
//! contact sheet, and the cut-out choice put off" (a keep on a score-only sheet copies nothing).
//!
//! The sheet's logic and its page are `engine_agent::sheet`'s. This file reads the files, makes
//! the thumbnails, listens on the loopback address only, and appends the events. That the
//! person at the page is the owner is taken on trust: the guard is on the code, not on who
//! clicks.

use crate::asset::{Art, Loaded, load, read_text, today, variant_number};
use engine_agent::bible::Date;
use engine_agent::provenance::{self, Log, OwnerKind, OwnerMark, Shown};
use engine_agent::sheet::{self, IndexEntry, Mark, Marked, Sheet, TallyRow, Tile};
use engine_core::json::{self, Json};
use engine_render::image::Image;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The longest side of a tile's thumbnail on the page, in pixels.
const THUMB: u32 = 512;

/// The side of a cell in the kept sheet picture, and the gap between cells.
const CELL: u32 = 192;
const GAP: u32 = 8;

/// The most a request's body may be: far above any sheet's marks.
const MAX_BODY: usize = 1024 * 1024;

/// A sheet with its tiles, and its tally if it has been scored.
#[derive(Clone, Debug)]
pub struct Ready {
    pub sheet: Sheet,
    pub tiles: Vec<Tile>,
    pub finished: Option<Vec<TallyRow>>,
}

/// The folder a game's sheet files are in.
pub fn sheets_dir(art: &Art) -> PathBuf {
    art.root.join("sheets")
}

/// Where a finished sheet's picture is kept: in the variants folder, which is never committed.
/// Where a production sheet's picture should live is still open.
pub fn picture_path(art: &Art, sheet: &str) -> PathBuf {
    art.root.join("variants").join(format!("{sheet}.sheet.png"))
}

/// A recipe's variants in its folder, as `(number, file)`.
fn recipe_variants(art: &Art, recipe: &str) -> Vec<(u32, String)> {
    let Ok(entries) = std::fs::read_dir(art.variants(recipe)) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            variant_number(&name).map(|number| (number, name))
        })
        .collect()
}

/// A sheet's tally as its recipes' logs record it, or none if no log shows it was scored.
fn logged(art: &Art, sheet: &Sheet) -> Result<Option<Vec<TallyRow>>, String> {
    let mut rows = Vec::new();
    for recipe in &sheet.recipes {
        let path = art.log(recipe);
        let mut row = TallyRow {
            recipe: recipe.clone(),
            shown: 0,
            kept: 0,
            rejected: 0,
        };
        if path.is_file() {
            let log =
                Log::parse(&read_text(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
            for event in &log.events {
                if event.text("sheet") != Some(sheet.id.as_str()) {
                    continue;
                }
                match event.kind.as_str() {
                    "shown" => row.shown += 1,
                    "selected" => row.kept += 1,
                    "rejected" => row.rejected += 1,
                    _ => {}
                }
            }
        }
        rows.push(row);
    }
    Ok(rows.iter().any(|row| row.shown > 0).then_some(rows))
}

/// Reads every sheet in the art folder's `sheets/`, in file order, each with its tiles and
/// whether it is already scored. Every fault is reported with its file: a sheet that doesn't
/// parse, isn't named `<id>.sheet.toml`, or names a recipe the folder doesn't have.
pub fn sheets(art: &Art, loaded: &Loaded) -> Result<Vec<Ready>, Vec<String>> {
    let dir = sheets_dir(art);
    let mut paths: Vec<PathBuf> = match std::fs::read_dir(&dir) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().ends_with(sheet::FILE_SUFFIX))
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    paths.sort();
    let mut problems = Vec::new();
    let mut ready: Vec<Ready> = Vec::new();
    for path in paths {
        let at = |problem: &dyn std::fmt::Display| format!("{}: {problem}", path.display());
        let parsed = match read_text(&path).and_then(|text| Sheet::parse(&text).map_err(|e| at(&e)))
        {
            Ok(parsed) => parsed,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name != parsed.file_name() {
            problems.push(at(&format!(
                "the sheet's id is `{}`, so its file must be named `{}`",
                parsed.id,
                parsed.file_name()
            )));
        }
        if ready.iter().any(|other| other.sheet.id == parsed.id) {
            problems.push(at(&format!("the id `{}` is already used", parsed.id)));
        }
        for recipe in &parsed.recipes {
            if !loaded.recipes.iter().any(|(_, r)| &r.id == recipe) {
                problems.push(at(&format!("no recipe has the id `{recipe}`")));
            }
        }
        let variants: Vec<(String, Vec<(u32, String)>)> = parsed
            .recipes
            .iter()
            .map(|recipe| (recipe.clone(), recipe_variants(art, recipe)))
            .collect();
        let tiles = sheet::tiles(&parsed, &variants);
        match logged(art, &parsed) {
            Ok(finished) => ready.push(Ready {
                sheet: parsed,
                tiles,
                finished,
            }),
            Err(problem) => problems.push(problem),
        }
    }
    if problems.is_empty() {
        Ok(ready)
    } else {
        Err(problems)
    }
}

/// An image shrunk to fit a square of `side` pixels, keeping its shape: each new pixel is the
/// average of the block of old ones it covers, with colour weighted by alpha so see-through
/// pixels don't tint the edge. An image already that small is returned as it is.
pub fn shrink(image: &Image, side: u32) -> Result<Image, String> {
    let (w, h) = image.size();
    let longest = w.max(h);
    if longest <= side || w == 0 || h == 0 {
        return Image::new((w, h), image.rgba().to_vec());
    }
    let scaled = |n: u32| ((u64::from(n) * u64::from(side)) / u64::from(longest)).max(1);
    let (nw, nh) = (scaled(w), scaled(h));
    let (w64, h64) = (u64::from(w), u64::from(h));
    let src = image.rgba();
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        let (y0, y1) = (y * h64 / nh, ((y + 1) * h64 / nh).max(y * h64 / nh + 1));
        for x in 0..nw {
            let (x0, x1) = (x * w64 / nw, ((x + 1) * w64 / nw).max(x * w64 / nw + 1));
            let (mut r, mut g, mut b, mut a) = (0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * w64 + sx) * 4) as usize;
                    let alpha = u64::from(src[i + 3]);
                    r += u64::from(src[i]) * alpha;
                    g += u64::from(src[i + 1]) * alpha;
                    b += u64::from(src[i + 2]) * alpha;
                    a += alpha;
                }
            }
            let count = (y1 - y0) * (x1 - x0);
            // A block with no alpha at all has no colour to average: it stays clear black.
            let channel = |sum: u64| (sum + a / 2).checked_div(a).map_or(0, |c| c.min(255) as u8);
            out.extend_from_slice(&[
                channel(r),
                channel(g),
                channel(b),
                ((a + count / 2) / count).min(255) as u8,
            ]);
        }
    }
    Image::new((nw as u32, nh as u32), out)
}

/// How many columns a sheet picture of `tiles` tiles has: 8, or fewer for a small sheet.
pub fn picture_columns(tiles: usize) -> u32 {
    (tiles.clamp(1, 8)) as u32
}

/// The picture of a sheet that is kept with the logs: every tile in its place on the sheet,
/// along the rows from the top left, each fitted into a cell over white. `thumbs` are the tiles
/// in order.
pub fn sheet_picture(thumbs: &[Image]) -> Result<Vec<u8>, String> {
    let columns = picture_columns(thumbs.len());
    let rows = (thumbs.len() as u32).div_ceil(columns).max(1);
    let (width, height) = (GAP + columns * (CELL + GAP), GAP + rows * (CELL + GAP));
    let mut canvas = vec![255u8; (width * height * 4) as usize];
    for (n, thumb) in thumbs.iter().enumerate() {
        let small = shrink(thumb, CELL)?;
        let (w, h) = small.size();
        let (column, row) = (n as u32 % columns, n as u32 / columns);
        let left = GAP + column * (CELL + GAP) + (CELL - w) / 2;
        let top = GAP + row * (CELL + GAP) + (CELL - h) / 2;
        let pixels = small.rgba();
        for y in 0..h {
            for x in 0..w {
                let s = ((y * w + x) * 4) as usize;
                let d = (((top + y) * width + left + x) * 4) as usize;
                let alpha = u32::from(pixels[s + 3]);
                for c in 0..3 {
                    // Over white: colour times alpha, plus white times what's left.
                    let over = u32::from(pixels[s + c]) * alpha + 255 * (255 - alpha);
                    canvas[d + c] = ((over + 127) / 255) as u8;
                }
            }
        }
    }
    Image::new((width, height), canvas)?.encode_png()
}

/// Writes a finished sheet into its recipes' logs: for every tile a `shown` event, and for every
/// tile the owner marked, the owner's event after it. Returns the tally.
///
/// THIS IS THE ONLY PLACE AN OWNER'S EVENT IS BUILT (`OwnerMark`); a test below holds the rest of
/// the source to that. Every log's new text is built before any is written, so a fault part-way
/// leaves the logs as they were. A sheet already scored is refused: a log only grows, and a
/// second pass would contradict the first.
pub fn finish(
    art: &Art,
    ready: &Ready,
    marks: &[Marked],
    date: Date,
) -> Result<Vec<TallyRow>, String> {
    let id = ready.sheet.id.as_str();
    if !ready.sheet.score_only {
        return Err(
            "keeps that become masters aren't built yet: only a score-only sheet can be finished"
                .into(),
        );
    }
    if ready.finished.is_some() || logged(art, &ready.sheet)?.is_some() {
        return Err("this sheet is already scored".into());
    }
    let mut writes: Vec<(PathBuf, String)> = Vec::new();
    for recipe in &ready.sheet.recipes {
        let mine: Vec<(usize, &Tile)> = ready
            .tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| &tile.recipe == recipe)
            .collect();
        if mine.is_empty() {
            continue;
        }
        let path = art.log(recipe);
        let mut text = read_text(&path)?;
        Log::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        for (place, tile) in mine {
            let shown = Shown {
                date,
                variant: tile.variant,
                tile: place,
                sheet: id,
            };
            text = provenance::append(&text, &shown.event());
            let Some(marked) = marks.iter().find(|m| m.tile == place) else {
                continue;
            };
            let owner = OwnerMark {
                date,
                kind: match marked.mark {
                    Some(Mark::Keep) => OwnerKind::Selected,
                    Some(Mark::Reject) => OwnerKind::Rejected,
                    None => OwnerKind::Note,
                },
                variant: tile.variant,
                sheet: id,
                master: None,
                note: (!marked.note.is_empty()).then_some(marked.note.as_str()),
            };
            text = provenance::append(&text, &owner.event());
        }
        writes.push((path, text));
    }
    for (path, text) in &writes {
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(sheet::tally(&ready.sheet, &ready.tiles, marks))
}

/// What the server is asked for.
struct Request {
    method: String,
    path: String,
    host: String,
    body: Vec<u8>,
}

fn read_request(stream: &TcpStream) -> Result<Request, String> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("reading the request: {e}"))?;
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return Err("not an HTTP request".into());
    };
    let (method, path) = (
        method.to_string(),
        target.split(['?', '#']).next().unwrap_or("").to_string(),
    );
    let (mut host, mut length) = (String::new(), 0usize);
    loop {
        let mut header = String::new();
        let n = reader
            .read_line(&mut header)
            .map_err(|e| format!("reading the request: {e}"))?;
        if n == 0 || header == "\r\n" || header == "\n" {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "host" => host = value.trim().to_string(),
                "content-length" => {
                    length = value
                        .trim()
                        .parse()
                        .map_err(|_| "a bad Content-Length".to_string())?;
                }
                _ => {}
            }
        }
    }
    if length > MAX_BODY {
        return Err("the request's body is too large".into());
    }
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .map_err(|e| format!("reading the request's body: {e}"))?;
    Ok(Request {
        method,
        path,
        host,
        body,
    })
}

fn respond(mut stream: &TcpStream, status: &str, kind: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

const HTML: &str = "text/html; charset=utf-8";
const JSON_TYPE: &str = "application/json";

fn refuse(stream: &TcpStream, status: &str, error: &str) {
    let body = format!("{{\"ok\":false,\"error\":{}}}", json::quote(error));
    respond(stream, status, JSON_TYPE, body.as_bytes());
}

/// Thumbnails as PNG bytes, by sheet and tile.
type Thumbs = HashMap<(String, usize), Arc<Vec<u8>>>;

/// What the running server shares between its connections.
struct State {
    art: Art,
    token: String,
    port: u16,
    ready: Mutex<Vec<Ready>>,
    /// Thumbnails made so far, as PNG bytes, by sheet and tile.
    thumbs: Mutex<Thumbs>,
    stop: AtomicBool,
    last: Mutex<Instant>,
    /// The sheets finished while this server ran.
    scored: Mutex<Vec<String>>,
}

impl State {
    fn tile_file(&self, id: &str, n: usize) -> Option<PathBuf> {
        let ready = self.ready.lock().ok()?;
        let sheet = ready.iter().find(|r| r.sheet.id == id)?;
        let tile = sheet.tiles.get(n)?;
        Some(self.art.variants(&tile.recipe).join(&tile.file))
    }

    /// The thumbnail of the tile whose file is `path`, as a PNG, made on first asking and kept.
    /// It takes the file's path so that it never needs the sheets' lock, which `finish` holds.
    fn thumb(&self, id: &str, n: usize, path: &Path) -> Result<Arc<Vec<u8>>, String> {
        let key = (id.to_string(), n);
        if let Some(found) = self.thumbs.lock().ok().and_then(|t| t.get(&key).cloned()) {
            return Ok(found);
        }
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let made = Arc::new(shrink(&Image::decode_png(&bytes)?, THUMB)?.encode_png()?);
        if let Ok(mut thumbs) = self.thumbs.lock() {
            thumbs.insert(key, Arc::clone(&made));
        }
        Ok(made)
    }

    fn handle(&self, stream: &TcpStream) {
        let request = match read_request(stream) {
            Ok(request) => request,
            Err(_) => return,
        };
        if let Ok(mut last) = self.last.lock() {
            *last = Instant::now();
        }
        // Only this machine's own name for the server is answered, so another site's page can't
        // reach it by pointing a name of its own at the loopback address.
        let allowed = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        if !allowed.contains(&request.host) {
            return respond(
                stream,
                "403 Forbidden",
                "text/plain",
                b"not this server's address",
            );
        }
        let parts: Vec<&str> = request.path.trim_matches('/').split('/').collect();
        match (request.method.as_str(), parts.as_slice()) {
            ("GET", [""]) => {
                let entries: Vec<IndexEntry> = self
                    .ready
                    .lock()
                    .map(|ready| {
                        ready
                            .iter()
                            .map(|r| IndexEntry {
                                id: r.sheet.id.clone(),
                                title: r.sheet.title.clone(),
                                tiles: r.tiles.len(),
                                finished: r.finished.is_some(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let page = sheet::index_page(&entries, &self.token);
                respond(stream, "200 OK", HTML, page.as_bytes());
            }
            ("GET", ["sheet", id]) => {
                // The page's addresses are relative, so it has to be asked for with its slash.
                if !request.path.ends_with('/') {
                    let head = format!(
                        "HTTP/1.1 308 Permanent Redirect\r\nLocation: /sheet/{id}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let mut stream = stream;
                    let _ = stream.write_all(head.as_bytes());
                    return;
                }
                let page = self.ready.lock().ok().and_then(|ready| {
                    ready.iter().find(|r| r.sheet.id == *id).map(|r| {
                        sheet::page(&r.sheet, r.tiles.len(), &self.token, r.finished.as_deref())
                    })
                });
                match page {
                    Some(page) => respond(stream, "200 OK", HTML, page.as_bytes()),
                    None => respond(stream, "404 Not Found", "text/plain", b"no such sheet"),
                }
            }
            ("GET", ["sheet", id, kind @ ("tile" | "full"), file]) => {
                let Some(n) = file
                    .strip_suffix(".png")
                    .and_then(|n| n.parse::<usize>().ok())
                else {
                    return respond(stream, "404 Not Found", "text/plain", b"no such tile");
                };
                let Some(path) = self.tile_file(id, n) else {
                    return respond(stream, "404 Not Found", "text/plain", b"no such tile");
                };
                let bytes = if *kind == "full" {
                    std::fs::read(&path)
                        .map(Arc::new)
                        .map_err(|e| format!("{}: {e}", path.display()))
                } else {
                    self.thumb(id, n, &path)
                };
                match bytes {
                    Ok(bytes) => respond(stream, "200 OK", "image/png", &bytes),
                    Err(problem) => {
                        respond(stream, "404 Not Found", "text/plain", problem.as_bytes());
                    }
                }
            }
            ("GET", ["ping"]) => respond(stream, "200 OK", "text/plain", b"ok"),
            ("POST", ["sheet", id, "finish"]) => self.finish(stream, id, &request.body),
            ("POST", ["stop"]) => {
                let asked = json::parse(&String::from_utf8_lossy(&request.body)).ok();
                let token = asked
                    .as_ref()
                    .and_then(|j| j.get("token"))
                    .and_then(Json::as_str);
                if token != Some(self.token.as_str()) {
                    return refuse(stream, "403 Forbidden", "this page is out of date");
                }
                self.stop.store(true, Ordering::SeqCst);
                respond(stream, "200 OK", JSON_TYPE, b"{\"ok\":true}");
            }
            _ => respond(stream, "404 Not Found", "text/plain", b"not found"),
        }
    }

    fn finish(&self, stream: &TcpStream, id: &str, body: &[u8]) {
        let Ok(mut ready) = self.ready.lock() else {
            return refuse(
                stream,
                "500 Internal Server Error",
                "the server's state is broken",
            );
        };
        let Some(one) = ready.iter_mut().find(|r| r.sheet.id == id) else {
            return refuse(stream, "404 Not Found", "no such sheet");
        };
        if one.finished.is_some() {
            return refuse(stream, "409 Conflict", "this sheet is already scored");
        }
        let marks =
            match sheet::read_marks(&String::from_utf8_lossy(body), &self.token, one.tiles.len()) {
                Ok(marks) => marks,
                Err(problem) => return refuse(stream, "400 Bad Request", &problem),
            };
        // The picture of what was shown is saved first: if it can't be made, nothing is written.
        let picture = one
            .tiles
            .iter()
            .enumerate()
            .map(|(n, tile)| {
                let path = self.art.variants(&tile.recipe).join(&tile.file);
                self.thumb(id, n, &path)
                    .and_then(|png| Image::decode_png(&png))
            })
            .collect::<Result<Vec<Image>, String>>()
            .and_then(|thumbs| sheet_picture(&thumbs))
            .and_then(|png| {
                let path = picture_path(&self.art, id);
                std::fs::write(&path, png).map_err(|e| format!("{}: {e}", path.display()))
            });
        if let Err(problem) = picture {
            return refuse(stream, "500 Internal Server Error", &problem);
        }
        match finish(&self.art, one, &marks, today()) {
            Ok(rows) => {
                let body = format!("{{\"ok\":true,\"tally\":{}}}", sheet::tally_json(&rows));
                one.finished = Some(rows);
                if let Ok(mut scored) = self.scored.lock() {
                    scored.push(id.to_string());
                }
                respond(stream, "200 OK", JSON_TYPE, body.as_bytes());
            }
            Err(problem) => refuse(stream, "409 Conflict", &problem),
        }
    }
}

/// How the server is run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The port to listen on; 0 lets the system pick a free one.
    pub port: u16,
    /// Open the index in the default browser once listening.
    pub open: bool,
    /// Stop after this long with no request. An open page asks for `ping` twice a minute, so
    /// this is how long the server outlives its last open tab.
    pub idle: Duration,
}

/// The port the command uses unless told another. The number is the builder's. It is fixed so
/// that marks waiting in the browser, which are kept per address, survive a restart.
pub const DEFAULT_PORT: u16 = 8621;

/// How long the command's server outlives its last open tab. The length is the builder's.
pub const DEFAULT_IDLE: Duration = Duration::from_secs(30 * 60);

/// A server bound and ready to run.
pub struct Server {
    listener: TcpListener,
    state: Arc<State>,
    options: Options,
}

/// A token for one run of the server, so a post has to come from a page this run served.
fn new_token() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seed = format!("{nanos}-{}-{:p}", std::process::id(), &nanos);
    format!(
        "{:016x}{:016x}",
        engine_core::xxh3::xxh3_64(seed.as_bytes()),
        engine_core::xxh3::xxh3_64_with_seed(seed.as_bytes(), 0x5eed)
    )
}

impl Server {
    /// Reads the art folder and its sheets and starts listening on the loopback address.
    pub fn bind(art: &Art, options: &Options) -> Result<Server, String> {
        let loaded = load(art).map_err(|problems| problems.join("\n"))?;
        let ready = sheets(art, &loaded).map_err(|problems| problems.join("\n"))?;
        if ready.is_empty() {
            return Err(format!(
                "no sheets: put a `<id>{}` file in {}",
                sheet::FILE_SUFFIX,
                sheets_dir(art).display()
            ));
        }
        let listener = TcpListener::bind(("127.0.0.1", options.port))
            .map_err(|e| format!("127.0.0.1:{}: {e}", options.port))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Server {
            listener,
            state: Arc::new(State {
                art: art.clone(),
                token: new_token(),
                port,
                ready: Mutex::new(ready),
                thumbs: Mutex::new(HashMap::new()),
                stop: AtomicBool::new(false),
                last: Mutex::new(Instant::now()),
                scored: Mutex::new(Vec::new()),
            }),
            options: options.clone(),
        })
    }

    /// The address of the index page.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.state.port)
    }

    /// The token the pages post with. For tests, which stand in for a page.
    #[cfg(test)]
    fn token(&self) -> String {
        self.state.token.clone()
    }

    /// Answers requests until the index page's stop button is pressed, or nothing has asked for
    /// anything for the idle time. Returns a line saying which sheets were scored.
    pub fn run(self) -> String {
        loop {
            if self.state.stop.load(Ordering::SeqCst) {
                break;
            }
            let idle = self
                .state
                .last
                .lock()
                .map_or(Duration::ZERO, |last| last.elapsed());
            if idle >= self.options.idle {
                break;
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let state = Arc::clone(&self.state);
                    std::thread::spawn(move || {
                        // A browser may open a connection and send nothing; don't wait on it.
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                        state.handle(&stream);
                    });
                }
                Err(_) => std::thread::sleep(Duration::from_millis(25)),
            }
        }
        // Let a reply in flight (the stop's own) get out before the process ends.
        std::thread::sleep(Duration::from_millis(200));
        let scored = self
            .state
            .scored
            .lock()
            .map(|scored| scored.clone())
            .unwrap_or_default();
        if scored.is_empty() {
            "The sheet server stopped. No sheet was scored.".to_string()
        } else {
            format!(
                "The sheet server stopped. Scored: {}. The marks are in each recipe's log.",
                scored.join(", ")
            )
        }
    }
}

/// Opens an address in the default browser. Windows only; elsewhere the address is just printed.
fn open_in_browser(url: &str) {
    if cfg!(windows) {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
}

/// `asset-sheet`: serves the art folder's contact sheets until stopped.
pub fn serve(art: &Path, options: &Options) -> Result<String, String> {
    let server = Server::bind(&Art::new(art), options)?;
    eprintln!(
        "Contact sheets are at {} (this machine only). Stop with the button on that page, or Ctrl+C.",
        server.url()
    );
    if options.open {
        open_in_browser(&server.url());
    }
    Ok(server.run())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comfy_runner::tests::VIEW_PNG;
    use crate::http::Client;
    use engine_agent::bible::Bible;
    use engine_agent::recipe::Recipe;

    const MINIMAL: &str = include_str!("../../engine/agent/tests/fixtures/minimal.toml");
    const BOTTLE: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-bottle.recipe.toml");
    const WORKFLOW: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/recipes/templates/sprite.api.json");
    const PIPELINE: &str = include_str!("../../engine/agent/tests/fixtures/recipes/pipeline.toml");
    const WEIGHTS: &str = "format = 1\n\n[[weights]]\nfile = \"checkpoints/placeholder.safetensors\"\nsha256 = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"\nlicence = \"A Test Licence\"\nlicence_read = \"2026-11-10\"\nsource = \"https://example.com/placeholder\"\n";
    const SHEET: &str = "format = 1\nid = \"test-jars\"\ntitle = \"Model test: jars\"\nblind = true\nscore_only = true\nper_recipe = 3\nrecipes = [\"test-bottle\", \"test-flask\"]\n";

    fn put(art: &Art, path: &str, bytes: &[u8]) {
        let path = art.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// A PNG of one flat colour, so each variant's file is its own.
    fn flat(size: (u32, u32), rgba: [u8; 4]) -> Vec<u8> {
        let pixels: Vec<u8> = (0..size.0 * size.1).flat_map(|_| rgba).collect();
        Image::new(size, pixels).unwrap().encode_png().unwrap()
    }

    /// A fresh art folder with two model recipes, four variants of each with their logs, and
    /// one blind, score-only sheet over both.
    fn art(name: &str) -> Art {
        let root = std::env::temp_dir().join(format!("xtask-sheet-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let art = Art::new(root);
        put(&art, "bible.toml", MINIMAL.as_bytes());
        put(&art, "pipeline.toml", PIPELINE.as_bytes());
        put(&art, "templates/sprite.api.json", WORKFLOW);
        put(&art, "templates/weights.toml", WEIGHTS.as_bytes());
        put(&art, "sheets/test-jars.sheet.toml", SHEET.as_bytes());
        let bible = Bible::parse(MINIMAL).unwrap();
        for (i, id) in ["test-bottle", "test-flask"].into_iter().enumerate() {
            let text = BOTTLE.replace("id = \"test-bottle\"", &format!("id = \"{id}\""));
            put(
                &art,
                &format!("recipes/prop/{id}.recipe.toml"),
                text.as_bytes(),
            );
            let recipe = Recipe::parse(&text).unwrap();
            put(
                &art,
                &format!("variants/{id}/{id}.prov.toml"),
                provenance::header(&recipe, &bible).as_bytes(),
            );
            for v in 0..4u8 {
                let png = flat((8, 8), [40 * v, 200 * i as u8, 90, 255]);
                put(&art, &format!("variants/{id}/v{v:03}.png"), &png);
            }
        }
        art
    }

    fn options() -> Options {
        Options {
            port: 0,
            open: false,
            idle: Duration::from_secs(60),
        }
    }

    fn log_of(art: &Art, recipe: &str) -> Log {
        Log::parse(&std::fs::read_to_string(art.log(recipe)).unwrap()).unwrap()
    }

    #[test]
    fn a_folders_sheets_are_read_with_their_tiles() {
        let art = art("read");
        let loaded = load(&art).unwrap();
        let ready = sheets(&art, &loaded).unwrap();
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sheet.id, "test-jars");
        assert_eq!(
            ready[0].tiles.len(),
            6,
            "the first three of each recipe's four"
        );
        assert!(ready[0].tiles.iter().all(|t| t.variant < 3));
        assert!(ready[0].finished.is_none());
        assert_eq!(
            picture_path(&art, "test-jars"),
            art.root.join("variants").join("test-jars.sheet.png")
        );
    }

    #[test]
    fn a_sheets_faults_are_reported_with_its_file() {
        let art = art("faults");
        put(
            &art,
            "sheets/other.sheet.toml",
            SHEET.replace("test-flask", "test-missing").as_bytes(),
        );
        put(&art, "sheets/broken.sheet.toml", b"format = 1\nid = \n");
        put(&art, "sheets/notes.txt", b"not a sheet");
        let problems = sheets(&art, &load(&art).unwrap()).unwrap_err();
        let has = |part: &str| problems.iter().any(|p| p.contains(part));
        assert!(has("broken.sheet.toml: line 2: "), "{problems:#?}");
        assert!(has(
            "other.sheet.toml: the sheet's id is `test-jars`, so its file must be named `test-jars.sheet.toml`"
        ));
        assert!(has("other.sheet.toml: no recipe has the id `test-missing`"));
        assert!(has(
            "test-jars.sheet.toml: the id `test-jars` is already used"
        ));
        assert_eq!(problems.len(), 4, "{problems:#?}");
    }

    #[test]
    fn an_image_is_shrunk_to_fit_and_keeps_its_shape() {
        let wide = Image::decode_png(&flat((40, 20), [10, 20, 30, 255])).unwrap();
        let small = shrink(&wide, 10).unwrap();
        assert_eq!(small.size(), (10, 5));
        assert!(
            small.rgba().chunks(4).all(|p| p == [10, 20, 30, 255]),
            "a flat colour stays flat"
        );
        assert_eq!(
            shrink(&wide, 64).unwrap().size(),
            (40, 20),
            "never made bigger"
        );
        let recorded = Image::decode_png(VIEW_PNG).unwrap();
        assert_eq!(shrink(&recorded, 16).unwrap().size(), (16, 16));
    }

    #[test]
    fn see_through_pixels_do_not_tint_a_shrunk_edge() {
        // Two pixels side by side: solid red, and fully clear green. Their average is half
        // see-through red, not a brown.
        let pair = Image::new((2, 1), vec![255, 0, 0, 255, 0, 255, 0, 0]).unwrap();
        let one = shrink(&pair, 1).unwrap();
        assert_eq!(one.size(), (1, 1));
        assert_eq!(one.rgba(), [255, 0, 0, 128]);
        let clear = Image::new((2, 1), vec![9, 9, 9, 0, 9, 9, 9, 0]).unwrap();
        assert_eq!(shrink(&clear, 1).unwrap().rgba(), [0, 0, 0, 0]);
    }

    #[test]
    fn the_kept_picture_has_a_cell_for_every_tile() {
        assert_eq!(picture_columns(1), 1);
        assert_eq!(picture_columns(6), 6);
        assert_eq!(picture_columns(48), 8);
        let tile = |rgba| Image::decode_png(&flat((8, 8), rgba)).unwrap();
        let ten: Vec<Image> = (0..10).map(|n| tile([n * 20, 0, 0, 255])).collect();
        let picture = Image::decode_png(&sheet_picture(&ten).unwrap()).unwrap();
        // Eight columns and two rows of 192-pixel cells with 8-pixel gaps.
        assert_eq!(picture.size(), (8 + 8 * 200, 8 + 2 * 200));
        let at = |x: u32, y: u32| {
            let i = ((y * picture.size().0 + x) * 4) as usize;
            picture.rgba()[i..i + 4].to_vec()
        };
        assert_eq!(at(0, 0), [255, 255, 255, 255], "white between the cells");
        // An 8-pixel tile sits in the middle of its cell: tile 1 is the second cell of row one.
        let middle = 8 + 96;
        assert_eq!(at(200 + middle, middle), [20, 0, 0, 255]);
        assert_eq!(
            at(200 + middle, 200 + middle),
            [180, 0, 0, 255],
            "tile 9, row two"
        );
        // A see-through tile shows the white under it.
        let ghost = sheet_picture(&[tile([0, 0, 0, 0])]).unwrap();
        let ghost = Image::decode_png(&ghost).unwrap();
        assert!(ghost.rgba().chunks(4).all(|p| p == [255, 255, 255, 255]));
    }

    #[test]
    fn finishing_a_sheet_writes_what_was_shown_and_the_owners_marks() {
        let art = art("finish");
        let ready = sheets(&art, &load(&art).unwrap()).unwrap().remove(0);
        let before = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        // Keep tile 0, reject tile 1 with a note, and leave a note alone on tile 2.
        let marks = [
            Marked {
                tile: 0,
                mark: Some(Mark::Keep),
                note: String::new(),
            },
            Marked {
                tile: 1,
                mark: Some(Mark::Reject),
                note: "muddy".into(),
            },
            Marked {
                tile: 2,
                mark: None,
                note: "odd \"lid\"".into(),
            },
        ];
        let date = Date::parse("2026-11-11").unwrap();
        let rows = finish(&art, &ready, &marks, date).unwrap();
        assert_eq!(rows.iter().map(|r| r.shown).sum::<usize>(), 6);
        assert_eq!(rows.iter().map(|r| r.kept).sum::<usize>(), 1);
        assert_eq!(rows.iter().map(|r| r.rejected).sum::<usize>(), 1);

        // Each log grew, keeping what it had, and every tile is recorded as shown in its place.
        let after = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        assert!(after.starts_with(&before) && after.len() > before.len());
        let mut shown = Vec::new();
        let mut owners = Vec::new();
        for recipe in ["test-bottle", "test-flask"] {
            for event in &log_of(&art, recipe).events {
                assert_eq!(event.text("sheet"), Some("test-jars"));
                assert_eq!(event.date, date);
                let variant = u32::try_from(event.integer("variant").unwrap()).unwrap();
                if event.kind == "shown" {
                    assert_eq!(event.actor, provenance::Actor::Tool);
                    shown.push((event.integer("tile").unwrap(), recipe, variant));
                } else {
                    assert_eq!(event.actor, provenance::Actor::Owner);
                    assert_eq!(event.text("master"), None, "a score copies nothing");
                    owners.push((
                        recipe,
                        variant,
                        event.kind.clone(),
                        event.text("note").map(str::to_owned),
                    ));
                }
            }
        }
        shown.sort();
        let places: Vec<i64> = shown.iter().map(|s| s.0).collect();
        assert_eq!(places, [0, 1, 2, 3, 4, 5]);
        for (place, recipe, variant) in &shown {
            let tile = &ready.tiles[*place as usize];
            assert_eq!((tile.recipe.as_str(), tile.variant), (*recipe, *variant));
        }
        // The owner's three events are on the tiles that were marked, each after its `shown`.
        let expected: Vec<(&str, u32, String, Option<String>)> = [
            (0usize, "selected", None),
            (1, "rejected", Some("muddy".to_owned())),
            (2, "note", Some("odd \"lid\"".to_owned())),
        ]
        .into_iter()
        .map(|(place, kind, note)| {
            let tile = &ready.tiles[place];
            (tile.recipe.as_str(), tile.variant, kind.to_owned(), note)
        })
        .collect();
        owners.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(owners, expected);
        assert!(!art.masters().exists(), "nothing was copied to the masters");

        // The logs now say the sheet is scored, with the same tally, and it can't be done twice.
        let again = sheets(&art, &load(&art).unwrap()).unwrap().remove(0);
        assert_eq!(again.finished, Some(rows));
        assert_eq!(
            finish(&art, &ready, &marks, date).unwrap_err(),
            "this sheet is already scored"
        );
    }

    #[test]
    fn a_sheet_whose_keeps_would_be_real_is_not_finished_yet() {
        let art = art("real");
        put(
            &art,
            "sheets/test-jars.sheet.toml",
            SHEET.replace("score_only = true\n", "").as_bytes(),
        );
        let ready = sheets(&art, &load(&art).unwrap()).unwrap().remove(0);
        let before = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        let error = finish(&art, &ready, &[], Date::parse("2026-11-11").unwrap()).unwrap_err();
        assert_eq!(
            error,
            "keeps that become masters aren't built yet: only a score-only sheet can be finished"
        );
        assert_eq!(
            std::fs::read_to_string(art.log("test-bottle")).unwrap(),
            before
        );
    }

    #[test]
    fn the_server_serves_a_blind_sheet_and_takes_its_marks_once() {
        let art = art("serve");
        let server = Server::bind(&art, &options()).unwrap();
        let (url, token) = (server.url(), server.token());
        let ready = sheets(&art, &load(&art).unwrap()).unwrap().remove(0);
        let running = std::thread::spawn(move || server.run());
        let client = Client::new(url.trim_end_matches('/')).unwrap();

        let index = client.get("/").unwrap();
        assert_eq!(index.status, 200);
        assert!(index.text().contains("Model test: jars"));
        assert!(index.text().contains("6 tiles"));

        let page = client.get("/sheet/test-jars/").unwrap();
        assert_eq!((page.status, page.content_type.as_str()), (200, HTML));
        let text = page.text();
        assert!(text.contains("const tiles = 6;"));
        assert!(
            !text.contains("test-bottle") && !text.contains("test-flask"),
            "blind"
        );
        assert_eq!(
            client.get("/sheet/test-jars").unwrap().status,
            308,
            "sent to the page's slash"
        );
        assert_eq!(client.get("/sheet/nope/").unwrap().status, 404);
        assert_eq!(client.get("/ping").unwrap().text(), "ok");

        // A tile's thumbnail is a PNG; its full image is the variant's file, byte for byte.
        let thumb = client.get("/sheet/test-jars/tile/0.png").unwrap();
        assert_eq!(
            (thumb.status, thumb.content_type.as_str()),
            (200, "image/png")
        );
        assert_eq!(Image::decode_png(&thumb.body).unwrap().size(), (8, 8));
        let full = client.get("/sheet/test-jars/full/3.png").unwrap();
        let tile = &ready.tiles[3];
        assert_eq!(
            full.body,
            std::fs::read(art.variants(&tile.recipe).join(&tile.file)).unwrap()
        );
        assert_eq!(
            client.get("/sheet/test-jars/tile/6.png").unwrap().status,
            404
        );
        assert_eq!(
            client.get("/sheet/test-jars/tile/x.png").unwrap().status,
            404
        );
        assert_eq!(
            client
                .get("/sheet/test-jars/full/../../bible.toml")
                .unwrap()
                .status,
            404
        );

        // Marks without this run's token are refused and write nothing.
        let post = |body: &str| {
            client
                .post(
                    "/sheet/test-jars/finish",
                    "application/json",
                    body.as_bytes(),
                )
                .unwrap()
        };
        let stale = post(r#"{"token": "nope", "marks": [{"tile": 0, "mark": "keep"}]}"#);
        assert_eq!(stale.status, 400);
        assert!(stale.text().contains("out of date"), "{}", stale.text());
        assert!(log_of(&art, "test-bottle").events.is_empty());
        assert!(log_of(&art, "test-flask").events.is_empty());

        // With it, they are written, the tally comes back, and the picture is kept.
        let body = format!(
            r#"{{"token": "{token}", "marks": [{{"tile": 0, "mark": "keep", "note": "good"}}, {{"tile": 5, "mark": "reject"}}]}}"#
        );
        let done = post(&body);
        assert_eq!(done.status, 200, "{}", done.text());
        let answer = json::parse(&done.text()).unwrap();
        assert_eq!(answer.get("ok").and_then(Json::as_bool), Some(true));
        let tally = answer.get("tally").and_then(Json::as_array).unwrap();
        assert_eq!(tally.len(), 2);
        let kept: u64 = tally
            .iter()
            .filter_map(|r| r.get("kept").and_then(Json::as_u64))
            .sum();
        let shown: u64 = tally
            .iter()
            .filter_map(|r| r.get("shown").and_then(Json::as_u64))
            .sum();
        assert_eq!((kept, shown), (1, 6));
        let events =
            log_of(&art, "test-bottle").events.len() + log_of(&art, "test-flask").events.len();
        assert_eq!(events, 8, "six shown, two of the owner's");
        let picture =
            Image::decode_png(&std::fs::read(picture_path(&art, "test-jars")).unwrap()).unwrap();
        assert_eq!(picture.size(), (8 + 6 * 200, 8 + 200));

        // Once scored it can't be scored again, and its page carries the tally.
        assert_eq!(post(&body).status, 409);
        assert!(
            client
                .get("/sheet/test-jars/")
                .unwrap()
                .text()
                .contains("const done = [{")
        );
        assert!(client.get("/").unwrap().text().contains("scored"));

        // Stopping needs the token too.
        let stop = |body: &str| {
            client
                .post("/stop", "application/json", body.as_bytes())
                .unwrap()
                .status
        };
        assert_eq!(stop(r#"{"token": "nope"}"#), 403);
        assert_eq!(stop(&format!(r#"{{"token": "{token}"}}"#)), 200);
        let said = running.join().unwrap();
        assert_eq!(
            said,
            "The sheet server stopped. Scored: test-jars. The marks are in each recipe's log."
        );
    }

    #[test]
    fn a_request_under_another_name_is_not_answered() {
        let art = art("host");
        let server = Server::bind(&art, &options()).unwrap();
        let (url, token) = (server.url(), server.token());
        let port: u16 = url
            .trim_end_matches('/')
            .rsplit(':')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let running = std::thread::spawn(move || server.run());
        // The same server, asked for as some other site's name.
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            stream,
            "GET / HTTP/1.1\r\nHost: evil.example:{port}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 403 "), "{reply}");
        let client = Client::new(url.trim_end_matches('/')).unwrap();
        let body = format!(r#"{{"token": "{token}"}}"#);
        assert_eq!(
            client
                .post("/stop", "application/json", body.as_bytes())
                .unwrap()
                .status,
            200
        );
        assert_eq!(
            running.join().unwrap(),
            "The sheet server stopped. No sheet was scored."
        );
    }

    #[test]
    fn a_server_nobody_asks_anything_stops_by_itself() {
        let art = art("idle");
        let mut quick = options();
        quick.idle = Duration::from_millis(150);
        let server = Server::bind(&art, &quick).unwrap();
        assert_eq!(
            server.run(),
            "The sheet server stopped. No sheet was scored."
        );
    }

    #[test]
    fn a_folder_with_no_sheets_has_nothing_to_serve() {
        let art = art("none");
        std::fs::remove_dir_all(sheets_dir(&art)).unwrap();
        let Err(error) = Server::bind(&art, &options()) else {
            panic!("bound");
        };
        assert!(
            error.starts_with("no sheets: put a `<id>.sheet.toml` file in "),
            "{error}"
        );
    }

    /// Every `.rs` file under `dir`, skipping build output.
    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !matches!(
                    name.as_str(),
                    "target" | ".git" | ".claude" | "node_modules"
                ) {
                    sources(&path, out);
                }
            } else if name.ends_with(".rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn only_this_server_writes_an_owners_event() {
        // The guard Q32 asks for: no other source builds one of the owner's events. A source is
        // checked up to its test module; tests may spell an owner's event out to check a reader.
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut files = Vec::new();
        for top in ["engine", "xtask", "examples"] {
            sources(&repo.join(top), &mut files);
        }
        assert!(files.len() > 50, "the walk found the sources");
        let allowed = [
            // Where the type and the actor's name are defined.
            repo.join("engine")
                .join("agent")
                .join("src")
                .join("provenance.rs"),
            // This server.
            repo.join("xtask").join("src").join("sheet.rs"),
        ];
        let owner_text = ["actor = \\\"owner\\\"", "actor = \"owner\""];
        let mut found = Vec::new();
        for path in &files {
            let in_tests_folder = path.components().any(|c| c.as_os_str() == "tests");
            if allowed.contains(path) || in_tests_folder {
                continue;
            }
            let text = std::fs::read_to_string(path).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap_or("");
            if code.contains("OwnerMark")
                || code.contains("Actor::Owner")
                || owner_text.iter().any(|needle| code.contains(needle))
            {
                found.push(path.strip_prefix(repo).unwrap().display().to_string());
            }
        }
        assert_eq!(
            found,
            [] as [String; 0],
            "these sources build an owner's event"
        );
        // The check can see what it looks for: both allowed files do name the type.
        for path in &allowed {
            assert!(std::fs::read_to_string(path).unwrap().contains("OwnerMark"));
        }
    }
}
