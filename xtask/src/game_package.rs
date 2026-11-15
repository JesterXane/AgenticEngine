//! `cargo xtask package-game <game folder> [--release]`: a game that lives outside the engine,
//! built and packed for itch.io from its own folder (track G, engine gap 2; design
//! `docs/design/g-game-packaging.md`, decided Nov 15, Q1 (a): xtask learns an outside crate).
//!
//! The game says what its upload holds in one package file, `web/package.toml`, read with the
//! engine's TOML subset (`engine_agent::doc`). Its layout is mine, not asked:
//!
//! ```toml
//! format = 1
//! page = "index.html"            # in web/, published as index.html
//! page_files = ["style.css"]     # optional: other files in web/, published under their names
//! art = "art"                    # the art folder the ship gate checks, from the game's folder
//! whole_budget = 50000000        # unpacked bytes, 10^6 to the MB
//! first_load_budget = 20000000  # optional: the engine's 20 MB when left out
//! first_load_groups = ["title"]  # optional: the groups whose packs are in the first load
//! itch_project = "user/game"     # optional, with itch_channel: where `upload-itch` pushes
//! itch_channel = "html5"
//!
//! [[pack]]                       # optional, one per .pck file
//! file = "title.pck"
//! group = "title"
//! atlases = ["art/title.atlas"]  # pack-atlas manifests, from the game's folder
//! sounds = ["art/masters/sfx/bell.flac"]
//! files = ["data/strings.txt"]   # any other file, as it is
//! ```

use engine_agent::doc::{self, Entry, Item, Table};
use std::path::{Path, PathBuf};

use crate::web::Budgets;

/// Where a game keeps its package file, from its folder.
pub const PACKAGE_FILE: &str = "web/package.toml";

/// The package file format this engine reads.
pub const FORMAT: i64 = 1;

/// One `.pck` file: its name in the upload, its loading group, and what goes in it, each a path
/// from the game's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackDef {
    pub file: String,
    pub group: String,
    pub atlases: Vec<String>,
    pub sounds: Vec<String>,
    pub files: Vec<String>,
}

/// A game's package file, read with [`PackageFile::parse`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageFile {
    /// The page, in `web/`, published as `index.html`.
    pub page: String,
    /// Other files in `web/`, published under their names there.
    pub page_files: Vec<String>,
    /// The art folder, from the game's folder.
    pub art: String,
    pub budgets: Budgets,
    pub first_load_groups: Vec<String>,
    pub packs: Vec<PackDef>,
    /// Where `upload-itch` pushes the zip, if the game says.
    pub itch: Option<ItchTarget>,
}

/// The game's itch.io project and channel, for butler's `push <zip> <user/game>:<channel>`
/// (itch.io, "Pushing builds", https://itch.io/docs/butler/pushing.html: the project is
/// `user/game`, "all lower-case").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItchTarget {
    pub project: String,
    pub channel: String,
}

impl ItchTarget {
    /// butler's target: `user/game:channel`.
    pub fn push_target(&self) -> String {
        format!("{}:{}", self.project, self.channel)
    }
}

/// Whether `s` is a lower-case itch.io name: letters, digits, `-` and `_`.
fn itch_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Whether `path` is a relative path inside its folder: `/`-separated, with no empty, `.` or
/// `..` segment, no `\` and no drive.
pub fn relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

/// Whether `id` is a group name: ASCII letters, digits, `-` and `_`.
fn group_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn at(line: usize, message: impl std::fmt::Display) -> String {
    format!("{PACKAGE_FILE}: line {line}: {message}")
}

/// The keys of `table` this reader knows; any other is an error naming its line.
fn only_keys(table: &Table, known: &[&str], what: &str) -> Result<(), String> {
    for (key, entry) in table.iter() {
        if !known.contains(&key) {
            return Err(at(
                entry.line,
                format!(
                    "`{key}` isn't a key {what} takes; it takes {}",
                    known.join(", ")
                ),
            ));
        }
    }
    Ok(())
}

fn string<'a>(entry: &'a Entry, key: &str) -> Result<&'a str, String> {
    match &entry.item {
        Item::Str(s) => Ok(s),
        _ => Err(at(entry.line, format!("`{key}` is a string"))),
    }
}

fn strings(entry: &Entry, key: &str) -> Result<Vec<String>, String> {
    match &entry.item {
        Item::Array(array) if !array.of_tables => array
            .items
            .iter()
            .map(|item| string(item, key).map(str::to_owned))
            .collect(),
        _ => Err(at(entry.line, format!("`{key}` is a list of strings"))),
    }
}

fn path(entry: &Entry, key: &str) -> Result<String, String> {
    let value = string(entry, key)?;
    if relative_path(value) {
        Ok(value.to_owned())
    } else {
        Err(at(
            entry.line,
            format!("`{key}` {value:?} isn't a relative path inside its folder"),
        ))
    }
}

fn paths(entry: &Entry, key: &str) -> Result<Vec<String>, String> {
    let values = strings(entry, key)?;
    match values.iter().find(|v| !relative_path(v)) {
        Some(bad) => Err(at(
            entry.line,
            format!("`{key}` holds {bad:?}, which isn't a relative path inside its folder"),
        )),
        None => Ok(values),
    }
}

fn budget(entry: &Entry, key: &str) -> Result<u64, String> {
    match entry.item {
        Item::Int(n) if n > 0 => Ok(n as u64),
        _ => Err(at(
            entry.line,
            format!("`{key}` is a whole number of bytes above 0"),
        )),
    }
}

fn required<'a>(table: &'a Table, key: &str) -> Result<&'a Entry, String> {
    table
        .get(key)
        .ok_or_else(|| at(1, format!("the package file needs `{key}`")))
}

fn pack(entry: &Entry) -> Result<PackDef, String> {
    let Item::Table(table) = &entry.item else {
        return Err(at(entry.line, "`pack` is written as `[[pack]]` tables"));
    };
    only_keys(
        table,
        &["file", "group", "atlases", "sounds", "files"],
        "a pack",
    )?;
    let file_entry = table
        .get("file")
        .ok_or_else(|| at(entry.line, "a pack needs its `file`"))?;
    let file = string(file_entry, "file")?.to_owned();
    // A bare name ending `.pck`, which itch.io gzips in transit (engine/host/src/pack.rs).
    if !relative_path(&file) || file.contains('/') || !file.ends_with(".pck") || file == ".pck" {
        return Err(at(
            file_entry.line,
            format!("the pack file {file:?} is a bare file name ending in .pck"),
        ));
    }
    let group_entry = table
        .get("group")
        .ok_or_else(|| at(entry.line, format!("the pack {file} needs its `group`")))?;
    let group = string(group_entry, "group")?.to_owned();
    if !group_id(&group) {
        return Err(at(
            group_entry.line,
            format!("the group {group:?} is letters, digits, - and _"),
        ));
    }
    let list = |key: &str| table.get(key).map_or(Ok(Vec::new()), |e| paths(e, key));
    let (atlases, sounds, files) = (list("atlases")?, list("sounds")?, list("files")?);
    if let Some(sound) = sounds.iter().find(|s| !s.ends_with(".flac")) {
        return Err(at(
            table.get("sounds").map_or(entry.line, |e| e.line),
            format!(
                "the sound {sound:?} isn't a FLAC master: effects ship as their FLAC masters (DECISIONS.md, 2026-11-11); put other files under `files`"
            ),
        ));
    }
    if atlases.is_empty() && sounds.is_empty() && files.is_empty() {
        return Err(at(
            entry.line,
            format!("the pack {file} holds nothing: give it `atlases`, `sounds` or `files`"),
        ));
    }
    Ok(PackDef {
        file,
        group,
        atlases,
        sounds,
        files,
    })
}

impl PackageFile {
    /// Reads a package file. Errors name the file and the line.
    pub fn parse(text: &str) -> Result<PackageFile, String> {
        let table = doc::parse(text).map_err(|e| format!("{PACKAGE_FILE}: {e}"))?;
        only_keys(
            &table,
            &[
                "format",
                "page",
                "page_files",
                "art",
                "whole_budget",
                "first_load_budget",
                "first_load_groups",
                "pack",
                "itch_project",
                "itch_channel",
            ],
            "the package file",
        )?;
        let format = required(&table, "format")?;
        if format.item != Item::Int(FORMAT) {
            return Err(at(
                format.line,
                format!("this engine reads package files of `format = {FORMAT}`"),
            ));
        }
        let page = path(required(&table, "page")?, "page")?;
        let page_files = match table.get("page_files") {
            Some(e) => paths(e, "page_files")?,
            None => Vec::new(),
        };
        for name in &page_files {
            if name == "index.html" || name == "loader.js" || *name == page {
                return Err(at(
                    table.get("page_files").map_or(1, |e| e.line),
                    format!(
                        "{name:?} can't be a page file: the upload's index.html is the page and its loader.js is the engine's"
                    ),
                ));
            }
        }
        let art = path(required(&table, "art")?, "art")?;
        let whole_entry = required(&table, "whole_budget")?;
        let whole = budget(whole_entry, "whole_budget")?;
        // The game's to set, with no ceiling; the engine's 20 MB when it sets none (the owner,
        // Nov 15).
        let first_load = match table.get("first_load_budget") {
            Some(first_entry) => {
                let first_load = budget(first_entry, "first_load_budget")?;
                if first_load > whole {
                    return Err(at(
                        first_entry.line,
                        format!(
                            "the first load's budget ({first_load}) is more than the whole upload's ({whole})"
                        ),
                    ));
                }
                first_load
            }
            None => crate::web::FIRST_LOAD_BUDGET,
        };
        let packs = match table.get("pack") {
            Some(Entry {
                item: Item::Array(array),
                ..
            }) if array.of_tables => array.items.iter().map(pack).collect::<Result<_, _>>()?,
            Some(e) => return Err(at(e.line, "`pack` is written as `[[pack]]` tables")),
            None => Vec::new(),
        };
        let mut seen: Vec<&str> = Vec::new();
        for p in &packs {
            if seen.contains(&p.file.as_str()) {
                return Err(format!(
                    "{PACKAGE_FILE}: the pack {} is named twice",
                    p.file
                ));
            }
            seen.push(&p.file);
        }
        let first_load_groups = match table.get("first_load_groups") {
            Some(e) => {
                let groups = strings(e, "first_load_groups")?;
                if let Some(g) = groups
                    .iter()
                    .find(|g| !packs.iter().any(|p| p.group == **g))
                {
                    return Err(at(
                        e.line,
                        format!("no pack is in the group {g:?} the first load names"),
                    ));
                }
                groups
            }
            None => Vec::new(),
        };
        let itch = match (table.get("itch_project"), table.get("itch_channel")) {
            (None, None) => None,
            (Some(project), Some(channel)) => {
                let p = string(project, "itch_project")?;
                if !matches!(p.split_once('/'), Some((user, game)) if itch_name(user) && itch_name(game))
                {
                    return Err(at(
                        project.line,
                        format!(
                            "`itch_project` {p:?} is the game's itch.io project as user/game, all lower-case"
                        ),
                    ));
                }
                let c = string(channel, "itch_channel")?;
                if !itch_name(c) {
                    return Err(at(
                        channel.line,
                        format!(
                            "`itch_channel` {c:?} is a channel name: lower-case letters, digits, - and _"
                        ),
                    ));
                }
                Some(ItchTarget {
                    project: p.to_owned(),
                    channel: c.to_owned(),
                })
            }
            (Some(e), None) | (None, Some(e)) => {
                return Err(at(
                    e.line,
                    "`itch_project` and `itch_channel` are given both or neither",
                ));
            }
        };
        Ok(PackageFile {
            page,
            page_files,
            art,
            budgets: Budgets { whole, first_load },
            first_load_groups,
            packs,
            itch,
        })
    }

