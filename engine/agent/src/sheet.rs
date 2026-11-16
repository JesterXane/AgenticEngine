//! Contact sheets (M15 wave 2): the page the owner picks variants on.
//!
//! Decided in `DECISIONS.md`, 2026-11-10: "Track G wave 2, M15 the asset pipeline" (Q31: the
//! sheet is blind for the model test, all variants mixed and no critic labels; Q32: a local page
//! served by xtask, where keep, reject and a note per tile are posted back and written as the
//! owner's events) and "Track G, M15 the model test's contact sheet, and the cut-out choice put
//! off" (one sheet per subject, even counts per model, model names only in the tally, and a keep
//! on the test's sheet is a score only).
//!
//! This module is the part with no files or network: what a sheet is, which variants go on it
//! and in what order, reading the marks the page posts, the tally, and the page itself. xtask's
//! server reads the files, serves the page and writes the events.
//!
//! A blind sheet's page never names a recipe: tiles are addressed by their place on the sheet,
//! and the order comes from a hash, so nothing on screen says which model made which.

use crate::Error;
use crate::doc::{self, Entry, Item};
use crate::load::{Fields, check_id, integer, strings, text};
use crate::provenance::Verdict;
pub use crate::recipe::Subject;
use engine_core::json::{self, Json};
use engine_core::xxh3::{xxh3_64, xxh3_64_with_seed};

/// The sheet format this engine reads.
pub const FORMAT_VERSION: u32 = 1;

/// How a sheet's file name ends, after its id.
pub const FILE_SUFFIX: &str = ".sheet.toml";

/// The longest note a tile may carry, in characters.
pub const MAX_NOTE: usize = 500;

/// A contact sheet, read with [`Sheet::parse`]: which recipes' variants it shows, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub id: String,
    /// What the page is headed with. On a blind sheet it must not give the recipes away.
    pub title: String,
    /// The recipes whose variants the sheet shows.
    pub recipes: Vec<String>,
    /// Variants are mixed in a hashed order and nothing names their recipe.
    pub blind: bool,
    /// A keep is a score: nothing is copied to the masters.
    pub score_only: bool,
    /// Only each recipe's first this-many variants are shown, so every recipe gets the same
    /// number of chances.
    pub per_recipe: Option<u32>,
}

fn flag(e: &Entry, key: &str) -> Result<bool, Error> {
    match e.item {
        Item::Bool(b) => Ok(b),
        _ => Err(Error::at(e.line, format!("`{key}` must be true or false"))),
    }
}

impl Sheet {
    /// Reads a sheet. Errors name their line.
    pub fn parse(source: &str) -> Result<Sheet, Error> {
        let doc = doc::parse(source)?;
        let mut f = Fields::new(&doc, "the top level".into(), 1);
        let Some(format) = f.take("format") else {
            return Err(Error::at(
                1,
                format!("a sheet starts with `format = {FORMAT_VERSION}`"),
            ));
        };
        let n = integer(format, "format")?;
        if n != i64::from(FORMAT_VERSION) {
            return Err(Error::at(
                format.line,
                format!("format {n} isn't one this engine reads; it reads format {FORMAT_VERSION}"),
            ));
        }
        let id_entry = f.require("id")?;
        let id = text(id_entry, "id")?;
        check_id(&id, id_entry.line, "the id")?;
        let title = text(f.require("title")?, "title")?;
        let recipes_entry = f.require("recipes")?;
        let mut recipes: Vec<String> = Vec::new();
        for (recipe, line) in strings(recipes_entry, "recipes")? {
            check_id(recipe, line, "the recipe")?;
            if recipes.iter().any(|r| r == recipe) {
                return Err(Error::at(line, format!("`recipes` names `{recipe}` twice")));
            }
            recipes.push(recipe.to_string());
        }
        if recipes.is_empty() {
            return Err(Error::at(
                recipes_entry.line,
                "`recipes` must name at least one recipe",
            ));
        }
        let blind = f.take("blind").map(|e| flag(e, "blind")).transpose()?;
        let score_only = f
            .take("score_only")
            .map(|e| flag(e, "score_only"))
            .transpose()?;
        let per_recipe = match f.take("per_recipe") {
            None => None,
            Some(e) => Some(
                u32::try_from(integer(e, "per_recipe")?)
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| Error::at(e.line, "`per_recipe` must be 1 or more"))?,
            ),
        };
        f.finish()?;
        Ok(Sheet {
            id,
            title,
            recipes,
            blind: blind.unwrap_or(false),
            score_only: score_only.unwrap_or(false),
            per_recipe,
        })
    }

    /// The name the sheet's file must have: `<id>.sheet.toml`.
    pub fn file_name(&self) -> String {
        format!("{}{FILE_SUFFIX}", self.id)
    }
}

/// One tile of a sheet: a variant's first file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub recipe: String,
    /// The variant's number.
    pub variant: u32,
    /// The file's name in the recipe's variants folder.
    pub file: String,
}

/// The tiles of a sheet, in the order they are shown. `variants` gives, for each recipe, its
/// variants as `(number, file)` in any order; a recipe the sheet doesn't name is ignored.
///
/// Each recipe gives its lowest-numbered variants, at most `per_recipe` of them. A blind sheet
/// orders the tiles by a hash of the sheet's id with each tile's recipe and number, so the order
/// is the same every time and says nothing about which recipe a tile came from. Any other sheet
/// keeps the recipes in the sheet's order, each by variant number.
pub fn tiles(sheet: &Sheet, variants: &[(String, Vec<(u32, String)>)]) -> Vec<Tile> {
    chosen(sheet, variants, &[], &[])
}

/// The tiles waiting to be scored: each recipe's lowest-numbered variants not yet shown on this
/// sheet (each given in `seen` as its recipe and number), at most `per_recipe` of them, in the
/// order [`tiles`] gives. So a finished sheet whose recipes gained variants shows the new ones,
/// however many it showed before.
pub fn waiting(
    sheet: &Sheet,
    variants: &[(String, Vec<(u32, String)>)],
    seen: &[(String, u32)],
) -> Vec<Tile> {
    chosen(sheet, variants, seen, &[])
}

/// The tiles waiting to be scored, as [`waiting`] gives them, except that a recipe named in
/// `scores` (one with a colour target, with each measured variant's colour score) is ranked:
/// best score first, ties by variant number, variants with no score last; and with a cap of N
/// tiles a recipe, its best-scoring N are the ones shown (`DECISIONS.md`, 2026-11-15, "Track G,
/// M15's colour target: the details"). A recipe not in `scores` keeps its number order. A blind
/// sheet shows no ranking, so it ignores `scores`. [`failed_last`] still moves failed tiles to
/// the end of their recipe's run afterwards, keeping this order in both halves.
pub fn ranked(
    sheet: &Sheet,
    variants: &[(String, Vec<(u32, String)>)],
    seen: &[(String, u32)],
    scores: &[(String, Vec<(u32, f64)>)],
) -> Vec<Tile> {
    chosen(sheet, variants, seen, scores)
}

