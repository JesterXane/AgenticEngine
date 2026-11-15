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
//! first_load_budget = 20000000
//! first_load_groups = ["title"]  # optional: the groups whose packs are in the first load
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
        let first_entry = required(&table, "first_load_budget")?;
        let first_load = budget(first_entry, "first_load_budget")?;
        if first_load > whole {
            return Err(at(
                first_entry.line,
                format!(
                    "the first load's budget ({first_load}) is more than the whole upload's ({whole})"
                ),
            ));
        }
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
        Ok(PackageFile {
            page,
            page_files,
            art,
            budgets: Budgets { whole, first_load },
            first_load_groups,
            packs,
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
    fn a_package_file_needs_its_format_page_art_and_both_budgets() {
        for key in ["format", "page", "art", "whole_budget", "first_load_budget"] {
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
}