    /// Reads `<game>/web/package.toml`.
    pub fn read(game: &Path) -> Result<PackageFile, String> {
        let file = game.join(PACKAGE_FILE);
        let text = std::fs::read_to_string(&file).map_err(|e| {
            format!(
                "{}: {e}; a game names its page, art folder, packs and budgets there",
                file.display()
            )
        })?;
        PackageFile::parse(&text)
    }

    /// The packs outside the first load, by file name: those of groups the first load doesn't
    /// name.
    pub fn later_packs(&self) -> Vec<String> {
        self.packs
            .iter()
            .filter(|p| !self.first_load_groups.contains(&p.group))
            .map(|p| p.file.clone())
            .collect()
    }

    /// The art folder, under the game's.
    pub fn art_dir(&self, game: &Path) -> PathBuf {
        game.join(&self.art)
    }
}

// ---------------------------------------------------------------------------------------------
// Building the outside crate (step E5). Cargo runs in the game's folder, so the game's own
// `.cargo/config.toml` (SIMD on) applies, not the engine's: Cargo "looks for configuration files
// in the current directory and all parent directories" (Cargo book, Configuration,
// "Hierarchical structure"). Rustup picks the toolchain from the working folder's
// `rust-toolchain.toml` (my reading of rustup; not confirmed), and the build stops first unless
// that is the engine's.
// ---------------------------------------------------------------------------------------------

/// Where an outside game's web build reads and writes, all under the game's own `target/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameBuild {
    pub game: PathBuf,
    pub package: String,
    /// The library Cargo builds.
    pub built: PathBuf,
    /// wasm-bindgen's folder, where the packs are written too.
    pub out: PathBuf,
    pub js: PathBuf,
    /// The `.wasm` the upload carries and the Safari gate checks.
    pub final_wasm: PathBuf,
}

impl GameBuild {
    /// The bindings' name in the upload.
    pub fn js_name(&self) -> String {
        format!("{}.js", self.package.replace('-', "_"))
    }

    /// The Wasm's name in the upload.
    pub fn wasm_name(&self) -> String {
        format!("{}_bg.wasm", self.package.replace('-', "_"))
    }
}

/// The game's build files for `package`, under `game/target/`.
pub fn game_build(game: &Path, package: &str) -> GameBuild {
    let lib = package.replace('-', "_");
    let target = game.join("target");
    let out = target.join(format!("{package}-web"));
    GameBuild {
        game: game.to_path_buf(),
        package: package.to_owned(),
        built: target.join(format!("wasm32-unknown-unknown/release/{lib}.wasm")),
        js: out.join(format!("{lib}.js")),
        final_wasm: out.join(format!("{lib}_bg.wasm")),
        out,
    }
}

/// The value of a `key = "value"` line, if `line` is one.
fn quoted_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.trim().strip_prefix(key)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim();
    rest.strip_prefix('"')?.split('"').next()
}

/// The `[package]` name in a game's `Cargo.toml`. Cargo's files are full TOML, which the
/// engine's subset doesn't read, so this reads the one line it needs.
pub fn package_name(cargo_toml: &str) -> Result<String, String> {
    let mut section = "";
    for line in cargo_toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed;
        } else if section == "[package]"
            && let Some(name) = quoted_value(trimmed, "name")
        {
            return Ok(name.to_owned());
        }
    }
    Err("the game's Cargo.toml has no [package] name".into())
}

/// One `[[package]]` entry of a `Cargo.lock`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    /// None for a path dependency or the game itself.
    pub source: Option<String>,
}

/// Every package a `Cargo.lock` lists, in its order.
pub fn locked_packages(cargo_lock: &str) -> Vec<LockedPackage> {
    let mut packages: Vec<LockedPackage> = Vec::new();
    let mut in_package = false;
    for line in cargo_lock.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && !trimmed.starts_with("[\"") {
            in_package = trimmed == "[[package]]";
            if in_package {
                packages.push(LockedPackage {
                    name: String::new(),
                    version: String::new(),
                    source: None,
                });
            }
            continue;
        }
        if !in_package {
            continue;
        }
        let Some(package) = packages.last_mut() else {
            continue;
        };
        if let Some(v) = quoted_value(trimmed, "name") {
            package.name = v.to_owned();
        } else if let Some(v) = quoted_value(trimmed, "version") {
            package.version = v.to_owned();
        } else if let Some(v) = quoted_value(trimmed, "source") {
            package.source = Some(v.to_owned());
        }
    }
    packages
}

/// The game's wasm-bindgen crate must be the CLI's version, [`crate::web::WASM_BINDGEN_VERSION`],
/// once and only once.
pub fn check_wasm_bindgen(cargo_lock: &str) -> Result<(), String> {
    let want = crate::web::WASM_BINDGEN_VERSION;
    let versions: Vec<String> = locked_packages(cargo_lock)
        .into_iter()
        .filter(|p| p.name == "wasm-bindgen")
        .map(|p| p.version)
        .collect();
    match versions.as_slice() {
        [one] if one == want => Ok(()),
        [] => Err("the game's Cargo.lock has no wasm-bindgen: a web build needs it".into()),
        _ => Err(format!(
            "the game's Cargo.lock has wasm-bindgen {}; the wasm-bindgen CLI is {want}, and the two must match (update the game's lock to {want})",
            versions.join(" and ")
        )),
    }
}

/// The `channel` of a `rust-toolchain.toml`'s `[toolchain]` table.
pub fn toolchain_channel(text: &str) -> Option<String> {
    let mut section = "";
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed;
        } else if section == "[toolchain]"
            && let Some(channel) = quoted_value(trimmed, "channel")
        {
            return Some(channel.to_owned());
        }
    }
    None
}

/// The game's toolchain (its `rust-toolchain.toml`, if it has one) must be the engine's.
pub fn check_toolchain(game: Option<&str>, engine: &str) -> Result<(), String> {
    let engine =
        toolchain_channel(engine).ok_or("the engine's rust-toolchain.toml has no channel")?;
    let Some(game) = game else {
        return Err(format!(
            "the game has no rust-toolchain.toml: give it the engine's (channel {engine})"
        ));
    };
    match toolchain_channel(game) {
        Some(channel) if channel == engine => Ok(()),
        Some(channel) => Err(format!(
            "the game's toolchain is {channel} and the engine's is {engine}: they must be the same"
        )),
        None => Err("the game's rust-toolchain.toml has no [toolchain] channel".into()),
    }
}

/// A program to run: its arguments, the folder it runs in, and what it changes in the
/// environment it inherits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub program: String,
    pub args: Vec<String>,
    pub dir: PathBuf,
    pub set: Vec<(String, String)>,
    pub remove: Vec<&'static str>,
}

impl Run {
    /// Runs it to the end, giving its output, or its error output when it fails.
    pub fn execute(&self) -> Result<String, String> {
        let mut command = std::process::Command::new(&self.program);
        command.args(&self.args).current_dir(&self.dir);
        for var in &self.remove {
            command.env_remove(var);
        }
        for (key, value) in &self.set {
            command.env(key, value);
        }
        let output = command
            .output()
            .map_err(|e| format!("could not run {}: {e}", self.program))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(format!(
                "{} {} (in {}):\n{}",
                self.program,
                self.args.join(" "),
                self.dir.display(),
                String::from_utf8_lossy(&output.stderr)
            ))
        }
    }
}

/// The game's library as release WebAssembly, built in its own folder with its own lock file
/// (`--locked`), into its own `target/`. What the engine's run of Cargo set for its own
/// toolchain and flags is dropped, so the game's toolchain file and config decide them.
pub fn cargo_build(game: &Path, package: &str) -> Run {
    Run {
        program: "cargo".into(),
        args: [
            "build",
            "--package",
            package,
            "--lib",
            "--release",
            "--locked",
            "--target",
            "wasm32-unknown-unknown",
        ]
        .map(String::from)
        .to_vec(),
        dir: game.to_path_buf(),
        set: vec![(
            "CARGO_TARGET_DIR".into(),
            game.join("target").to_string_lossy().into_owned(),
        )],
        remove: vec![
            "RUSTUP_TOOLCHAIN",
            "CARGO",
            "RUSTC",
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
        ],
    }
}

/// wasm-bindgen's web bindings for the built library, into [`GameBuild::out`].
pub fn wasm_bindgen(build: &GameBuild) -> Run {
    Run {
        program: "wasm-bindgen".into(),
        args: vec![
            "--target".into(),
            "web".into(),
            "--no-typescript".into(),
            "--out-dir".into(),
            build.out.to_string_lossy().into_owned(),
            build.built.to_string_lossy().into_owned(),
        ],
        dir: build.game.clone(),
        set: Vec::new(),
        remove: Vec::new(),
    }
}

fn read_text(path: &Path, why: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}; {why}", path.display()))
}

/// The checks before building, on the game's files: its package name, its wasm-bindgen
/// against the CLI's version, and its toolchain against the engine's. Returns the package name.
pub fn check_game(engine: &Path, game: &Path) -> Result<String, String> {
    let package = package_name(&read_text(
        &game.join("Cargo.toml"),
        "the game folder holds the game's crate",
    )?)?;
    check_wasm_bindgen(&read_text(
        &game.join("Cargo.lock"),
        "build the game once to make its lock file",
    )?)?;
    let game_toolchain = std::fs::read_to_string(game.join("rust-toolchain.toml")).ok();
    let engine_toolchain = read_text(
        &engine.join("rust-toolchain.toml"),
        "run xtask from the engine's checkout",
    )?;
    check_toolchain(game_toolchain.as_deref(), &engine_toolchain)?;
    Ok(package)
}