fn chosen(
    sheet: &Sheet,
    variants: &[(String, Vec<(u32, String)>)],
    seen: &[(String, u32)],
    scores: &[(String, Vec<(u32, f64)>)],
) -> Vec<Tile> {
    let mut out = Vec::new();
    for recipe in &sheet.recipes {
        let Some((_, found)) = variants.iter().find(|(id, _)| id == recipe) else {
            continue;
        };
        // A variant's first file has the shortest name (`v000.png` before `v000-1.png`).
        let mut found = found.clone();
        found.sort_by(|a, b| (a.0, a.1.len(), &a.1).cmp(&(b.0, b.1.len(), &b.1)));
        found.dedup_by_key(|(number, _)| *number);
        found.retain(|(number, _)| !seen.iter().any(|(r, n)| r == recipe && n == number));
        let scored = scores
            .iter()
            .find(|(id, _)| id == recipe)
            .filter(|_| !sheet.blind);
        if let Some((_, scored)) = scored {
            let score = |variant: u32| {
                scored
                    .iter()
                    .find(|(n, _)| *n == variant)
                    .map(|(_, score)| *score)
                    .filter(|score| score.is_finite())
            };
            // A stable sort keeps number order among equal scores and among the unscored.
            found.sort_by(|a, b| match (score(a.0), score(b.0)) {
                (Some(a), Some(b)) => b.total_cmp(&a),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            });
        }
        let keep = sheet.per_recipe.map_or(found.len(), |n| n as usize);
        for (variant, file) in found.into_iter().take(keep) {
            out.push(Tile {
                recipe: recipe.clone(),
                variant,
                file,
            });
        }
    }
    if sheet.blind {
        let seed = xxh3_64(sheet.id.as_bytes());
        out.sort_by_cached_key(|tile| {
            let key = format!("{}/{}", tile.recipe, tile.variant);
            (
                xxh3_64_with_seed(key.as_bytes(), seed),
                tile.recipe.clone(),
                tile.variant,
            )
        });
    }
    out
}

/// The tiles still to be scored: `tiles` without the variants already shown on this sheet, each
/// given in `seen` as its recipe and number. The order of the rest is kept.
pub fn unseen(tiles: Vec<Tile>, seen: &[(String, u32)]) -> Vec<Tile> {
    tiles
        .into_iter()
        .filter(|tile| {
            !seen
                .iter()
                .any(|(recipe, variant)| *recipe == tile.recipe && *variant == tile.variant)
        })
        .collect()
}

/// `tiles` with the ones the critics failed moved to the end of their recipe's run, so a sheet
/// shows what passed first (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset
/// pipeline", Q31). Each recipe's tiles stay together and both halves keep their order. A blind
/// sheet's tiles are returned as they came: its order must say nothing.
pub fn failed_last(sheet: &Sheet, tiles: Vec<Tile>, failed: impl Fn(&Tile) -> bool) -> Vec<Tile> {
    if sheet.blind {
        return tiles;
    }
    let mut out: Vec<Tile> = Vec::with_capacity(tiles.len());
    let mut held: Vec<Tile> = Vec::new();
    let mut run: Option<String> = None;
    for tile in tiles {
        if run.as_deref() != Some(tile.recipe.as_str()) {
            out.append(&mut held);
            run = Some(tile.recipe.clone());
        }
        if failed(&tile) {
            held.push(tile);
        } else {
            out.push(tile);
        }
    }
    out.append(&mut held);
    out
}

/// A stamp of exactly which tiles a page shows and in what order: 16 hex digits. A page's marks
/// are kept and posted under it, so marks made on one set of tiles are never read against
/// another. It says nothing a blind sheet hides.
pub fn stamp(sheet: &Sheet, tiles: &[Tile]) -> String {
    let mut text = sheet.id.clone();
    for tile in tiles {
        text.push_str(&format!("\n{}/{}/{}", tile.recipe, tile.variant, tile.file));
    }
    format!("{:016x}", xxh3_64(text.as_bytes()))
}

/// What a sheet that isn't blind says about one recipe, above that recipe's tiles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub recipe: String,
    pub brief: String,
    pub citations: Vec<String>,
    /// The place of its first tile.
    pub first: usize,
    /// How many tiles follow it.
    pub count: usize,
    /// The subjects rules the recipe touches, shown with their sources above its tiles
    /// (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q33). [`groups`]
    /// leaves it empty; the caller fills it.
    pub subjects: Vec<Subject>,
    /// Whether the recipe is drawn in code: a keep of one of its renders chooses the render's
    /// seed and copies nothing (`DECISIONS.md`, 2026-11-11, "Track G, M15 code-drawn assets, and
    /// what comes next"). [`groups`] leaves it false; the caller sets it.
    pub code: bool,
}

/// The groups of a sheet's tiles: one for each run of tiles from the same recipe. `about` gives
/// a recipe's brief and citations.
pub fn groups(tiles: &[Tile], about: impl Fn(&str) -> (String, Vec<String>)) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (place, tile) in tiles.iter().enumerate() {
        match out.last_mut() {
            Some(group) if group.recipe == tile.recipe => group.count += 1,
            _ => {
                let (brief, citations) = about(&tile.recipe);
                out.push(Group {
                    recipe: tile.recipe.clone(),
                    brief,
                    citations,
                    first: place,
                    count: 1,
                    subjects: Vec::new(),
                    code: false,
                });
            }
        }
    }
    out
}

/// What the owner marked a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Keep,
    Reject,
}

/// A tile the owner marked or wrote a note on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    /// The tile's place on the sheet, from 0.
    pub tile: usize,
    pub mark: Option<Mark>,
    /// Trimmed; empty when there is none.
    pub note: String,
}

/// Reads what the page posts when the owner finishes a sheet:
/// `{"token": "...", "marks": [{"tile": 3, "mark": "keep", "note": "..."}, ...]}`, where `mark`
/// is `keep`, `reject` or empty. A tile with neither a mark nor a note is left out. The result
/// is in tile order.
///
/// `token` is the one the page was served with: a post without it isn't from that page.
/// `stamp` is the [`stamp`] of the tiles the page showed: marks are by place, so marks made on
/// another set of tiles would land on the wrong variants. Errors are in words, for the page to
/// show.
pub fn read_marks(
    body: &str,
    token: &str,
    stamp: &str,
    tiles: usize,
) -> Result<Vec<Marked>, String> {
    let posted = json::parse(body).map_err(|e| format!("the marks aren't JSON: {e}"))?;
    if posted.get("token").and_then(Json::as_str) != Some(token) {
        return Err("this page is out of date: reload it and mark the sheet again".into());
    }
    if posted.get("stamp").and_then(Json::as_str) != Some(stamp) {
        return Err(
            "the sheet's tiles have changed since this page was loaded: reload it and mark the sheet again"
                .into(),
        );
    }
    let list = posted
        .get("marks")
        .and_then(Json::as_array)
        .ok_or("the marks are missing")?;
    let mut marks: Vec<Marked> = Vec::new();
    for entry in list {
        let tile = entry
            .get("tile")
            .and_then(Json::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n < tiles)
            .ok_or_else(|| {
                format!(
                    "a mark names a tile the sheet doesn't have: {}",
                    entry.to_text()
                )
            })?;
        if marks.iter().any(|m| m.tile == tile) {
            return Err(format!("tile {} is marked twice", tile + 1));
        }
        let mark = match entry.get("mark").and_then(Json::as_str).unwrap_or("") {
            "keep" => Some(Mark::Keep),
            "reject" => Some(Mark::Reject),
            "" => None,
            other => return Err(format!("unknown mark `{other}` on tile {}", tile + 1)),
        };
        let note = entry
            .get("note")
            .and_then(Json::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if note.chars().count() > MAX_NOTE {
            return Err(format!(
                "the note on tile {} is over {MAX_NOTE} characters",
                tile + 1
            ));
        }
        if mark.is_some() || !note.is_empty() {
            marks.push(Marked { tile, mark, note });
        }
    }
    marks.sort_by_key(|m| m.tile);
    Ok(marks)
}

/// One recipe's line of a sheet's tally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TallyRow {
    pub recipe: String,
    /// How many of its variants were on the sheet.
    pub shown: usize,
    pub kept: usize,
    pub rejected: usize,
}

/// The tally of a finished sheet, one row per recipe in the sheet's order.
pub fn tally(sheet: &Sheet, tiles: &[Tile], marks: &[Marked]) -> Vec<TallyRow> {
    sheet
        .recipes
        .iter()
        .map(|recipe| {
            let count = |wanted: Option<Mark>| {
                tiles
                    .iter()
                    .enumerate()
                    .filter(|(_, tile)| &tile.recipe == recipe)
                    .filter(|(i, _)| {
                        wanted.is_none() || marks.iter().any(|m| m.tile == *i && m.mark == wanted)
                    })
                    .count()
            };
            TallyRow {
                recipe: recipe.clone(),
                shown: count(None),
                kept: count(Some(Mark::Keep)),
                rejected: count(Some(Mark::Reject)),
            }
        })
        .collect()
}

/// A tally as JSON, for the page: `[{"recipe": "...", "shown": 12, "kept": 3, "rejected": 5}]`.
pub fn tally_json(rows: &[TallyRow]) -> String {
    let rows: Vec<String> = rows
        .iter()
        .map(|row| {
            format!(
                "{{\"recipe\":{},\"shown\":{},\"kept\":{},\"rejected\":{}}}",
                json::quote(&row.recipe),
                row.shown,
                row.kept,
                row.rejected
            )
        })
        .collect();
    format!("[{}]", rows.join(","))
}

/// Text made safe to put in HTML, in an element or a quoted attribute.
pub fn html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// JSON made safe to sit inside a page's script: no `<`, so no text can close the script early.
fn in_script(json: String) -> String {
    json.replace('<', "\\u003c")
}

/// Subject rules as JSON for the page. Without `why`, which a blind sheet must not show: it
/// would say what a recipe is.
fn subjects_json(subjects: &[Subject], why: bool) -> String {
    let all: Vec<String> = subjects
        .iter()
        .map(|subject| {
            let mut text = format!(
                "{{\"rule\":{},\"source\":{},\"rationale\":{}",
                json::quote(&subject.rule),
                json::quote(&subject.source),
                json::quote(&subject.rationale)
            );
            if why {
                text.push_str(&format!(",\"why\":{}", json::quote(&subject.why)));
            }
            text.push('}');
            text
        })
        .collect();
    format!("[{}]", all.join(","))
}

fn groups_json(groups: &[Group]) -> String {
    let groups: Vec<String> = groups
        .iter()
        .map(|group| {
            let citations: Vec<String> = group.citations.iter().map(|c| json::quote(c)).collect();
            let mut text = format!(
                "{{\"recipe\":{},\"brief\":{},\"citations\":[{}],\"first\":{},\"count\":{}",
                json::quote(&group.recipe),
                json::quote(&group.brief),
                citations.join(","),
                group.first,
                group.count
            );
            // Left out for a model recipe, so its group reads as it always has.
            if group.code {
                text.push_str(",\"code\":true");
            }
            // Left out where there are none, so a group reads as it always has.
            if !group.subjects.is_empty() {
                text.push_str(&format!(
                    ",\"subjects\":{}",
                    subjects_json(&group.subjects, true)
                ));
            }
            text.push('}');
            text
        })
        .collect();
    format!("[{}]", groups.join(","))
}

/// What the critics made of each tile, for the page: `null` for a tile with no verdict, or
/// `{"outcome": "fail", "findings": ["fail palette.no_pure_black: ...", ...]}`.
fn critics_json(critics: &[Option<Verdict>]) -> String {
    let all: Vec<String> = critics
        .iter()
        .map(|verdict| match verdict {
            None => "null".to_string(),
            Some(verdict) => {
                let findings: Vec<String> =
                    verdict.findings.iter().map(|f| json::quote(f)).collect();
                format!(
                    "{{\"outcome\":\"{}\",\"findings\":[{}]}}",
                    verdict.outcome.name(),
                    findings.join(",")
                )
            }
        })
        .collect();
    format!("[{}]", all.join(","))
}

/// What the page is told of a tile that is a sound (`DECISIONS.md`, 2026-11-11, "Track G, M15
/// sound on the contact sheet"): the tile's picture is its waveform, and the page plays it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundTile {
    /// How long it lasts; none if the level critic hasn't measured it.
    pub seconds: Option<f64>,
    /// Its integrated loudness in LUFS, from the level critic; none if that hasn't measured it
    /// or found nothing over the gate. The page's switch plays every sound that has one at
    /// the same loudness.
    pub loudness: Option<f64>,
}

/// What the page is told of a tile's style score, from the style critic's latest event: report-
/// only (`DECISIONS.md`, 2026-11-10, Q23 B), so it is shown and fails nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleTile {
    /// The highest CSD style similarity to an exemplar.
    pub score: f64,
    /// That exemplar's path in the exemplar store.
    pub nearest: String,
}

fn styles_json(styles: &[Option<StyleTile>]) -> String {
    let all: Vec<String> = styles
        .iter()
        .map(|style| match style {
            Some(style) if style.score.is_finite() => format!(
                "{{\"score\":{},\"nearest\":{}}}",
                style.score,
                json::quote(&style.nearest)
            ),
            _ => "null".to_string(),
        })
        .collect();
    format!("[{}]", all.join(","))
}