/// Builds an outside game's web build: the checks, its library as release WebAssembly in its
/// own folder, wasm-bindgen's bindings, then the final `.wasm` through the Safari 26 gate.
pub fn build_game(engine: &Path, game: &Path) -> Result<GameBuild, String> {
    let package = check_game(engine, game)?;
    crate::web::check_wasm_bindgen_cli()?;
    let build = game_build(game, &package);
    eprintln!("==> building {package} for the web in {}", game.display());
    cargo_build(game, &package).execute()?;
    wasm_bindgen(&build).execute()?;
    crate::safari::validate(&build.final_wasm, "wasm-opt")?;
    Ok(build)
}

// ---------------------------------------------------------------------------------------------
// Writing the packs (step E6): each `[[pack]]`'s atlases through `pack-atlas`, its FLAC sounds
// and its other files, into one `.pck` with the engine's own `write_pack` (the same source
// file as `engine-host`'s `pack`). No PNG that goes in may carry a text chunk: ComfyUI writes
// its workflow into one, and the M15 design asks that none ship ("Confirm the bake strips
// them", `docs/design/g-asset-pipeline.md`).
// ---------------------------------------------------------------------------------------------

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The text chunks (`tEXt`, `zTXt`, `iTXt`) in a PNG file, by type, in order.
pub fn png_text_chunks(bytes: &[u8]) -> Result<Vec<String>, String> {
    if !bytes.starts_with(PNG_SIGNATURE) {
        return Err("not a PNG file".into());
    }
    let mut found = Vec::new();
    let mut at = PNG_SIGNATURE.len();
    while at < bytes.len() {
        let header = bytes.get(at..at + 8).ok_or("a PNG chunk is cut short")?;
        let length = u32::from_be_bytes(header[..4].try_into().expect("4 bytes")) as usize;
        let kind = String::from_utf8_lossy(&header[4..8]).into_owned();
        if matches!(kind.as_str(), "tEXt" | "zTXt" | "iTXt") {
            found.push(kind.clone());
        }
        at = at
            .checked_add(12 + length)
            .filter(|&end| end <= bytes.len())
            .ok_or("a PNG chunk runs past the end of the file")?;
        if kind == "IEND" {
            break;
        }
    }
    Ok(found)
}

/// Refuses a PNG going into a pack that carries a text chunk.
fn no_text_chunks(name: &str, bytes: &[u8]) -> Result<(), String> {
    if !name.ends_with(".png") {
        return Ok(());
    }
    let chunks = png_text_chunks(bytes).map_err(|e| format!("{name}: {e}"))?;
    if chunks.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{name} carries text ({}), which can hold a generator's workflow and prompt: none ships",
            chunks.join(", ")
        ))
    }
}

/// What goes into `pack`, each file by its name in the pack: every output of its atlases (by
/// the names their layouts give their pages, written through `pack-atlas` into `scratch`),
/// then its sounds and other files under the paths the package file gives them. Every PNG is
/// checked for text chunks.
pub fn pack_contents(
    game: &Path,
    pack: &PackDef,
    scratch: &Path,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let read = |path: &Path| std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    let mut contents = Vec::new();
    for manifest in &pack.atlases {
        let stem = Path::new(manifest)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("atlas");
        let out = scratch.join(&pack.file).join(stem);
        let _ = std::fs::remove_dir_all(&out);
        let names = crate::pack::run(&game.join(manifest), &out)
            .map_err(|e| format!("{}: the atlas {manifest}: {e}", pack.file))?;
        for name in names {
            let bytes = read(&out.join(&name))?;
            contents.push((name, bytes));
        }
    }
    for path in pack.sounds.iter().chain(&pack.files) {
        contents.push((path.clone(), read(&game.join(path))?));
    }
    for (name, bytes) in &contents {
        no_text_chunks(name, bytes).map_err(|e| format!("{}: {e}", pack.file))?;
    }
    Ok(contents)
}

/// One pack's bytes from its contents, read back through `Pack::parse` with every file's hash
/// checked before it is kept.
pub fn pack_bytes(file: &str, contents: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let entries: Vec<(&str, &[u8])> = contents
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let bytes = crate::host_pack::write_pack(&entries).map_err(|e| format!("{file}: {e}"))?;
    let pack = crate::host_pack::Pack::parse(bytes.clone())
        .map_err(|e| format!("{file} doesn't read back: {e}"))?;
    for i in 0..pack.index().entries.len() {
        pack.file(i)
            .map_err(|e| format!("{file} doesn't read back: {e}"))?;
    }
    Ok(bytes)
}

/// Writes every pack the package file names into `out` (the game's web build folder), its
/// atlases packed in `out/atlases/`; returns each pack's name and path.
pub fn write_packs(
    game: &Path,
    package: &PackageFile,
    out: &Path,
) -> Result<Vec<(String, PathBuf)>, String> {
    let scratch = out.join("atlases");
    let mut written = Vec::new();
    for pack in &package.packs {
        let contents = pack_contents(game, pack, &scratch)?;
        let bytes = pack_bytes(&pack.file, &contents)?;
        std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let path = out.join(&pack.file);
        std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push((pack.file.clone(), path));
    }
    Ok(written)
}

// ---------------------------------------------------------------------------------------------
// The ship gate first (step E7): `asset-ship-check` on the game's art folder, every run, and any
// finding stops packaging (`DECISIONS.md`, 2026-11-10, Q35; 2026-11-12, "Track G, M15 checking
// code-drawn assets": "packaging for a store refuses each of these once it reads the game's
// art"). When clean, the gate writes the disclosure draft beside the art for the owner (Q37).
// ---------------------------------------------------------------------------------------------

/// Runs the ship gate on `art`; any finding stops packaging, and the error lists them all.
pub fn ship_gate(art: &Path) -> Result<String, String> {
    crate::asset::ship_check(&crate::asset::Art::new(art))
        .map_err(|findings| format!("the ship gate stops packaging:\n{findings}"))
}

// ---------------------------------------------------------------------------------------------
// The task (step E8): `cargo xtask package-game <game folder>`, run from the engine's checkout.
// ---------------------------------------------------------------------------------------------

/// One stage of packaging, in the order they run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// [`ship_gate`] on the game's art: first, every run.
    ShipGate,
    /// [`checklist`]: the release checklist and the approved disclosure. A release stops on
    /// them; a draft only warns (step E9).
    Checklist,
    /// [`release_pin`]: a release only (step E9).
    ReleasePin,
    /// [`build_game`]: the checks, Cargo, wasm-bindgen and the Safari 26 gate.
    Build,
    /// [`write_packs`].
    Packs,
    /// [`crate::web::check_budgets`]: the whole upload and the first load.
    Budgets,
    /// [`crate::itch_page::check_page`]: the page's download bar reaches 100% in Chrome.
    BarCheck,
    /// The stored zip, into the game's `target/itch/`.
    Zip,
}

/// The stages a package runs, in order; a release adds its pin checks before building.
pub fn stages(release: bool) -> Vec<Stage> {
    let mut stages = vec![Stage::ShipGate, Stage::Checklist];
    if release {
        stages.push(Stage::ReleasePin);
    }
    stages.extend([
        Stage::Build,
        Stage::Packs,
        Stage::Budgets,
        Stage::BarCheck,
        Stage::Zip,
    ]);
    stages
}

/// Where a game's itch.io upload is written; a release's name carries the game's commit.
pub fn game_zip(game: &Path, package: &str, commit: Option<&str>) -> PathBuf {
    let name = match commit {
        Some(commit) => format!("{package}-{commit}.zip"),
        None => format!("{package}.zip"),
    };
    game.join("target/itch").join(name)
}

/// The upload's files, each by its name in the upload and where it comes from: the game's page
/// as `index.html` and its other page files, the engine's `loader.js`, the bindings, the Wasm
/// and the packs. Only these go in: nothing from the art folder goes in as it is. A name used
/// twice is refused.
pub fn upload_files(
    engine: &Path,
    build: &GameBuild,
    package: &PackageFile,
    packs: &[(String, PathBuf)],
) -> Result<Vec<(String, PathBuf)>, String> {
    let web = build.game.join("web");
    let mut files = vec![("index.html".to_string(), web.join(&package.page))];
    for name in &package.page_files {
        files.push((name.clone(), web.join(name)));
    }
    files.push(("loader.js".into(), crate::web::loader_js(engine)));
    files.push((build.js_name(), build.js.clone()));
    files.push((build.wasm_name(), build.final_wasm.clone()));
    files.extend(packs.iter().cloned());
    for (i, (name, _)) in files.iter().enumerate() {
        if files[..i].iter().any(|(n, _)| n == name) {
            return Err(format!(
                "{name} is in the upload twice: rename the page file or pack"
            ));
        }
    }
    Ok(files)
}

/// Each upload file's name and bytes, read from where it comes from.
pub fn read_upload(files: &[(String, PathBuf)]) -> Result<Vec<(String, Vec<u8>)>, String> {
    files
        .iter()
        .map(|(name, path)| {
            std::fs::read(path)
                .map(|bytes| (name.clone(), bytes))
                .map_err(|e| format!("{name}: {}: {e}", path.display()))
        })
        .collect()
}

/// Writes `contents` as a stored zip at `out`; returns its size.
pub fn write_zip(contents: &[(String, Vec<u8>)], out: &Path) -> Result<usize, String> {
    let entries: Vec<(&str, &[u8])> = contents
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let zip = crate::zip::stored_zip(&entries)?;
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(out, &zip).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(zip.len())
}

/// What a package came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packaged {
    pub zip: PathBuf,
    pub zip_bytes: usize,
    pub totals: crate::web::BudgetTotals,
    /// What the ship gate said.
    pub gate: String,
    /// A draft's open checklist items, which a release would stop on.
    pub warnings: Vec<String>,
}