/// What the page is told of a tile's colour against its recipe's colour target, from the colour
/// critic's latest event for that target (`DECISIONS.md`, 2026-11-15, "Track G, M15's colour
/// target: the details"). Shown, never a failure.
#[derive(Clone, Debug, PartialEq)]
pub struct ColourTile {
    /// The share of the subject near the target's colours, from 0 to 1.
    pub share: f64,
    /// The share the target expects.
    pub target: f64,
    /// The share near the colours it avoids, where it names any.
    pub avoided: Option<f64>,
}

fn colours_json(colours: &[Option<ColourTile>]) -> String {
    let all: Vec<String> = colours
        .iter()
        .map(|colour| match colour {
            Some(colour)
                if colour.share.is_finite()
                    && colour.target.is_finite()
                    && colour.avoided.is_none_or(f64::is_finite) =>
            {
                format!(
                    "{{\"share\":{},\"target\":{},\"avoided\":{}}}",
                    colour.share,
                    colour.target,
                    colour
                        .avoided
                        .map_or("null".to_string(), |avoided| avoided.to_string())
                )
            }
            _ => "null".to_string(),
        })
        .collect();
    format!("[{}]", all.join(","))
}

fn sounds_json(sounds: &[Option<SoundTile>]) -> String {
    let number = |value: Option<f64>| match value {
        Some(value) if value.is_finite() => format!("{value}"),
        _ => "null".to_string(),
    };
    let all: Vec<String> = sounds
        .iter()
        .map(|sound| match sound {
            None => "null".to_string(),
            Some(sound) => format!(
                "{{\"seconds\":{},\"loudness\":{}}}",
                number(sound.seconds),
                number(sound.loudness)
            ),
        })
        .collect();
    format!("[{}]", all.join(","))
}

/// What a sheet's page is made from.
#[derive(Clone, Copy, Debug)]
pub struct Page<'a> {
    pub sheet: &'a Sheet,
    /// How many tiles wait to be marked.
    pub tiles: usize,
    /// The token of this run of the server; the page posts with it.
    pub token: &'a str,
    /// The [`stamp`] of the waiting tiles.
    pub stamp: &'a str,
    /// What to say above each recipe's tiles. Left out of a blind sheet's page whatever is given.
    pub groups: &'a [Group],
    /// What the critics made of each waiting tile, in tile order; a tile past its end has none.
    /// A tile the critics failed is dimmed and says why, and one with reports has a small
    /// label (`DECISIONS.md`, 2026-11-11, "Track G, M15 one model, cut-out edges, and the
    /// critics on the sheet"). Left out of a blind sheet's page whatever is given.
    pub critics: &'a [Option<Verdict>],
    /// Which waiting tiles are sounds, in tile order; a picture has none, and so has a tile
    /// past the end. Given to a blind sheet's page too: it must play them, and its loudness
    /// switch needs the figures, though a blind page doesn't print a sound's loudness.
    pub sounds: &'a [Option<SoundTile>],
    /// Each waiting tile's style score, in tile order; none where it hasn't one. Left out of a
    /// blind sheet's page whatever is given.
    pub styles: &'a [Option<StyleTile>],
    /// Each waiting tile's colour against its recipe's colour target, in tile order; none where
    /// its recipe has no target or the tile wasn't measured against it. Left out of a blind
    /// sheet's page whatever is given.
    pub colours: &'a [Option<ColourTile>],
    /// Every subjects rule any of the sheet's recipes touches. An open sheet shows a recipe's
    /// rules above its tiles, from its group. A blind sheet has no groups, so it shows these
    /// once for the whole sheet, each rule once, with its source and without the reason.
    pub subjects: &'a [Subject],
    /// The sheet's tally so far. Shown only when no tile is waiting, so a blind sheet's recipes
    /// are never named beside tiles still to be scored.
    pub tally: Option<&'a [TallyRow]>,
}

/// A sheet's page: its waiting tiles to mark, or, when none wait, its tally. Images are fetched
/// from `tile/<n>.png` and `full/<n>.png` beside the page, a sound from `sound/<n>`, and the
/// marks are posted to `finish` with the token and the stamp.
///
/// A sound's tile shows `tile/<n>.png`, which is its waveform, and plays the sound when
/// clicked. A switch plays every sound at the loudness of the quietest one on the sheet, by
/// the level critic's measure; the files themselves are never changed.
///
/// A blind sheet's page names the sheet's title and its tiles' places only: its recipes appear
/// nowhere in it until the tally comes back.
pub fn page(page: &Page) -> String {
    let sheet = page.sheet;
    let done = match page.tally {
        Some(rows) if page.tiles == 0 => tally_json(rows),
        _ => "null".to_string(),
    };
    let groups = if sheet.blind { &[][..] } else { page.groups };
    let critics = if sheet.blind { &[][..] } else { page.critics };
    let styles = if sheet.blind { &[][..] } else { page.styles };
    let colours = if sheet.blind { &[][..] } else { page.colours };
    let mut whole_sheet: Vec<Subject> = Vec::new();
    if sheet.blind {
        for subject in page.subjects {
            if !whole_sheet.iter().any(|seen| seen.rule == subject.rule) {
                whole_sheet.push(subject.clone());
            }
        }
    }
    PAGE.replace("{{TITLE}}", &html(&sheet.title))
        .replace("{{SHEET}}", &in_script(json::quote(&sheet.id)))
        .replace("{{TILES}}", &page.tiles.to_string())
        .replace("{{TOKEN}}", &in_script(json::quote(page.token)))
        .replace("{{STAMP}}", &in_script(json::quote(page.stamp)))
        .replace("{{GROUPS}}", &in_script(groups_json(groups)))
        .replace("{{CRITICS}}", &in_script(critics_json(critics)))
        .replace("{{SOUNDS}}", &in_script(sounds_json(page.sounds)))
        .replace("{{STYLES}}", &in_script(styles_json(styles)))
        .replace("{{COLOURS}}", &in_script(colours_json(colours)))
        .replace(
            "{{SUBJECTS}}",
            &in_script(subjects_json(&whole_sheet, false)),
        )
        .replace(
            "{{SCORE_ONLY}}",
            if sheet.score_only { "true" } else { "false" },
        )
        .replace("{{BLIND}}", if sheet.blind { "true" } else { "false" })
        .replace("{{DONE}}", &in_script(done))
}

/// One line of the index of sheets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub id: String,
    pub title: String,
    /// How many tiles wait to be scored.
    pub tiles: usize,
    /// How many were scored in earlier rounds.
    pub scored: usize,
}

/// The page that lists every sheet, with a way to stop the server.
pub fn index_page(entries: &[IndexEntry], token: &str) -> String {
    let mut rows = String::new();
    for entry in entries {
        let (count, state) = match (entry.tiles, entry.scored) {
            (0, 0) => (
                "0 tiles".to_string(),
                "<span class=\"none\">no variants yet</span>",
            ),
            (0, scored) => (
                format!("{scored} tiles"),
                "<span class=\"done\">scored</span>",
            ),
            (tiles, 0) => (
                format!("{tiles} tiles"),
                "<span class=\"todo\">to score</span>",
            ),
            (tiles, scored) => (
                format!("{tiles} new, {scored} scored before"),
                "<span class=\"todo\">to score</span>",
            ),
        };
        rows.push_str(&format!(
            "<li><a href=\"sheet/{id}/\">{title}</a><span class=\"n\">{count}</span>{state}</li>\n",
            id = html(&entry.id),
            title = html(&entry.title),
        ));
    }
    INDEX
        .replace("{{ROWS}}", &rows)
        .replace("{{TOKEN}}", &in_script(json::quote(token)))
}

const INDEX: &str = r####"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Contact sheets</title>
<style>
  :root { --bg: #f5f2eb; --fg: #1e1c19; --muted: #615b50; --line: #d9d3c5; --card: #fffdf8; --accent: #1f6f5c; --warn: #9a3b2e; }
  @media (prefers-color-scheme: dark) { :root { --bg: #171614; --fg: #ece8df; --muted: #a8a193; --line: #35322c; --card: #201e1b; --accent: #5cc2a7; --warn: #e08a7c; } }
  * { box-sizing: border-box; }
  body { margin: 0; padding: 24px 16px 48px; background: var(--bg); color: var(--fg); font: 16px/1.5 system-ui, sans-serif; }
  main { max-width: 720px; margin: 0 auto; }
  h1 { font-size: 22px; margin: 0 0 4px; }
  p { color: var(--muted); margin: 0 0 20px; }
  ul { list-style: none; margin: 0 0 28px; padding: 0; border: 1px solid var(--line); border-radius: 10px; background: var(--card); }
  li { display: flex; gap: 12px; align-items: baseline; padding: 14px 16px; border-top: 1px solid var(--line); }
  li:first-child { border-top: 0; }
  li a { color: var(--fg); font-weight: 600; text-decoration: none; flex: 1; }
  li a:hover, li a:focus-visible { text-decoration: underline; }
  .n { color: var(--muted); font-size: 14px; font-variant-numeric: tabular-nums; }
  .done { color: var(--accent); font-size: 14px; }
  .todo { font-size: 14px; }
  .none { color: var(--muted); font-size: 14px; }
  button { font: inherit; padding: 8px 14px; border-radius: 8px; border: 1px solid var(--line); background: var(--card); color: var(--fg); cursor: pointer; }
  button:hover { border-color: var(--warn); color: var(--warn); }
  #said { margin-left: 12px; color: var(--muted); }
</style>
</head>
<body>
<main>
  <h1>Contact sheets</h1>
  <p>Pick a sheet to score. Your marks are written to each recipe's log when you finish a sheet, not before.</p>
  <ul>
{{ROWS}}  </ul>
  <button id="stop" type="button">Stop the server</button><span id="said" role="status"></span>
</main>
<script>
  const token = {{TOKEN}};
  // Tells the server a tab is still open, so it doesn't stop while one is.
  setInterval(() => { fetch("ping").catch(() => {}); }, 30000);
  document.getElementById("stop").addEventListener("click", async () => {
    const said = document.getElementById("said");
    try {
      await fetch("stop", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ token }) });
      said.textContent = "Stopped. You can close this tab.";
    } catch (error) {
      said.textContent = "Stopped, or already gone.";
    }
  });
</script>
</body>
</html>
"####;