/// `package-game`: runs [`stages`] in order on the game in `game`, with `engine` the engine
/// checkout xtask runs from, stopping at the first that fails. `release` adds the pin checks
/// and makes the checklist binding (step E9).
pub fn package_game(engine: &Path, game: &Path, release: bool) -> Result<Packaged, String> {
    // Absolute, since the tools run in the game's folder; `absolute` adds no `\\?\` prefix on
    // Windows, which `canonicalize` would.
    let game = &std::path::absolute(game).map_err(|e| format!("{}: {e}", game.display()))?;
    let package = PackageFile::read(game)?;
    let mut gate = String::new();
    let mut warnings = Vec::new();
    let mut commit = None;
    let mut build = None;
    let mut packs = Vec::new();
    let mut upload = Vec::new();
    let mut totals = None;
    let mut zip = None;
    for stage in stages(release) {
        match stage {
            Stage::ShipGate => gate = ship_gate(&package.art_dir(game))?,
            Stage::Checklist => warnings = checklist(game, release)?,
            Stage::ReleasePin => commit = Some(release_pin(engine, game)?),
            Stage::Build => build = Some(build_game(engine, game)?),
            Stage::Packs => {
                let out = &build.as_ref().expect("built before packing").out;
                packs = write_packs(game, &package, out)?;
            }
            Stage::Budgets => {
                let build = build.as_ref().expect("built before the budgets");
                upload = upload_files(engine, build, &package, &packs)?;
                let sizes = upload
                    .iter()
                    .map(|(name, path)| {
                        std::fs::metadata(path)
                            .map(|m| (name.clone(), m.len()))
                            .map_err(|e| format!("{name}: {}: {e}", path.display()))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                totals = Some(crate::web::check_budgets(
                    &sizes,
                    &package.later_packs(),
                    package.budgets,
                )?);
            }
            Stage::BarCheck => {
                let chrome = crate::web::page_check_chrome(engine)?;
                // A game's page needs no query: it starts the game.
                crate::itch_page::check_page(&chrome, upload.clone(), "")?;
            }
            Stage::Zip => {
                let build = build.as_ref().expect("built before zipping");
                let out = game_zip(game, &build.package, commit.as_deref());
                let bytes = write_zip(&read_upload(&upload)?, &out)?;
                zip = Some((out, bytes));
            }
        }
    }
    let (zip, zip_bytes) = zip.expect("the zip is the last stage");
    Ok(Packaged {
        zip,
        zip_bytes,
        totals: totals.expect("the budgets ran"),
        gate,
        warnings,
    })
}

// ---------------------------------------------------------------------------------------------
// The release (step E9): `package-game <game> --release`. The engine is named by a git
// dependency pinned to one commit on the game's `release` branch (Q4 (a)); the packager that runs
// must be that commit's own, from a clean tree; no sibling path to the engine is left; the
// game's tree is clean; and the release checklist is confirmed (Q7 (a)). A draft package only
// warns about the checklist.
// ---------------------------------------------------------------------------------------------

/// The release checklist, in the game's folder (Q7 (a)).
pub const CHECKLIST_FILE: &str = "release-checklist.toml";

/// The owner's approved copy of the disclosure draft (`disclosure.draft.md`, which the ship
/// gate writes in the art folder), at the game's root (the owner, Nov 15).
pub const APPROVED_DISCLOSURE: &str = "DISCLOSURE.md";

/// One line of the release checklist: what the owner confirms, and the date they did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecklistItem {
    pub id: String,
    pub text: String,
    pub confirmed: Option<String>,
}

/// Whether `date` is written `YYYY-MM-DD`.
fn is_date(date: &str) -> bool {
    let b = date.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Reads a release checklist:
///
/// ```toml
/// format = 1
///
/// [[item]]
/// id = "stability-ai"
/// text = "The Stability AI registration is done"
/// confirmed = "2026-11-20"   # written only from the owner's answer; absent until then
/// ```
pub fn parse_checklist(text: &str) -> Result<Vec<ChecklistItem>, String> {
    let at = |line: usize, message: String| format!("{CHECKLIST_FILE}: line {line}: {message}");
    let table = doc::parse(text).map_err(|e| format!("{CHECKLIST_FILE}: {e}"))?;
    for (key, entry) in table.iter() {
        if key != "format" && key != "item" {
            return Err(at(
                entry.line,
                format!("`{key}` isn't a key the checklist takes; it takes format and item"),
            ));
        }
    }
    match table.get("format") {
        Some(Entry {
            item: Item::Int(1), ..
        }) => {}
        _ => {
            return Err(format!(
                "{CHECKLIST_FILE}: this engine reads checklists of `format = 1`"
            ));
        }
    }
    let items = match table.get("item") {
        Some(Entry {
            item: Item::Array(array),
            ..
        }) if array.of_tables => &array.items,
        Some(e) => return Err(at(e.line, "`item` is written as `[[item]]` tables".into())),
        None => return Err(format!("{CHECKLIST_FILE}: the checklist lists nothing")),
    };
    let mut out: Vec<ChecklistItem> = Vec::new();
    for entry in items {
        let Item::Table(item) = &entry.item else {
            return Err(at(
                entry.line,
                "`item` is written as `[[item]]` tables".into(),
            ));
        };
        for (key, e) in item.iter() {
            if !["id", "text", "confirmed"].contains(&key) {
                return Err(at(
                    e.line,
                    format!("`{key}` isn't a key an item takes; it takes id, text and confirmed"),
                ));
            }
        }
        let text_of = |key: &str| match item.get(key) {
            Some(Entry {
                item: Item::Str(s), ..
            }) => Ok(Some(s.clone())),
            Some(e) => Err(at(e.line, format!("`{key}` is a string"))),
            None => Ok(None),
        };
        let id = text_of("id")?.ok_or_else(|| at(entry.line, "an item needs its `id`".into()))?;
        let text =
            text_of("text")?.ok_or_else(|| at(entry.line, format!("{id} needs its `text`")))?;
        let confirmed = text_of("confirmed")?;
        if let Some(date) = &confirmed
            && !is_date(date)
        {
            return Err(at(
                item.get("confirmed").map_or(entry.line, |e| e.line),
                format!("{id}: `confirmed` is the date the owner confirmed it, YYYY-MM-DD"),
            ));
        }
        if out.iter().any(|i| i.id == id) {
            return Err(at(entry.line, format!("{id} is listed twice")));
        }
        out.push(ChecklistItem {
            id,
            text,
            confirmed,
        });
    }
    Ok(out)
}

/// What still stands between the game and a release: each unconfirmed checklist item, and a
/// disclosure draft with no approved copy. `checklist` is the checklist file's text, if the
/// game has one.
pub fn checklist_findings(checklist: Option<&str>, approved_disclosure: bool) -> Vec<String> {
    let mut findings = Vec::new();
    match checklist.map(parse_checklist) {
        None => findings.push(format!(
            "the game has no {CHECKLIST_FILE}: the owner's release checklist goes there"
        )),
        Some(Err(error)) => findings.push(error),
        Some(Ok(items)) => {
            for item in items.iter().filter(|i| i.confirmed.is_none()) {
                findings.push(format!(
                    "not confirmed by the owner yet: {} ({})",
                    item.text, item.id
                ));
            }
        }
    }
    if !approved_disclosure {
        findings.push(format!(
            "the disclosure draft has no approved copy: the owner edits the art folder's disclosure.draft.md and approves it as {APPROVED_DISCLOSURE} at the game's root"
        ));
    }
    findings
}

/// The checklist for a package: a release stops on any finding; a draft carries them as
/// warnings.
pub fn checklist(game: &Path, release: bool) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(game.join(CHECKLIST_FILE)).ok();
    let approved = std::fs::metadata(game.join(APPROVED_DISCLOSURE)).is_ok_and(|m| m.len() > 0);
    let findings = checklist_findings(text.as_deref(), approved);
    if release && !findings.is_empty() {
        return Err(format!(
            "the release checklist stops the release:\n{}",
            findings.join("\n")
        ));
    }
    Ok(findings)
}

/// The engine's own crates: the packages its `Cargo.lock` lists with no source.
pub fn engine_crates(engine_lock: &str) -> Vec<String> {
    locked_packages(engine_lock)
        .into_iter()
        .filter(|p| p.source.is_none())
        .map(|p| p.name)
        .collect()
}

/// The one engine commit the game's `Cargo.lock` pins: every engine crate it uses must come
/// from a git source with a `rev`, all at the same commit.
pub fn engine_pin(game_lock: &str, engine_lock: &str) -> Result<String, String> {
    let ours = engine_crates(engine_lock);
    let mut commits: Vec<(String, String)> = Vec::new();
    for package in locked_packages(game_lock)
        .into_iter()
        .filter(|p| ours.contains(&p.name))
    {
        let source = package.source.as_deref().unwrap_or("");
        let Some(git) = source.strip_prefix("git+") else {
            return Err(format!(
                "the game's Cargo.lock names {} by path, not by a git dependency pinned to an engine commit: a release builds from the release branch",
                package.name
            ));
        };
        let (url, commit) = git.split_once('#').unwrap_or((git, ""));
        if !url.contains("?rev=") {
            return Err(format!(
                "{} comes from {url}, which names a branch or tag: the release pins a `rev`",
                package.name
            ));
        }
        if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!(
                "{}'s source has no full commit after its `#`: {source}",
                package.name
            ));
        }
        commits.push((package.name, commit.to_owned()));
    }
    let Some((_, first)) = commits.first() else {
        return Err("the game's Cargo.lock names no engine crate".into());
    };
    if let Some((name, other)) = commits.iter().find(|(_, c)| c != first) {
        return Err(format!(
            "the engine crates are pinned to more than one commit: {name} at {other}, others at {first}"
        ));
    }
    Ok(first.clone())
}

/// The engine checkout running this must be the pinned commit, with nothing changed, so the
/// packager, its budgets and its checks are the pinned engine's own. `porcelain` is
/// `git status --porcelain`'s output.
pub fn check_engine_checkout(pin: &str, head: &str, porcelain: &str) -> Result<(), String> {
    if head.trim() != pin {
        return Err(format!(
            "xtask runs from the engine at {}, and the game pins {pin}: run the release from a clean engine worktree at the pinned commit",
            head.trim()
        ));
    }
    if !porcelain.trim().is_empty() {
        return Err(format!(
            "the engine checkout has changes, so it isn't the pinned commit's own:\n{}",
            porcelain.trim_end()
        ));
    }
    Ok(())
}

/// The game's tree must be clean for a release, so the zip's commit is what shipped.
pub fn check_game_tree(porcelain: &str) -> Result<(), String> {
    if porcelain.trim().is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the game's tree has changes: commit them before a release:\n{}",
            porcelain.trim_end()
        ))
    }
}