const PAGE: &str = r####"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{{TITLE}}</title>
<style>
  :root { --bg: #f5f2eb; --fg: #1e1c19; --muted: #615b50; --line: #d9d3c5; --card: #fffdf8; --keep: #1f7a4d; --keep-bg: #e3f3ea; --reject: #a23a2c; --reject-bg: #f6e4e0; --accent: #1f6f5c; }
  @media (prefers-color-scheme: dark) { :root { --bg: #171614; --fg: #ece8df; --muted: #a8a193; --line: #35322c; --card: #201e1b; --keep: #62c990; --keep-bg: #18301f; --reject: #e38b7d; --reject-bg: #351d19; --accent: #5cc2a7; } }
  * { box-sizing: border-box; }
  body { margin: 0; background: var(--bg); color: var(--fg); font: 15px/1.45 system-ui, sans-serif; }
  header { position: sticky; top: 0; z-index: 5; display: flex; flex-wrap: wrap; gap: 8px 18px; align-items: center; padding: 10px 16px; background: var(--card); border-bottom: 1px solid var(--line); }
  header h1 { font-size: 17px; margin: 0; flex: 1 1 220px; }
  header a { color: var(--muted); font-size: 14px; }
  .counts { font-variant-numeric: tabular-nums; color: var(--muted); font-size: 14px; }
  .counts b { color: var(--fg); font-weight: 600; }
  button { font: inherit; border-radius: 8px; border: 1px solid var(--line); background: var(--card); color: var(--fg); cursor: pointer; padding: 6px 12px; }
  button:focus-visible, input:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  #finish { background: var(--accent); border-color: var(--accent); color: #fff; font-weight: 600; padding: 8px 16px; }
  @media (prefers-color-scheme: dark) { #finish { color: #10201b; } }
  #finish:disabled { opacity: .5; cursor: default; }
  main { padding: 16px; }
  .help { color: var(--muted); margin: 0 0 14px; max-width: 80ch; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 14px; }
  .tile { background: var(--card); border: 2px solid var(--line); border-radius: 10px; overflow: hidden; display: flex; flex-direction: column; }
  .tile.keep { border-color: var(--keep); background: var(--keep-bg); }
  .tile.reject { border-color: var(--reject); background: var(--reject-bg); }
  .tile.reject .shot img { opacity: .45; }
  .shot { display: block; padding: 0; border: 0; border-radius: 0; background: #fff; width: 100%; cursor: zoom-in; }
  .shot img { display: block; width: 100%; aspect-ratio: 1 / 1; object-fit: contain; }
  .shot.sound { position: relative; cursor: pointer; }
  .shot.sound img { aspect-ratio: 2 / 1; object-fit: fill; }
  .shot.sound .head { position: absolute; top: 0; bottom: 0; left: 0; width: 2px; background: var(--reject); display: none; }
  .tile.playing .shot.sound .head { display: block; }
  .tile.playing .shot.sound { outline: 2px solid var(--accent); outline-offset: -2px; }
  .heard { margin: 0; padding: 6px 8px 0; font-size: 13px; color: var(--muted); font-variant-numeric: tabular-nums; }
  .heard b { color: var(--fg); font-weight: 600; }
  .match { display: flex; gap: 6px; align-items: center; font-size: 14px; color: var(--muted); }
  .match[hidden] { display: none; }
  .row { display: flex; gap: 6px; align-items: center; padding: 8px; }
  .num { font-variant-numeric: tabular-nums; color: var(--muted); font-size: 13px; min-width: 2.2em; }
  .row button { flex: 1; padding: 6px 4px; }
  .tile.keep .k { background: var(--keep); border-color: var(--keep); color: #fff; }
  .tile.reject .r { background: var(--reject); border-color: var(--reject); color: #fff; }
  .note { margin: 0 8px 8px; padding: 6px 8px; font: inherit; font-size: 14px; border-radius: 6px; border: 1px solid var(--line); background: var(--bg); color: var(--fg); }
  #zoom { position: fixed; inset: 0; z-index: 20; display: none; background: rgba(0, 0, 0, .85); cursor: zoom-out; align-items: center; justify-content: center; padding: 12px; }
  #zoom.open { display: flex; }
  #zoom img { max-width: 100%; max-height: 100%; background: #fff; }
  #said { color: var(--reject); margin: 0 0 12px; }
  table { border-collapse: collapse; margin: 8px 0 20px; background: var(--card); }
  th, td { border: 1px solid var(--line); padding: 8px 14px; text-align: right; font-variant-numeric: tabular-nums; }
  th:first-child, td:first-child { text-align: left; }
  .group { grid-column: 1 / -1; margin-top: 10px; }
  .group h2 { font-size: 16px; margin: 0; }
  .group p { margin: 2px 0 0; color: var(--muted); max-width: 90ch; }
  .group ul { margin: 2px 0 0; padding-left: 18px; color: var(--muted); font-size: 13px; }
  .group.sub { margin-top: 4px; }
  .group.sub h3 { font-size: 14px; margin: 0; color: var(--reject); }
  .tile.failed { opacity: .55; }
  .tile.failed:hover, .tile.failed:focus-within, .tile.failed.keep { opacity: 1; }
  .subjects { grid-column: 1 / -1; margin: 6px 0 0; padding: 6px 10px; border-left: 3px solid var(--reject); background: var(--card); font-size: 14px; max-width: 100ch; }
  .subjects strong { display: block; }
  .subjects ul { margin: 2px 0 0; padding-left: 18px; color: var(--fg); font-size: 13px; }
  .style { margin: 0 8px 6px; font-size: 13px; color: var(--muted); font-variant-numeric: tabular-nums; }
  .twin { margin: 0 8px 8px; font-size: 13px; font-weight: 600; color: var(--reject); }
  .critic { margin: 0 8px 8px; font-size: 13px; color: var(--muted); }
  .critic summary { cursor: pointer; }
  .critic.fail summary { color: var(--reject); font-weight: 600; }
  .critic ul { margin: 4px 0 0; padding-left: 16px; }
  .critic li.fail { color: var(--reject); }
  .bar { display: inline-block; height: 10px; background: var(--keep); border-radius: 3px; vertical-align: middle; margin-right: 8px; }
</style>
</head>
<body>
<header>
  <h1>{{TITLE}}</h1>
  <span class="counts" id="counts"></span>
  <label class="match" id="matchbox" hidden><input type="checkbox" id="match"> <span id="matchsaid">Match loudness</span></label>
  <button id="finish" type="button">Finish this sheet</button>
  <a href="../../">All sheets</a>
</header>
<main>
  <p id="said" role="alert"></p>
  <div id="result"></div>
  <p class="help" id="help"></p>
  <div class="grid" id="grid"></div>
</main>
<div id="zoom" role="dialog" aria-label="Full size"><img alt="The tile at full size" id="zoomed"></div>
<script>
  const sheet = {{SHEET}};
  const tiles = {{TILES}};
  const token = {{TOKEN}};
  const scoreOnly = {{SCORE_ONLY}};
  const blind = {{BLIND}};
  const done = {{DONE}};
  const stamp = {{STAMP}};
  const groups = {{GROUPS}};
  const critics = {{CRITICS}};
  const sounds = {{SOUNDS}};
  const styles = {{STYLES}};
  const colours = {{COLOURS}};
  const subjects = {{SUBJECTS}};
  // The subject rules to review tiles against: each rule, what it is for, and its source.
  function subjectBox(rules, lead) {
    const box = document.createElement("div");
    box.className = "subjects";
    const head = document.createElement("strong");
    head.textContent = lead;
    box.appendChild(head);
    const list = document.createElement("ul");
    for (const rule of rules) {
      const item = document.createElement("li");
      item.textContent = rule.rule + (rule.why ? " (" + rule.why + ")" : "") + ". " +
        (rule.rationale ? rule.rationale + " " : "") + "Source: " + rule.source;
      list.appendChild(item);
    }
    box.appendChild(list);
    return box;
  }
  // Marks are by place, so they are kept under the stamp of the tiles they were made on.
  const key = "sheet:" + sheet + ":" + stamp;
  const cells = [];
  const esc = (text) => String(text).replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c]));
  // Tells the server a tab is still open, so it doesn't stop while one is.
  setInterval(() => { fetch("../../ping").catch(() => {}); }, 30000);
  const grid = document.getElementById("grid");
  const said = document.getElementById("said");

  // Sounds: one player for the whole sheet, so only one tile is ever heard at a time. Each file
  // plays as it is unless the switch is on; then every sound with a measured loudness plays at
  // the loudness of the quietest one, so none is turned up and none can clip. The gain is a
  // Web Audio gain, which is a plain multiplier; where that isn't there, the player's own
  // volume stands in.
  const measured = sounds.filter((s) => s && typeof s.loudness === "number").map((s) => s.loudness);
  const quietest = measured.length ? Math.min(...measured) : null;
  const matchKey = "sheet-match-loudness";
  let matching = false;
  try { matching = localStorage.getItem(matchKey) === "1"; } catch (error) { matching = false; }
  const gainFor = (i) => {
    const s = sounds[i];
    if (!matching || quietest === null || !s || typeof s.loudness !== "number") return 1;
    return Math.pow(10, (quietest - s.loudness) / 20);
  };
  const player = new Audio();
  let playing = -1;
  let gainNode = null;
  function setGain(i) {
    const gain = gainFor(i);
    if (gainNode) gainNode.gain.value = gain; else player.volume = gain;
  }
  function stopSound() {
    player.pause();
    if (playing >= 0 && cells[playing]) cells[playing].classList.remove("playing");
    playing = -1;
  }
  function playSound(i) {
    if (playing === i) { stopSound(); return; }
    stopSound();
    if (!gainNode && (window.AudioContext || window.webkitAudioContext)) {
      // Made on the first click: a page may not start sound before one.
      try {
        const context = new (window.AudioContext || window.webkitAudioContext)();
        gainNode = context.createGain();
        context.createMediaElementSource(player).connect(gainNode);
        gainNode.connect(context.destination);
        player.volume = 1;
      } catch (error) { gainNode = null; }
    }
    playing = i;
    setGain(i);
    player.src = "sound/" + i;
    cells[i].classList.add("playing");
    player.play().catch(() => { said.textContent = "Tile " + (i + 1) + " could not be played."; stopSound(); });
  }
  player.addEventListener("ended", stopSound);
  player.addEventListener("timeupdate", () => {
    if (playing < 0 || !cells[playing] || !player.duration) return;
    const head = cells[playing].querySelector(".head");
    if (head) head.style.left = (100 * player.currentTime / player.duration) + "%";
  });
  if (sounds.some((s) => s)) {
    const box = document.getElementById("match");
    document.getElementById("matchbox").hidden = false;
    document.getElementById("matchsaid").textContent = quietest === null
      ? "Match loudness (no sound here has a measured loudness)"
      : "Match loudness (play every sound at the quietest one's level" + (blind ? "" : ", " + quietest.toFixed(1) + " LUFS") + ")";
    box.checked = matching;
    box.disabled = quietest === null;
    box.addEventListener("change", () => {
      matching = box.checked;
      try { localStorage.setItem(matchKey, matching ? "1" : "0"); } catch (error) { /* this visit only */ }
      if (playing >= 0) setGain(playing);
    });
  }

  // Marks are kept in this browser until the sheet is finished, so a reload loses nothing.
  let state = {};
  try { state = JSON.parse(localStorage.getItem(key) || "{}"); } catch (error) { state = {}; }
  const save = () => { try { localStorage.setItem(key, JSON.stringify(state)); } catch (error) { /* marks stay on the page */ } };
  const at = (i) => state[i] || (state[i] = { mark: "", note: "" });

  function showTally(rows, masters) {
    const most = Math.max(1, ...rows.map((row) => row.kept));
    const body = rows.map((row) =>
      "<tr><td>" + esc(row.recipe) + "</td><td>" + row.shown + "</td><td><span class=\"bar\" style=\"width:" + Math.round(80 * row.kept / most) + "px\"></span>" + row.kept + "</td><td>" + row.rejected + "</td></tr>").join("");
    document.getElementById("result").innerHTML =
      "<h2>This sheet is scored</h2><p class=\"help\">Your marks are in each recipe's log. Kept counts by recipe:</p>" +
      "<table><thead><tr><th>Recipe</th><th>Shown</th><th>Kept</th><th>Rejected</th></tr></thead><tbody>" + body + "</tbody></table>" +
      (masters.length ? "<p class=\"help\">Kept as: " + masters.map(esc).join(", ") + "</p>" : "");
    document.getElementById("finish").hidden = true;
    document.getElementById("counts").hidden = true;
    document.getElementById("help").hidden = true;
    grid.hidden = true;
  }

  function count() {
    let kept = 0, rejected = 0;
    for (let i = 0; i < tiles; i++) { const m = (state[i] || {}).mark; if (m === "keep") kept++; else if (m === "reject") rejected++; }
    document.getElementById("counts").innerHTML = "<b>" + kept + "</b> kept, <b>" + rejected + "</b> rejected, <b>" + (tiles - kept - rejected) + "</b> unmarked of " + tiles;
  }

  function paint(i) {
    const el = cells[i];
    const mark = at(i).mark;
    el.classList.toggle("keep", mark === "keep");
    el.classList.toggle("reject", mark === "reject");
    el.querySelector(".k").setAttribute("aria-pressed", mark === "keep");
    el.querySelector(".r").setAttribute("aria-pressed", mark === "reject");
  }

  function set(i, mark) {
    at(i).mark = at(i).mark === mark ? "" : mark;
    save(); paint(i); count();
  }

  if (done) {
    showTally(done, []);
  } else if (tiles === 0) {
    document.getElementById("result").innerHTML =
      "<h2>Nothing is waiting on this sheet</h2><p class=\"help\">Its recipes have no variants yet. Run a recipe, then start the sheet server again.</p>";
    document.getElementById("finish").hidden = true;
    document.getElementById("counts").hidden = true;
  } else {
    document.getElementById("help").textContent =
      (blind ? "The tiles are in a shuffled order and nothing says what made each one. " : "") +
      "Mark each tile Keep or Reject, or leave it. Press a button again to clear it. Click an image to see it full size. With the pointer over a tile, K keeps it and R rejects it." +
      (sounds.some((s) => s) ? " A sound is shown as its waveform: click it, or press P over its tile, to play it or stop it. Each plays as it was made unless Match loudness is on; the file is the same either way." : "") +
      (scoreOnly
        ? " On this sheet a keep is a score only: nothing is copied to the masters."
        : " A keep is copied to the masters as a numbered file, a reject is listed in the rejects manifest, and a tile you leave unmarked stays undecided.");
    if (subjects.length) {
      grid.appendChild(subjectBox(subjects, "Some tiles on this sheet fall under subject rules. Review them against these sources:"));
    }
    for (let i = 0; i < tiles; i++) {
      const group = groups.find((g) => g.first === i);
      if (group) {
        // What this recipe is for, and what it cites, above its tiles.
        const head = document.createElement("div");
        head.className = "group";
        const name = document.createElement("h2");
        name.textContent = group.recipe;
        head.appendChild(name);
        const brief = document.createElement("p");
        brief.textContent = group.brief;
        head.appendChild(brief);
        if (group.citations.length) {
          const list = document.createElement("ul");
          for (const citation of group.citations) {
            const item = document.createElement("li");
            item.textContent = citation;
            list.appendChild(item);
          }
          head.appendChild(list);
        }
        if (group.code) {
          const drawn = document.createElement("p");
          drawn.textContent = "Drawn in code: a keep chooses this render's seed for the recipe. Nothing is copied to the masters.";
          head.appendChild(drawn);
        }
        if (group.subjects && group.subjects.length) {
          head.appendChild(subjectBox(group.subjects, "This recipe falls under subject rules. Review its tiles against these sources:"));
        }
        grid.appendChild(head);
      }
      // What the critics made of this tile. The ones they failed come last in each recipe.
      const critic = critics[i] || null;
      const failed = !!critic && critic.outcome === "fail";
      const before = i > 0 ? critics[i - 1] : null;
      if (failed && (group || !before || before.outcome !== "fail")) {
        const sub = document.createElement("div");
        sub.className = "group sub";
        const name = document.createElement("h3");
        name.textContent = "Failed the critics";
        sub.appendChild(name);
        const why = document.createElement("p");
        why.textContent = "Each of these broke an approved rule of the style bible. " +
          (scoreOnly
            ? "A keep here is recorded as kept over the critics."
            : "Keeping one rescues it: it becomes a master, and its log records what it was kept over.");
        sub.appendChild(why);
        grid.appendChild(sub);
      }
      const el = document.createElement("div");
      el.className = failed ? "tile failed" : "tile";
      el.dataset.i = i;
      const sound = sounds[i] || null;
      // A sound's length always; its loudness only where the critics' results are shown.
      const heard = !sound ? "" :
        "<p class=\"heard\">Sound" +
        (typeof sound.seconds === "number" ? ", <b>" + sound.seconds.toFixed(sound.seconds < 10 ? 2 : 1) + " s</b>" : "") +
        (!blind && typeof sound.loudness === "number" ? ", <b>" + sound.loudness.toFixed(1) + " LUFS</b>" : "") +
        (!blind && typeof sound.loudness !== "number" && typeof sound.seconds === "number" ? ", too quiet to measure" : "") +
        "</p>";
      el.innerHTML =
        (sound
          ? "<button class=\"shot sound\" type=\"button\" aria-label=\"Play or stop tile " + (i + 1) + "\"><img loading=\"lazy\" alt=\"The waveform of tile " + (i + 1) + "\" src=\"tile/" + i + ".png\"><span class=\"head\"></span></button>" + heard
          : "<button class=\"shot\" type=\"button\" aria-label=\"Tile " + (i + 1) + " at full size\"><img loading=\"lazy\" alt=\"Tile " + (i + 1) + "\" src=\"tile/" + i + ".png\"></button>") +
        "<div class=\"row\"><span class=\"num\">" + (i + 1) + "</span><button class=\"k\" type=\"button\">Keep</button><button class=\"r\" type=\"button\">Reject</button></div>" +
        "<input class=\"note\" type=\"text\" maxlength=\"500\" placeholder=\"Note\" aria-label=\"Note for tile " + (i + 1) + "\">";
      // The style critic's score against the exemplars: shown, never a failure.
      const style = styles[i] || null;
      if (style) {
        const said = document.createElement("p");
        said.className = "style";
        said.textContent = "Style " + style.score.toFixed(2) + ", closest to " + style.nearest;
        el.appendChild(said);
      }
      // The tile's colour against its recipe's colour target: it ranks, never fails.
      const colour = colours[i] || null;
      if (colour) {
        const percent = (share) => Math.round(share * 100) + "%";
        const said = document.createElement("p");
        said.className = "style colour";
        said.textContent = "Colour " + percent(colour.share) + " (target " + percent(colour.target) + ")" +
          (typeof colour.avoided === "number" ? " · avoid " + percent(colour.avoided) : "");
        el.appendChild(said);
      }
      // A tile nearly the same as a kept master says so in plain sight, not in the folded list.
      const TWIN = "report near_duplicate: ";
      const twin = critic ? critic.findings.find((line) => line.startsWith(TWIN)) : null;
      if (twin) {
        const note = document.createElement("p");
        note.className = "twin";
        const said = twin.slice(TWIN.length);
        note.textContent = said.charAt(0).toUpperCase() + said.slice(1);
        el.appendChild(note);
      }
      const findings = critic ? critic.findings.filter((line) => !line.startsWith(TWIN)) : [];
      if (findings.length) {
        const kind = (line) => (line.startsWith("fail ") ? "fail" : "report");
        const broken = findings.filter((line) => kind(line) === "fail").length;
        const waiting = findings.length - broken;
        const box = document.createElement("details");
        box.className = failed ? "critic fail" : "critic";
        box.open = failed;
        const summary = document.createElement("summary");
        summary.textContent = failed
          ? "Failed the critics: " + broken + (broken === 1 ? " rule broken" : " rules broken")
          : "Measured against " + waiting + (waiting === 1 ? " rule" : " rules") + " not yet approved";
        box.appendChild(summary);
        const list = document.createElement("ul");
        // What an approved rule said comes first.
        const lines = findings.filter((line) => kind(line) === "fail")
          .concat(findings.filter((line) => kind(line) !== "fail"));
        for (const line of lines) {
          const item = document.createElement("li");
          item.className = kind(line);
          item.textContent = line.replace(/^(fail|report) /, "");
          list.appendChild(item);
        }
        box.appendChild(list);
        el.appendChild(box);
      }
      grid.appendChild(el);
      cells.push(el);
      el.querySelector(".k").addEventListener("click", () => set(i, "keep"));
      el.querySelector(".r").addEventListener("click", () => set(i, "reject"));
      el.querySelector(".shot").addEventListener("click", () => {
        if (sound) { playSound(i); return; }
        document.getElementById("zoomed").src = "full/" + i + ".png";
        document.getElementById("zoom").classList.add("open");
      });
      const note = el.querySelector(".note");
      note.value = at(i).note;
      note.addEventListener("input", () => { at(i).note = note.value; save(); });
      paint(i);
    }
    count();
  }

  document.getElementById("zoom").addEventListener("click", () => document.getElementById("zoom").classList.remove("open"));
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") document.getElementById("zoom").classList.remove("open");
    if (event.target.tagName === "INPUT" || done) return;
    const hovered = document.querySelector(".tile:hover");
    if (!hovered) return;
    if (event.key === "k" || event.key === "K") set(Number(hovered.dataset.i), "keep");
    if (event.key === "r" || event.key === "R") set(Number(hovered.dataset.i), "reject");
    if ((event.key === "p" || event.key === "P") && sounds[Number(hovered.dataset.i)]) playSound(Number(hovered.dataset.i));
  });

  document.getElementById("finish").addEventListener("click", async () => {
    let kept = 0, rejected = 0;
    const marks = [];
    for (let i = 0; i < tiles; i++) {
      const m = state[i];
      if (!m) continue;
      if (m.mark === "keep") kept++;
      if (m.mark === "reject") rejected++;
      if (m.mark || (m.note || "").trim()) marks.push({ tile: i, mark: m.mark, note: m.note || "" });
    }
    const left = tiles - kept - rejected;
    // A round closes every row at once, so name the rows nothing was decided in.
    const bare = groups.filter((g) => {
      for (let i = g.first; i < g.first + g.count; i++) if (state[i] && state[i].mark) return false;
      return true;
    });
    const warning = groups.length > 1 && bare.length
      ? bare.length + " of " + groups.length + " rows have nothing kept or rejected: " + bare.map((g) => g.recipe).join(", ") +
        ". Finishing closes every row on this sheet, not only the ones you marked.\n\n"
      : "";
    if (!confirm(warning + "Finish this sheet with" + kept + " kept, " + rejected + " rejected and " + left + " unmarked? Your marks are then written to the logs and can't be changed here." + (scoreOnly ? "" : " Each keep is copied to the masters."))) return;
    const button = document.getElementById("finish");
    button.disabled = true;
    said.textContent = "";
    try {
      const reply = await fetch("finish", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ token, stamp, marks }) });
      const answer = await reply.json();
      if (!reply.ok || !answer.ok) throw new Error(answer.error || "the server refused the marks");
      try { localStorage.removeItem(key); } catch (error) { /* nothing to clear */ }
      showTally(answer.tally, answer.masters || []);
    } catch (error) {
      said.textContent = "Not saved: " + error.message + ". Your marks are still on this page.";
      button.disabled = false;
    }
  });
</script>
</body>
</html>
"####;