/// Each place a file (path, text) still reaches the engine beside the game by a relative path,
/// as `path:line`.
pub fn sibling_engine_paths(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        for (n, line) in text.lines().enumerate() {
            if line.contains("../AgenticEngine") || line.contains("..\\AgenticEngine") {
                found.push(format!("{path}:{}", n + 1));
            }
        }
    }
    found
}

/// The game's files a sibling engine path could hide in: `Cargo.toml`, `build.rs`, and every
/// text file under `.cargo/`, `src/` and `web/`, by their paths from the game's folder.
fn release_texts(game: &Path) -> Vec<(String, String)> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                walk(&path, base, out);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let name = path.strip_prefix(base).unwrap_or(&path);
                out.push((name.to_string_lossy().replace('\\', "/"), text));
            }
        }
    }
    let mut out = Vec::new();
    for file in ["Cargo.toml", "build.rs"] {
        if let Ok(text) = std::fs::read_to_string(game.join(file)) {
            out.push((file.to_owned(), text));
        }
    }
    for dir in [".cargo", "src", "web"] {
        walk(&game.join(dir), game, &mut out);
    }
    out
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    Run {
        program: "git".into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        dir: dir.to_path_buf(),
        set: Vec::new(),
        remove: Vec::new(),
    }
    .execute()
}

/// The release's pin checks; returns the game's short commit, which the zip's name carries.
pub fn release_pin(engine: &Path, game: &Path) -> Result<String, String> {
    let game_lock = read_text(&game.join("Cargo.lock"), "the release branch's lock file")?;
    let engine_lock = read_text(&engine.join("Cargo.lock"), "the engine's lock file")?;
    let pin = engine_pin(&game_lock, &engine_lock)?;
    check_engine_checkout(
        &pin,
        &git(engine, &["rev-parse", "HEAD"])?,
        &git(engine, &["status", "--porcelain"])?,
    )?;
    let sibling = sibling_engine_paths(&release_texts(game));
    if !sibling.is_empty() {
        return Err(format!(
            "the game still reaches the engine beside it by path, which the pin doesn't cover: {}",
            sibling.join(", ")
        ));
    }
    check_game_tree(&git(game, &["status", "--porcelain"])?)?;
    let head = git(game, &["rev-parse", "HEAD"])?;
    Ok(head.trim().chars().take(12).collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A package file as harvest-1621's would be once it has packs.
    pub(crate) const FULL: &str = r#"# The game's upload.
format = 1
page = "index.html"
page_files = ["style.css", "icons/favicon.png"]
art = "art"
whole_budget = 50000000
first_load_budget = 20000000
first_load_groups = ["title"]

[[pack]]
file = "title.pck"
group = "title"
atlases = ["art/title.atlas"]
sounds = ["art/masters/sfx/bell.flac"]

[[pack]]
file = "world.pck"
group = "world"
atlases = ["art/world.atlas"]
files = ["data/strings.txt"]
"#;

    /// The first package: a page, the art folder and the budgets, no packs (its art is drawn
    /// in code at load).
    pub(crate) const BARE: &str = "format = 1\npage = \"index.html\"\nart = \"art\"\nwhole_budget = 50000000\nfirst_load_budget = 20000000\n";

    fn refused(text: &str) -> String {
        PackageFile::parse(text).unwrap_err()
    }

    #[test]
    fn a_full_package_file_names_its_page_art_packs_groups_and_budgets() {
        let file = PackageFile::parse(FULL).unwrap();
        assert_eq!(file.page, "index.html");
        assert_eq!(file.page_files, ["style.css", "icons/favicon.png"]);
        assert_eq!(file.art, "art");
        assert_eq!(
            file.budgets,
            Budgets {
                whole: 50_000_000,
                first_load: 20_000_000
            }
        );
        assert_eq!(file.first_load_groups, ["title"]);
        assert_eq!(
            file.packs,
            [
                PackDef {
                    file: "title.pck".into(),
                    group: "title".into(),
                    atlases: vec!["art/title.atlas".into()],
                    sounds: vec!["art/masters/sfx/bell.flac".into()],
                    files: vec![],
                },
                PackDef {
                    file: "world.pck".into(),
                    group: "world".into(),
                    atlases: vec!["art/world.atlas".into()],
                    sounds: vec![],
                    files: vec!["data/strings.txt".into()],
                },
            ]
        );
        assert_eq!(file.later_packs(), ["world.pck"]);
        assert_eq!(
            file.art_dir(Path::new("/games/harvest")),
            Path::new("/games/harvest/art")
        );
    }

    #[test]
    fn the_first_package_needs_no_packs() {
        let file = PackageFile::parse(BARE).unwrap();
        assert!(file.packs.is_empty());
        assert!(file.page_files.is_empty());
        assert!(file.first_load_groups.is_empty());
        assert!(file.later_packs().is_empty());
    }

    #[test]
    fn every_pack_is_later_unless_its_group_is_in_the_first_load() {
        let text = FULL.replace("first_load_groups = [\"title\"]\n", "");
        let file = PackageFile::parse(&text).unwrap();
        assert_eq!(file.later_packs(), ["title.pck", "world.pck"]);
    }

    #[test]
    fn a_package_file_needs_its_format_page_art_and_whole_budget() {
        for key in ["format", "page", "art", "whole_budget"] {
            let text: String = BARE
                .lines()
                .filter(|line| !line.starts_with(key))
                .map(|line| format!("{line}\n"))
                .collect();
            let error = refused(&text);
            assert!(error.contains(&format!("needs `{key}`")), "{key}: {error}");
        }
        assert!(refused(&BARE.replace("format = 1", "format = 2")).contains("format = 1"));
    }

    #[test]
    fn without_a_first_load_budget_the_engines_twenty_megabytes_apply() {
        // The owner's answer, Nov 15: the first-load budget is the game's to set, with no
        // ceiling, and the engine's 20 MB when it sets none.
        let text = BARE.replace("first_load_budget = 20000000\n", "");
        let file = PackageFile::parse(&text).unwrap();
        assert_eq!(file.budgets.first_load, crate::web::FIRST_LOAD_BUDGET);
        assert_eq!(file.budgets.whole, 50_000_000);
        // A smaller whole budget with no first-load one is fine: the whole caps it anyway.
        let small = text.replace("50000000", "8000000");
        assert_eq!(
            PackageFile::parse(&small).unwrap().budgets.first_load,
            20_000_000
        );
        // A game may set more than 20 MB for its first load.
        let big = BARE.replace(
            "first_load_budget = 20000000",
            "first_load_budget = 30000000",
        );
        assert_eq!(
            PackageFile::parse(&big).unwrap().budgets.first_load,
            30_000_000
        );
    }

    #[test]
    fn unknown_keys_are_refused_with_their_line() {
        let error = refused(&format!("{BARE}budget = 3\n"));
        assert!(error.starts_with("web/package.toml: line 6:"), "{error}");
        assert!(error.contains("`budget`"), "{error}");
        let error = refused(&FULL.replace("group = \"world\"", "group = \"world\"\nwhen = 2"));
        assert!(error.contains("`when` isn't a key a pack takes"), "{error}");
    }

    #[test]
    fn paths_stay_inside_their_folders() {
        for bad in [
            "../web/index.html",
            "/index.html",
            "a\\b.html",
            "C:/x.html",
            "a//b",
            "./a",
        ] {
            let error = refused(&BARE.replace("\"index.html\"", &format!("{bad:?}")));
            assert!(error.contains("isn't a relative path"), "{bad}: {error}");
        }
        let error = refused(&FULL.replace("data/strings.txt", "../AgenticEngine/assets/x"));
        assert!(error.contains("isn't a relative path"), "{error}");
        assert!(relative_path("art/masters/sfx/bell.flac"));
    }

    #[test]
    fn the_engines_own_upload_names_are_not_page_files() {
        for name in ["index.html", "loader.js"] {
            let error =
                refused(&BARE.replace("art = ", &format!("page_files = [\"{name}\"]\nart = ")));
            assert!(error.contains("can't be a page file"), "{name}: {error}");
        }
    }

    #[test]
    fn budgets_are_positive_bytes_and_the_first_load_fits_in_the_whole() {
        assert!(refused(&BARE.replace("50000000", "0")).contains("above 0"));
        assert!(refused(&BARE.replace("50000000", "\"50 MB\"")).contains("whole number of bytes"));
        let error = refused(&BARE.replace("50000000", "10000000"));
        assert!(error.contains("more than the whole upload's"), "{error}");
    }

    #[test]
    fn a_pack_is_a_bare_pck_name_in_a_named_group_holding_something() {
        for bad in ["title.zip", "packs/title.pck", ".pck", "../title.pck"] {
            let error = refused(&FULL.replace("\"title.pck\"", &format!("{bad:?}")));
            assert!(error.contains("ending in .pck"), "{bad}: {error}");
        }
        let error = refused(&FULL.replace("group = \"title\"", "group = \"the title\""));
        assert!(error.contains("letters, digits"), "{error}");
        let error = refused(&FULL.replace("group = \"world\"\n", ""));
        assert!(error.contains("world.pck needs its `group`"), "{error}");
        let empty = "[[pack]]\nfile = \"empty.pck\"\ngroup = \"title\"\n";
        let error = refused(&format!("{BARE}{empty}"));
        assert!(error.contains("empty.pck holds nothing"), "{error}");
        let twice = FULL.replace("world.pck", "title.pck");
        assert!(
            PackageFile::parse(&twice)
                .unwrap_err()
                .contains("title.pck is named twice")
        );
    }

    #[test]
    fn sounds_are_flac_masters() {
        let error = refused(&FULL.replace("bell.flac", "bell.wav"));
        assert!(error.contains("isn't a FLAC master"), "{error}");
    }

    #[test]
    fn the_first_load_names_only_groups_that_have_packs() {
        let error = refused(&FULL.replace("[\"title\"]", "[\"intro\"]"));
        assert!(
            error.contains("no pack is in the group \"intro\""),
            "{error}"
        );
    }

    #[test]
    fn a_missing_package_file_says_what_it_is_for() {
        let error = PackageFile::read(Path::new("/no/such/game")).unwrap_err();
        assert!(error.contains("package.toml"), "{error}");
        assert!(
            error.contains("names its page, art folder, packs and budgets"),
            "{error}"
        );
    }

    // Building an outside crate (step E5). No real build: the arguments, the folder, the paths
    // and each check's refusal.

    const GAME_TOML: &str = "[package]\nname = \"harvest-1621\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n\n[dependencies]\nname = { path = \"../not-the-package\" }\nengine-core = { path = \"../AgenticEngine/engine/core\" }\n";

    /// A game's lock file: the engine crates by path today, wasm-bindgen from crates.io.
    pub(crate) const GAME_LOCK: &str = "# This file is automatically @generated by Cargo.\nversion = 4\n\n[[package]]\nname = \"engine-core\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"harvest-1621\"\nversion = \"0.1.0\"\ndependencies = [\n \"engine-core\",\n \"wasm-bindgen\",\n]\n\n[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.2.130\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"00\"\n";

    #[test]
    fn the_package_name_comes_from_the_games_cargo_toml() {
        assert_eq!(package_name(GAME_TOML), Ok("harvest-1621".to_string()));
        assert_eq!(
            package_name(&GAME_TOML.replace('\n', "\r\n")),
            Ok("harvest-1621".to_string()),
            "CRLF checkouts too"
        );
        let error = package_name("[workspace]\nmembers = []\n").unwrap_err();
        assert!(error.contains("[package]"), "{error}");
    }

    #[test]
    fn the_lock_files_packages_are_read_with_their_sources() {
        let packages = locked_packages(GAME_LOCK);
        assert_eq!(packages.len(), 3);
        assert_eq!(
            packages[2],
            LockedPackage {
                name: "wasm-bindgen".into(),
                version: "0.2.130".into(),
                source: Some("registry+https://github.com/rust-lang/crates.io-index".into()),
            }
        );
        assert_eq!(packages[0].source, None, "a path dependency has no source");
        assert_eq!(locked_packages(&GAME_LOCK.replace('\n', "\r\n")), packages);
    }

    #[test]
    fn the_games_wasm_bindgen_must_match_the_cli() {
        assert_eq!(check_wasm_bindgen(GAME_LOCK), Ok(()));
        let error = check_wasm_bindgen(&GAME_LOCK.replace("0.2.130", "0.2.129")).unwrap_err();
        assert!(
            error.contains("0.2.129") && error.contains("0.2.130"),
            "{error}"
        );
        let none = GAME_LOCK.replace("name = \"wasm-bindgen\"", "name = \"js-sys\"");
        let error = check_wasm_bindgen(&none).unwrap_err();
        assert!(error.contains("no wasm-bindgen"), "{error}");
        let two =
            format!("{GAME_LOCK}\n[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.2.100\"\n");
        let error = check_wasm_bindgen(&two).unwrap_err();
        assert!(error.contains("0.2.100"), "{error}");
    }

    #[test]
    fn the_games_toolchain_must_be_the_engines() {
        let engine = "[toolchain]\nchannel = \"1.99.1\"\ncomponents = [\"rustfmt\"]\n";
        assert_eq!(toolchain_channel(engine), Some("1.99.1".to_string()));
        assert_eq!(
            toolchain_channel("[toolchain]\r\nchannel = \"1.99.1\"\r\n"),
            Some("1.99.1".to_string())
        );
        assert_eq!(
            toolchain_channel("channel = \"1.99.1\"\n"),
            None,
            "only under [toolchain]"
        );
        assert_eq!(check_toolchain(Some(engine), engine), Ok(()));
        let error = check_toolchain(Some(&engine.replace("1.99.1", "1.98.0")), engine).unwrap_err();
        assert!(
            error.contains("1.98.0") && error.contains("1.99.1"),
            "{error}"
        );
        let error = check_toolchain(None, engine).unwrap_err();
        assert!(error.contains("rust-toolchain.toml"), "{error}");
    }

    #[test]
    fn an_outside_game_builds_into_its_own_target_folder() {
        let build = game_build(Path::new("/games/harvest-1621"), "harvest-1621");
        assert_eq!(build.package, "harvest-1621");
        assert_eq!(
            build.built,
            Path::new(
                "/games/harvest-1621/target/wasm32-unknown-unknown/release/harvest_1621.wasm"
            )
        );
        assert_eq!(
            build.out,
            Path::new("/games/harvest-1621/target/harvest-1621-web")
        );
        assert_eq!(
            build.js,
            Path::new("/games/harvest-1621/target/harvest-1621-web/harvest_1621.js")
        );
        assert_eq!(
            build.final_wasm,
            Path::new("/games/harvest-1621/target/harvest-1621-web/harvest_1621_bg.wasm")
        );
        assert_eq!(build.js_name(), "harvest_1621.js");
        assert_eq!(build.wasm_name(), "harvest_1621_bg.wasm");
    }

    #[test]
    fn cargo_runs_in_the_games_folder_so_its_own_config_and_toolchain_apply() {
        let game = Path::new("/games/harvest-1621");
        let run = cargo_build(game, "harvest-1621");
        assert_eq!(
            run.program, "cargo",
            "rustup's cargo, which reads the game's toolchain file"
        );
        assert_eq!(
            run.args,
            [
                "build",
                "--package",
                "harvest-1621",
                "--lib",
                "--release",
                "--locked",
                "--target",
                "wasm32-unknown-unknown"
            ]
        );
        assert_eq!(run.dir, game);
        assert_eq!(
            run.set,
            [(
                "CARGO_TARGET_DIR".to_string(),
                game.join("target").to_string_lossy().into_owned()
            )]
        );
        for var in [
            "RUSTUP_TOOLCHAIN",
            "CARGO",
            "RUSTC",
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
        ] {
            assert!(
                run.remove.contains(&var),
                "{var} from the engine's run is dropped"
            );
        }
    }

    #[test]
    fn wasm_bindgen_writes_the_web_bindings_into_the_games_target() {
        let build = game_build(Path::new("/games/g"), "g");
        let run = wasm_bindgen(&build);
        assert_eq!(run.program, "wasm-bindgen");
        let out = build.out.to_string_lossy().into_owned();
        let built = build.built.to_string_lossy().into_owned();
        assert_eq!(
            run.args,
            [
                "--target",
                "web",
                "--no-typescript",
                "--out-dir",
                out.as_str(),
                built.as_str()
            ]
        );
        assert_eq!(run.dir, Path::new("/games/g"));
    }

    #[test]
    fn a_game_without_its_build_files_is_refused_before_building() {
        let game = std::env::temp_dir().join(format!("xtask-game-checks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&game);
        std::fs::create_dir_all(&game).unwrap();
        let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let error = check_game(&engine, &game).unwrap_err();
        assert!(error.contains("Cargo.toml"), "{error}");
        std::fs::write(game.join("Cargo.toml"), GAME_TOML).unwrap();
        let error = check_game(&engine, &game).unwrap_err();
        assert!(error.contains("Cargo.lock"), "{error}");
        std::fs::write(game.join("Cargo.lock"), GAME_LOCK).unwrap();
        let error = check_game(&engine, &game).unwrap_err();
        assert!(error.contains("rust-toolchain.toml"), "{error}");
        std::fs::copy(
            engine.join("rust-toolchain.toml"),
            game.join("rust-toolchain.toml"),
        )
        .unwrap();
        assert_eq!(check_game(&engine, &game), Ok("harvest-1621".to_string()));
        let _ = std::fs::remove_dir_all(&game);
    }

    // Writing the packs (step E6).

    const GRADIENT: &[u8] = include_bytes!("../../engine/render/tests/data/packed/gradient.png");
    const TONES: &[u8] =
        include_bytes!("../../engine/audio-decode/tests/fixtures/audio/tones.flac");

    /// `png` with a `tEXt` chunk put in after its header, as ComfyUI writes its workflow.
    pub(crate) fn with_text_chunk(png: &[u8]) -> Vec<u8> {
        let ihdr_end = 8 + 8 + 13 + 4;
        let data = b"prompt\0{\"a workflow\": true}";
        let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
        let mut body = b"tEXt".to_vec();
        body.extend_from_slice(data);
        chunk.extend_from_slice(&body);
        chunk.extend_from_slice(&crate::zip::crc32(&body).to_be_bytes());
        let mut out = png[..ihdr_end].to_vec();
        out.extend_from_slice(&chunk);
        out.extend_from_slice(&png[ihdr_end..]);
        out
    }

    /// A game folder in the temp folder with a raw atlas of one picture (its master carrying a
    /// text chunk), a FLAC effect and a text file.
    fn pack_game(name: &str) -> PathBuf {
        let game = std::env::temp_dir().join(format!("xtask-game-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&game);
        let put = |path: &str, bytes: &[u8]| {
            let path = game.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        put(
            "art/title.atlas",
            b"mip_levels 2\nraw\nimage 41 gradient.png\n",
        );
        put("art/gradient.png", &with_text_chunk(GRADIENT));
        put("art/masters/sfx/bell.flac", TONES);
        put("data/strings.txt", b"title = Autumn 1621\n");
        game
    }

    fn title_pack() -> PackDef {
        PackDef {
            file: "title.pck".into(),
            group: "title".into(),
            atlases: vec!["art/title.atlas".into()],
            sounds: vec!["art/masters/sfx/bell.flac".into()],
            files: vec!["data/strings.txt".into()],
        }
    }

    #[test]
    fn a_png_with_text_is_found_and_one_without_is_clean() {
        assert_eq!(png_text_chunks(GRADIENT), Ok(vec![]));
        assert_eq!(
            png_text_chunks(&with_text_chunk(GRADIENT)),
            Ok(vec!["tEXt".to_string()])
        );
        assert!(png_text_chunks(b"GIF89a").is_err());
        assert!(png_text_chunks(&GRADIENT[..GRADIENT.len() - 5]).is_err());
    }

    #[test]
    fn a_pack_reads_back_whole_through_the_engines_reader() {
        let game = pack_game("round-trip");
        let out = game.join("target/web");
        let package = PackageFile {
            packs: vec![title_pack()],
            ..PackageFile::parse(BARE).unwrap()
        };
        let written = write_packs(&game, &package, &out).unwrap();
        assert_eq!(written, [("title.pck".to_string(), out.join("title.pck"))]);
        let bytes = std::fs::read(out.join("title.pck")).unwrap();
        let pack = crate::host_pack::Pack::parse(bytes).unwrap();
        let names = pack.names();
        for name in [
            "title.layout",
            "art/masters/sfx/bell.flac",
            "data/strings.txt",
        ] {
            assert!(names.contains(&name), "{name} in {names:?}");
        }
        assert!(names.iter().any(|n| n.ends_with(".png")), "{names:?}");
        for i in 0..pack.index().entries.len() {
            pack.file(i).unwrap();
        }
        assert_eq!(pack.get("art/masters/sfx/bell.flac").unwrap(), TONES);
        assert_eq!(
            pack.get("data/strings.txt").unwrap(),
            b"title = Autumn 1621\n"
        );
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn no_page_pack_atlas_writes_carries_a_masters_text() {
        // The master carries a tEXt chunk; the pages pack-atlas writes from it must not.
        let game = pack_game("no-text");
        let contents = pack_contents(&game, &title_pack(), &game.join("target/atlases")).unwrap();
        let pages: Vec<&(String, Vec<u8>)> = contents
            .iter()
            .filter(|(n, _)| n.ends_with(".png"))
            .collect();
        assert!(!pages.is_empty());
        for (name, bytes) in pages {
            assert_eq!(png_text_chunks(bytes), Ok(vec![]), "{name}");
        }
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn a_png_with_text_put_in_a_pack_as_it_is_is_refused() {
        let game = pack_game("text-file");
        let pack = PackDef {
            atlases: vec![],
            sounds: vec![],
            files: vec!["art/gradient.png".into()],
            ..title_pack()
        };
        let error = pack_contents(&game, &pack, &game.join("target/atlases")).unwrap_err();
        assert!(
            error.contains("art/gradient.png carries text (tEXt)"),
            "{error}"
        );
        assert!(error.starts_with("title.pck: "), "{error}");
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn a_name_twice_in_a_pack_or_a_missing_file_is_refused() {
        let contents = vec![
            ("a.txt".to_string(), b"1".to_vec()),
            ("a.txt".to_string(), b"2".to_vec()),
        ];
        let error = pack_bytes("title.pck", &contents).unwrap_err();
        assert!(error.contains("twice"), "{error}");
        let game = pack_game("missing");
        let pack = PackDef {
            files: vec!["data/nowhere.txt".into()],
            ..title_pack()
        };
        let error = pack_contents(&game, &pack, &game.join("target/atlases")).unwrap_err();
        assert!(error.contains("nowhere.txt"), "{error}");
        let _ = std::fs::remove_dir_all(&game);
    }

    // The ship gate first (step E7), on M15's own art fixtures.

    #[test]
    fn a_clean_art_folder_passes_the_gate_and_gets_its_disclosure_draft() {
        use crate::asset::tests::{BOTTLE, art, kept_log, put};
        use crate::comfy_runner::tests::VIEW_PNG;
        let art = art("package-gate-clean");
        // The test lamp is drawn in code with no log yet, which the gate refuses: without it,
        // the folder holds one kept master with the owner's pick.
        std::fs::remove_file(art.recipes().join("prop/test-lamp.recipe.toml")).unwrap();
        put(&art, "masters/prop/test-bottle-1.png", VIEW_PNG);
        put(
            &art,
            "masters/prop/test-bottle.prov.toml",
            kept_log(BOTTLE, VIEW_PNG, "test-bottle-1.png").as_bytes(),
        );
        let said = ship_gate(&art.root).unwrap();
        assert!(said.contains("ready to ship"), "{said}");
        assert!(art.root.join("disclosure.draft.md").is_file());
        let _ = std::fs::remove_dir_all(&art.root);
    }

    #[test]
    fn a_master_without_the_owners_pick_stops_packaging() {
        use crate::asset::tests::{BOTTLE, art, kept_log, put};
        use crate::comfy_runner::tests::VIEW_PNG;
        let art = art("package-gate-no-pick");
        std::fs::remove_file(art.recipes().join("prop/test-lamp.recipe.toml")).unwrap();
        put(&art, "masters/prop/test-bottle-1.png", VIEW_PNG);
        // The log as the run left it: generated, but never selected by the owner.
        let kept = kept_log(BOTTLE, VIEW_PNG, "test-bottle-1.png");
        let unpicked = &kept[..kept.rfind("[[event]]").unwrap()];
        put(
            &art,
            "masters/prop/test-bottle.prov.toml",
            unpicked.as_bytes(),
        );
        let error = ship_gate(&art.root).unwrap_err();
        assert!(
            error.starts_with("the ship gate stops packaging:\n"),
            "{error}"
        );
        assert!(error.contains("stop this art from shipping"), "{error}");
        assert!(!art.root.join("disclosure.draft.md").exists());
        let _ = std::fs::remove_dir_all(&art.root);
    }

    #[test]
    fn a_code_drawn_asset_with_no_log_stops_packaging() {
        let art = crate::asset::tests::art("package-gate-code");
        let error = ship_gate(&art.root).unwrap_err();
        assert!(
            error.contains("`test-lamp` is drawn in code and has no log yet"),
            "{error}"
        );
        let _ = std::fs::remove_dir_all(&art.root);
    }

    #[test]
    fn a_missing_art_folder_stops_packaging() {
        let error = ship_gate(Path::new("/no/such/game/art")).unwrap_err();
        assert!(
            error.starts_with("the ship gate stops packaging:"),
            "{error}"
        );
    }

    // The task (step E8).

    #[test]
    fn packaging_runs_the_gate_first_then_builds_packs_checks_and_zips() {
        assert_eq!(
            stages(false),
            [
                Stage::ShipGate,
                Stage::Checklist,
                Stage::Build,
                Stage::Packs,
                Stage::Budgets,
                Stage::BarCheck,
                Stage::Zip
            ]
        );
    }

    #[test]
    fn the_upload_is_the_page_the_engines_loader_the_bindings_and_the_packs() {
        let engine = Path::new("/engine");
        let build = game_build(Path::new("/games/harvest-1621"), "harvest-1621");
        let package = PackageFile::parse(FULL).unwrap();
        let packs = vec![
            ("title.pck".to_string(), build.out.join("title.pck")),
            ("world.pck".to_string(), build.out.join("world.pck")),
        ];
        let files = upload_files(engine, &build, &package, &packs).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "index.html",
                "style.css",
                "icons/favicon.png",
                "loader.js",
                "harvest_1621.js",
                "harvest_1621_bg.wasm",
                "title.pck",
                "world.pck"
            ]
        );
        assert_eq!(files[0].1, Path::new("/games/harvest-1621/web/index.html"));
        assert_eq!(
            files[2].1,
            Path::new("/games/harvest-1621/web/icons/favicon.png")
        );
        assert_eq!(files[3].1, Path::new("/engine/engine/host/web/loader.js"));
        assert_eq!(files[4].1, build.js);
        assert_eq!(files[5].1, build.final_wasm);
        assert!(
            !files
                .iter()
                .any(|(_, p)| p.starts_with("/games/harvest-1621/art")),
            "nothing from the art folder goes in as it is"
        );
    }

    #[test]
    fn a_name_used_twice_in_the_upload_is_refused() {
        let build = game_build(Path::new("/games/g"), "g");
        let package =
            PackageFile::parse(&BARE.replace("art = ", "page_files = [\"g.js\"]\nart = ")).unwrap();
        let error = upload_files(Path::new("/engine"), &build, &package, &[]).unwrap_err();
        assert!(error.contains("g.js is in the upload twice"), "{error}");
    }

    #[test]
    fn the_zip_goes_in_the_games_own_target_folder() {
        assert_eq!(
            game_zip(Path::new("/games/harvest-1621"), "harvest-1621", None),
            Path::new("/games/harvest-1621/target/itch/harvest-1621.zip")
        );
    }

    #[test]
    fn the_zip_holds_the_upload_in_its_order() {
        let dir = std::env::temp_dir().join(format!("xtask-game-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = Vec::new();
        for (name, body) in [
            ("index.html", "<p>page</p>"),
            ("loader.js", "// bar"),
            ("g.js", "// bindings"),
            ("g_bg.wasm", "\0asm"),
        ] {
            std::fs::write(dir.join(name), body).unwrap();
            files.push((name.to_string(), dir.join(name)));
        }
        let contents = read_upload(&files).unwrap();
        assert_eq!(
            contents[0],
            ("index.html".to_string(), b"<p>page</p>".to_vec())
        );
        let out = dir.join("itch/g.zip");
        let size = write_zip(&contents, &out).unwrap();
        let zip = std::fs::read(&out).unwrap();
        assert_eq!(zip.len(), size);
        assert!(zip.starts_with(b"PK\x03\x04"), "a zip");
        let mut at = 0;
        for (name, _) in &files {
            let found = zip[at..]
                .windows(name.len())
                .position(|w| w == name.as_bytes())
                .unwrap_or_else(|| panic!("{name} in the zip, after the one before"));
            at += found + name.len();
        }
        let error = read_upload(&[("gone.js".to_string(), dir.join("gone.js"))]).unwrap_err();
        assert!(error.starts_with("gone.js: "), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A game folder with a package file, its art folder from M15's fixtures, and nothing to
    /// build.
    fn gated_game(name: &str) -> (PathBuf, crate::asset::Art) {
        let art = crate::asset::tests::art(name);
        let game = art.root.with_file_name(format!(
            "{}-game",
            art.root.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_dir_all(&game);
        std::fs::create_dir_all(game.join("web")).unwrap();
        let art_name = art.root.file_name().unwrap().to_string_lossy().into_owned();
        // The fixture art folder moves into the game's folder, and the package file names it.
        let moved = game.join(&art_name);
        std::fs::rename(&art.root, &moved).unwrap();
        std::fs::write(
            game.join(PACKAGE_FILE),
            BARE.replace("art = \"art\"", &format!("art = \"{art_name}\"")),
        )
        .unwrap();
        (game, crate::asset::Art::new(moved))
    }

    #[test]
    fn packaging_stops_at_the_gate_before_anything_is_built() {
        // M15's fixture folder holds a code-drawn lamp with no log, which the gate refuses.
        let (game, _art) = gated_game("package-stops");
        let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let error = package_game(&engine, &game, false).unwrap_err();
        assert!(
            error.starts_with("the ship gate stops packaging:"),
            "{error}"
        );
        assert!(!game.join("target").exists(), "nothing was built");
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn packaging_a_folder_with_no_package_file_says_so() {
        let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let error = package_game(&engine, Path::new("/no/such/game"), false).unwrap_err();
        assert!(error.contains("package.toml"), "{error}");
    }

    // The release (step E9): fixture lock files and source text, each refusal.

    const PIN: &str = "e248f9a0123456789abcdef0123456789abcdef0";

    /// The engine's lock: its own crates have no source.
    const ENGINE_LOCK: &str = "version = 4\n\n[[package]]\nname = \"engine-core\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"engine-host\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.2.130\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";

    fn pinned_lock(core: &str, host: &str) -> String {
        format!(
            "version = 4\n\n[[package]]\nname = \"engine-core\"\nversion = \"0.1.0\"\nsource = \"{core}\"\n\n[[package]]\nname = \"engine-host\"\nversion = \"0.1.0\"\nsource = \"{host}\"\n\n[[package]]\nname = \"harvest-1621\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.2.130\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
        )
    }

    fn git_rev(commit: &str) -> String {
        format!("git+https://github.com/JesterXane/AgenticEngine.git?rev={commit}#{commit}")
    }

    #[test]
    fn the_engines_own_crates_are_those_its_lock_gives_no_source() {
        assert_eq!(engine_crates(ENGINE_LOCK), ["engine-core", "engine-host"]);
    }

    #[test]
    fn a_release_lock_pins_every_engine_crate_to_one_commit() {
        let lock = pinned_lock(&git_rev(PIN), &git_rev(PIN));
        assert_eq!(engine_pin(&lock, ENGINE_LOCK), Ok(PIN.to_string()));
    }

    #[test]
    fn a_path_dependency_on_the_engine_is_refused_for_a_release() {
        let error = engine_pin(GAME_LOCK, ENGINE_LOCK).unwrap_err();
        assert!(error.contains("names engine-core by path"), "{error}");
    }

    #[test]
    fn engine_crates_at_two_commits_are_refused() {
        let other = "0000000000000000000000000000000000000001";
        let error =
            engine_pin(&pinned_lock(&git_rev(PIN), &git_rev(other)), ENGINE_LOCK).unwrap_err();
        assert!(error.contains("more than one commit"), "{error}");
        assert!(error.contains(other) && error.contains(PIN), "{error}");
    }

    #[test]
    fn a_branch_or_tag_instead_of_a_rev_is_refused() {
        let branch = format!(
            "git+https://github.com/JesterXane/AgenticEngine.git?branch=phase-1-rust#{PIN}"
        );
        let error = engine_pin(&pinned_lock(&branch, &branch), ENGINE_LOCK).unwrap_err();
        assert!(error.contains("branch or tag"), "{error}");
        let short = "git+https://github.com/JesterXane/AgenticEngine.git?rev=e248f9a#e248f9a";
        let error = engine_pin(&pinned_lock(short, short), ENGINE_LOCK).unwrap_err();
        assert!(error.contains("no full commit"), "{error}");
    }

    #[test]
    fn a_lock_with_no_engine_crate_is_refused() {
        let error = engine_pin(GAME_LOCK, "version = 4\n").unwrap_err();
        assert!(error.contains("no engine crate"), "{error}");
    }

    #[test]
    fn the_packager_must_be_the_pinned_engine_from_a_clean_tree() {
        assert_eq!(check_engine_checkout(PIN, &format!("{PIN}\n"), ""), Ok(()));
        let other = "1111111111111111111111111111111111111111";
        let error = check_engine_checkout(PIN, other, "").unwrap_err();
        assert!(error.contains(other) && error.contains(PIN), "{error}");
        let error = check_engine_checkout(PIN, PIN, " M xtask/src/web.rs\n").unwrap_err();
        assert!(error.contains("xtask/src/web.rs"), "{error}");
    }

    #[test]
    fn the_games_tree_must_be_clean_for_a_release() {
        assert_eq!(check_game_tree(""), Ok(()));
        let error = check_game_tree("?? notes.txt\n").unwrap_err();
        assert!(error.contains("notes.txt"), "{error}");
    }

    #[test]
    fn a_sibling_path_to_the_engine_is_found_by_file_and_line() {
        let files = vec![
            (
                "Cargo.toml".to_string(),
                "[dependencies]\nengine-core = { path = \"../AgenticEngine/engine/core\" }\n"
                    .to_string(),
            ),
            (
                "src/draw.rs".to_string(),
                "// text\nconst PAGE: &[u8] = include_bytes!(\"../../AgenticEngine/assets/fonts/noto-sans-0.msdf.png\");\n".to_string(),
            ),
            (
                "web/index.html".to_string(),
                "<script src=\"..\\AgenticEngine\\game.js\"></script>\n".to_string(),
            ),
            (
                "src/lib.rs".to_string(),
                "use engine_render::default_font;\n".to_string(),
            ),
        ];
        assert_eq!(
            sibling_engine_paths(&files),
            ["Cargo.toml:2", "src/draw.rs:2", "web/index.html:1"]
        );
        assert!(sibling_engine_paths(&files[3..]).is_empty());
    }

    #[test]
    fn the_release_checklist_lists_items_with_the_date_each_was_confirmed() {
        let text = "format = 1\n\n[[item]]\nid = \"stability-ai\"\ntext = \"The Stability AI registration is done\"\nconfirmed = \"2026-11-20\"\n\n[[item]]\nid = \"csd-credit\"\ntext = \"CSD is credited\"\n";
        let items = parse_checklist(text).unwrap();
        assert_eq!(
            items,
            [
                ChecklistItem {
                    id: "stability-ai".into(),
                    text: "The Stability AI registration is done".into(),
                    confirmed: Some("2026-11-20".into()),
                },
                ChecklistItem {
                    id: "csd-credit".into(),
                    text: "CSD is credited".into(),
                    confirmed: None,
                },
            ]
        );
        for (bad, says) in [
            (text.replace("2026-11-20", "Nov 20"), "YYYY-MM-DD"),
            (text.replace("format = 1", "format = 2"), "format = 1"),
            (
                format!("{text}owner = \"x\"\n"),
                "isn't a key an item takes",
            ),
            (text.replace("csd-credit", "stability-ai"), "listed twice"),
            ("format = 1\n".to_string(), "lists nothing"),
            (
                text.replace("text = \"CSD is credited\"\n", ""),
                "csd-credit needs its `text`",
            ),
        ] {
            let error = parse_checklist(&bad).unwrap_err();
            assert!(error.contains(says), "{says}: {error}");
        }
    }

    #[test]
    fn what_stands_between_the_game_and_a_release_is_listed() {
        let confirmed =
            "format = 1\n\n[[item]]\nid = \"a\"\ntext = \"A\"\nconfirmed = \"2026-11-20\"\n";
        assert!(checklist_findings(Some(confirmed), true).is_empty());
        let open = "format = 1\n\n[[item]]\nid = \"a\"\ntext = \"A\"\n";
        assert_eq!(
            checklist_findings(Some(open), true),
            ["not confirmed by the owner yet: A (a)"]
        );
        let findings = checklist_findings(None, false);
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(findings[0].contains("no release-checklist.toml"));
        assert!(findings[1].contains("no approved copy"));
    }

    #[test]
    fn a_release_stops_on_the_checklist_and_a_draft_only_warns() {
        let game =
            std::env::temp_dir().join(format!("xtask-game-checklist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&game);
        let art = game.join("art");
        std::fs::create_dir_all(&art).unwrap();
        let warnings = checklist(&game, false).unwrap();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let error = checklist(&game, true).unwrap_err();
        assert!(
            error.starts_with("the release checklist stops the release:"),
            "{error}"
        );
        std::fs::write(
            game.join(CHECKLIST_FILE),
            "format = 1\n\n[[item]]\nid = \"a\"\ntext = \"A\"\nconfirmed = \"2026-11-20\"\n",
        )
        .unwrap();
        // The owner's answer, Nov 15: the approved copy is DISCLOSURE.md at the game's root; one
        // left in the art folder doesn't count.
        assert_eq!(APPROVED_DISCLOSURE, "DISCLOSURE.md");
        std::fs::write(art.join("disclosure.md"), "Made with code.\n").unwrap();
        std::fs::write(art.join(APPROVED_DISCLOSURE), "Made with code.\n").unwrap();
        let error = checklist(&game, true).unwrap_err();
        assert!(error.contains("no approved copy"), "{error}");
        assert!(
            error.contains("DISCLOSURE.md at the game's root"),
            "{error}"
        );
        std::fs::write(game.join(APPROVED_DISCLOSURE), "").unwrap();
        assert!(
            checklist(&game, true).is_err(),
            "an empty copy isn't approved"
        );
        std::fs::write(game.join(APPROVED_DISCLOSURE), "Made with code.\n").unwrap();
        assert_eq!(checklist(&game, true), Ok(vec![]));
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn a_release_runs_the_checklist_and_the_pin_checks_before_building() {
        assert_eq!(
            stages(true),
            [
                Stage::ShipGate,
                Stage::Checklist,
                Stage::ReleasePin,
                Stage::Build,
                Stage::Packs,
                Stage::Budgets,
                Stage::BarCheck,
                Stage::Zip
            ]
        );
        assert!(!stages(false).contains(&Stage::ReleasePin));
    }

    #[test]
    fn a_release_zip_carries_the_games_commit() {
        assert_eq!(
            game_zip(
                Path::new("/games/harvest-1621"),
                "harvest-1621",
                Some("6e5d44b01234")
            ),
            Path::new("/games/harvest-1621/target/itch/harvest-1621-6e5d44b01234.zip")
        );
    }

    // Where the upload goes on itch.io (the owner, Nov 15: `cargo xtask upload-itch <zip>` takes
    // the game's project and channel from its package file).

    #[test]
    fn the_package_file_names_the_games_itch_project_and_channel() {
        let text =
            format!("{BARE}itch_project = \"secondwind/autumn-1621\"\nitch_channel = \"html5\"\n");
        let file = PackageFile::parse(&text).unwrap();
        assert_eq!(
            file.itch,
            Some(ItchTarget {
                project: "secondwind/autumn-1621".into(),
                channel: "html5".into(),
            })
        );
        assert_eq!(
            file.itch.unwrap().push_target(),
            "secondwind/autumn-1621:html5"
        );
        assert_eq!(PackageFile::parse(BARE).unwrap().itch, None, "optional");
    }

    #[test]
    fn the_itch_project_and_channel_come_together_and_well_formed() {
        let error = refused(&format!("{BARE}itch_project = \"a/b\"\n"));
        assert!(error.contains("both"), "{error}");
        let error = refused(&format!("{BARE}itch_channel = \"html5\"\n"));
        assert!(error.contains("both"), "{error}");
        for bad in ["autumn-1621", "Second/Autumn", "a/b/c", "a/", "/b", "a b/c"] {
            let error = refused(&format!(
                "{BARE}itch_project = \"{bad}\"\nitch_channel = \"html5\"\n"
            ));
            assert!(error.contains("user/game"), "{bad}: {error}");
        }
        for bad in ["", "html 5", "html5:beta", "HTML5"] {
            let error = refused(&format!(
                "{BARE}itch_project = \"a/b\"\nitch_channel = \"{bad}\"\n"
            ));
            assert!(error.contains("channel"), "{bad}: {error}");
        }
    }
}
