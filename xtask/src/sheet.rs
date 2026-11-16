//! The contact sheet's server (track G, M15 wave 2): `cargo xtask asset-sheet <art>` serves a
//! game's contact sheets on this machine, and writes what the owner marks into each recipe's
//! provenance log.
//!
//! Decided in `DECISIONS.md`, 2026-11-10: "Track G wave 2, M15 the asset pipeline" (Q32: a local
//! page served by xtask; keep, reject and a note per tile are posted back and written as the
//! owner's events; this server is the only code that writes an owner's event, and a test checks
//! no other source builds one; a PNG of each sheet is kept) and "Track G, M15 the model test's
//! contact sheet, and the cut-out choice put off" (a keep on a score-only sheet copies nothing).
//! Real keeps follow "Track G, M15 the model test's setup, picks and pushing" (numbered masters
//! sharing one log; rejects stay where they were made), "Track G, M15 a game's art folder" (the
//! paths) and "Track G, M15 real keeps, and the model test's logs" (a finished sheet shows only
//! the variants it hasn't shown; an unmarked tile stays undecided).
//!
//! The sheet's logic and its page are `engine_agent::sheet`'s. This file reads the files, makes
//! the thumbnails, listens on the loopback address only, and appends the events. That the
//! person at the page is the owner is taken on trust: the guard is on the code, not on who
//! clicks.

use crate::asset::{
    Art, Loaded, Media, critic, critics_of, load, media_of, read_text, sound_of, today,
    variant_media,
};
use crate::sha256::hex_digest;
use engine_agent::bible::Date;
use engine_agent::critic::{COLOUR, COLOUR_VERSION, LEVEL, colour_stamp};
use engine_agent::provenance::{self, CriticOutcome, Log, OwnerKind, OwnerMark, Shown, Verdict};
use engine_agent::recipe::ColourTarget;
use engine_agent::sheet::{
    self, ColourTile, IndexEntry, Mark, Marked, Sheet, SoundTile, StyleTile, Subject, TallyRow,
    Tile,
};
use engine_audio_decode::wav::Sound;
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

/// The size of the picture of a sound, its waveform, which is its tile on the page and its cell
/// in the kept sheet picture (`DECISIONS.md`, 2026-11-11, "Track G, M15 sound on the contact
/// sheet"). How it is drawn is the builder's.
const WAVE: (u32, u32) = (512, 256);
/// How many rows the waveform's middle line takes.
const WAVE_LINE: u32 = 1;
/// The waveform's colour: the page's accent green, on the clear ground the page shows as white.
const WAVE_COLOUR: [u8; 4] = [0x1f, 0x6f, 0x5c, 0xff];

/// The picture of a sound: time from left to right over the whole sound, and in each column a
/// bar from the lowest to the highest sample any channel has in that stretch, with full scale
/// reaching the top and bottom edges. A middle line marks silence. Nothing is scaled to fit, so
/// a quiet sound looks small.
pub fn waveform(sound: &Sound) -> Result<Image, String> {
    let (width, height) = WAVE;
    let middle = height / 2;
    let reach = f64::from(middle - 1);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let row_of = |sample: f64| {
        let row = (f64::from(middle) - sample.clamp(-1.0, 1.0) * reach).round();
        (row.max(0.0) as u32).min(height - 1)
    };
    for (x, (low, high)) in sound.peaks(width as usize).into_iter().enumerate() {
        let (top, bottom) = (row_of(high), row_of(low));
        let line = middle..middle + WAVE_LINE;
        for y in top.min(line.start)..=bottom.max(line.end - 1) {
            if (top..=bottom).contains(&y) || line.contains(&y) {
                let at = ((y * width + x as u32) * 4) as usize;
                pixels[at..at + 4].copy_from_slice(&WAVE_COLOUR);
            }
        }
    }
    Image::new(WAVE, pixels)
}

/// Whether a tile's file is a sound, by how its name ends.
fn is_sound(file: &str) -> bool {
    matches!(media_of(file), Some((_, Media::Sound)))
}

/// The most a request's body may be: far above any sheet's marks.
const MAX_BODY: usize = 1024 * 1024;

/// What a sheet needs to know about one of its recipes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub id: String,
    pub class: String,
    pub brief: String,
    pub citations: Vec<String>,
    /// The subjects rules the recipe touches: shown with their sources above its tiles, and
    /// recorded on every mark of them (`DECISIONS.md`, 2026-11-10, Q33, and 2026-11-11, "Track
    /// G, M15 sensitive subjects on the contact sheet").
    pub subjects: Vec<Subject>,
    /// Whether the recipe is drawn in code: its log is beside where its masters would be, and a
    /// keep of one of its renders is a choice of seed that copies nothing (`DECISIONS.md`,
    /// 2026-11-11, "Track G, M15 code-drawn assets, and what comes next").
    pub code: bool,
}

/// A sheet with the tiles waiting to be scored, and what its recipes' logs say of earlier rounds.
#[derive(Clone, Debug)]
pub struct Ready {
    pub sheet: Sheet,
    /// The tiles this sheet hasn't shown yet, in the order the page shows them.
    pub tiles: Vec<Tile>,
    /// What the critics made of each waiting tile under the bible as it is, read from its
    /// recipe's log; none for a tile they haven't all measured.
    pub critics: Vec<Option<Verdict>>,
    /// Which waiting tiles are sounds, each with its length and loudness as the level critic
    /// last measured them; none for a picture.
    pub sounds: Vec<Option<SoundTile>>,
    /// Each waiting tile's latest style score, from its recipe's log; none where it has none.
    pub styles: Vec<Option<StyleTile>>,
    /// Each waiting tile's colour against its recipe's colour target as the target is now, from
    /// the colour critic's latest event for it; none where the recipe has no target or the tile
    /// wasn't measured against this one.
    pub colours: Vec<Option<ColourTile>>,
    /// The sheet's tally over every round finished so far, or none if it was never finished.
    pub finished: Option<Vec<TallyRow>>,
    /// The round the waiting tiles are: one more than the last round finished.
    pub round: u32,
    /// The sheet's recipes, those the art folder has.
    pub recipes: Vec<About>,
}

/// The folder a game's sheet files are in.
pub fn sheets_dir(art: &Art) -> PathBuf {
    art.root.join("sheets")
}

/// The file name of the picture of one round of a sheet: `<sheet>.sheet.png` for round 1 and
/// `<sheet>.sheet-<round>.png` after.
fn picture_name(sheet: &str, round: u32) -> String {
    if round <= 1 {
        format!("{sheet}.sheet.png")
    } else {
        format!("{sheet}.sheet-{round}.png")
    }
}

/// Where the picture of one round of a sheet is written: in the variants folder, which is never
/// committed. Every round of every sheet has one.
pub fn picture_path(art: &Art, sheet: &str, round: u32) -> PathBuf {
    art.root.join("variants").join(picture_name(sheet, round))
}

/// Where the picture of a round that made masters is also kept: directly in `masters/`, beside
/// the masters, where Git LFS takes it with them (`DECISIONS.md`, 2026-11-11, "Track G, M15 open
/// points"). The masters check knows such a file by its name and lets it be.
pub fn kept_picture_path(art: &Art, sheet: &str, round: u32) -> PathBuf {
    art.masters().join(picture_name(sheet, round))
}

/// A recipe's variants in its folder, pictures and sounds, as `(number, file)`.
fn recipe_variants(art: &Art, recipe: &str) -> Vec<(u32, String)> {
    let Ok(entries) = std::fs::read_dir(art.variants(recipe)) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            variant_media(&name).map(|(number, _)| (number, name))
        })
        .collect()
}

/// What the page is told of a tile that is a sound: its length and loudness from the level
/// critic's latest measure of the file in its recipe's log, whatever bible that was under,
/// since neither depends on the rules. None for a picture.
/// A tile's latest style score in its recipe's log, for the file as its `generated` event
/// recorded it.
fn style_tile(log: Option<&Log>, tile: &Tile) -> Option<StyleTile> {
    let log = log?;
    let sha256 = log
        .events
        .iter()
        .find(|e| {
            e.kind == "generated"
                && e.integer("variant") == Some(i64::from(tile.variant))
                && e.text("file") == Some(tile.file.as_str())
        })?
        .text("sha256")?;
    let event = log.events.iter().rev().find(|e| {
        e.kind == "critic"
            && e.text("critic") == Some(crate::style::STYLE)
            && e.text("file") == Some(tile.file.as_str())
            && e.text("sha256") == Some(sha256)
    })?;
    Some(StyleTile {
        score: event.number("style")?,
        nearest: event.text("nearest").unwrap_or_default().to_owned(),
    })
}

/// A file's colour against `target`, from the colour critic's latest event for exactly that
/// file (as its `generated` event recorded it) and that target (by its stamp), with its score:
/// what the sheet ranks by and what the tile says (`DECISIONS.md`, 2026-11-15, "Track G, M15's
/// colour target: the details"). None if it hasn't been measured against this target.
fn colour_of(
    log: Option<&Log>,
    target: &ColourTarget,
    variant: u32,
    file: &str,
) -> Option<(f64, ColourTile)> {
    let log = log?;
    let sha256 = log
        .events
        .iter()
        .find(|e| {
            e.kind == "generated"
                && e.integer("variant") == Some(i64::from(variant))
                && e.text("file") == Some(file)
        })?
        .text("sha256")?;
    let stamp = colour_stamp(target);
    let event = log.events.iter().rev().find(|e| {
        e.kind == "critic"
            && e.text("critic") == Some(COLOUR)
            && e.integer("version") == Some(i64::from(COLOUR_VERSION))
            && e.text("file") == Some(file)
            && e.text("sha256") == Some(sha256)
            && e.text("target_stamp") == Some(stamp.as_str())
    })?;
    Some((
        event.number("score")?,
        ColourTile {
            share: event.number("share")?,
            target: target.share,
            avoided: event.number("avoided"),
        },
    ))
}

fn sound_tile(log: Option<&Log>, tile: &Tile) -> Option<SoundTile> {
    if !is_sound(&tile.file) {
        return None;
    }
    let measured = log.and_then(|log| {
        let sha256 = log
            .events
            .iter()
            .find(|e| {
                e.kind == "generated"
                    && e.integer("variant") == Some(i64::from(tile.variant))
                    && e.text("file") == Some(tile.file.as_str())
            })?
            .text("sha256")?;
        log.events.iter().rev().find(|e| {
            e.kind == "critic"
                && e.text("critic") == Some(LEVEL)
                && e.text("file") == Some(tile.file.as_str())
                && e.text("sha256") == Some(sha256)
        })
    });
    Some(SoundTile {
        seconds: measured.and_then(|e| e.number("seconds")),
        loudness: measured.and_then(|e| e.number("loudness")),
    })
}

/// A recipe's log as text: the working one in its variants folder, or, where that folder isn't
/// on this machine, the copy beside its masters. None if it has neither.
fn log_text(art: &Art, about: &About) -> Result<Option<String>, String> {
    for path in [art.log(&about.id), art.master_log(&about.class, &about.id)] {
        if path.is_file() {
            return read_text(&path).map(Some);
        }
    }
    Ok(None)
}

/// What the recipes' logs say a sheet has done so far.
struct History {
    /// Every variant the sheet has shown, as its recipe and number.
    seen: Vec<(String, u32)>,
    /// The tally over every round, one row per recipe in the sheet's order.
    rows: Vec<TallyRow>,
    /// How many rounds were finished; 0 if the sheet was never scored.
    rounds: u32,
}

fn history(art: &Art, sheet: &Sheet, recipes: &[About]) -> Result<History, String> {
    let mut history = History {
        seen: Vec::new(),
        rows: Vec::new(),
        rounds: 0,
    };
    for recipe in &sheet.recipes {
        let mut row = TallyRow {
            recipe: recipe.clone(),
            shown: 0,
            kept: 0,
            rejected: 0,
        };
        let text = match recipes.iter().find(|about| &about.id == recipe) {
            Some(about) => log_text(art, about)?,
            None => None,
        };
        if let Some(text) = text {
            let log = Log::parse(&text).map_err(|e| format!("the log of `{recipe}`: {e}"))?;
            for event in &log.events {
                if event.text("sheet") != Some(sheet.id.as_str()) {
                    continue;
                }
                match event.kind.as_str() {
                    "shown" => {
                        row.shown += 1;
                        if let Some(variant) =
                            event.integer("variant").and_then(|n| u32::try_from(n).ok())
                        {
                            history.seen.push((recipe.clone(), variant));
                        }
                        // A shown event with no round is from round 1.
                        let round = event
                            .integer("round")
                            .and_then(|n| u32::try_from(n).ok())
                            .unwrap_or(1);
                        history.rounds = history.rounds.max(round);
                    }
                    "selected" => row.kept += 1,
                    "rejected" => row.rejected += 1,
                    _ => {}
                }
            }
        }
        history.rows.push(row);
    }
    Ok(history)
}

/// What the critics made of a tile's file under the bible with this hash, from its recipe's log:
/// the file as its `generated` event recorded it, measured by every critic that measures a file
/// of its colour type. None if any of that is missing.
fn verdict_of(log: &Log, tile: &Tile, bible_hash: &str) -> Option<Verdict> {
    let generated = log.events.iter().find(|e| {
        e.kind == "generated"
            && e.integer("variant") == Some(i64::from(tile.variant))
            && e.text("file") == Some(tile.file.as_str())
    })?;
    log.verdict(
        &tile.file,
        generated.text("sha256")?,
        bible_hash,
        &critics_of(generated),
    )
}

/// Reads every sheet in the art folder's `sheets/`, in file order, each with the tiles it hasn't
/// shown yet and its tally so far. On a sheet that isn't blind, the tiles the critics failed
/// come last within their recipe. Every fault is reported with its file: a sheet that doesn't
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
    let bible_hash = format!("{:016x}", loaded.bible.content_hash());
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
        let recipes: Vec<About> = parsed
            .recipes
            .iter()
            .filter_map(|id| loaded.recipes.iter().find(|(_, r)| &r.id == id))
            .map(|(_, recipe)| About {
                id: recipe.id.clone(),
                class: recipe.class.clone(),
                brief: recipe.brief.clone(),
                citations: recipe.citations.clone(),
                subjects: recipe.subject_rules(&loaded.bible),
                code: recipe.code().is_some(),
            })
            .collect();
        match history(art, &parsed, &recipes) {
            // Only what the sheet hasn't shown waits: a finished sheet whose recipes gained
            // variants goes back to being scored, with just the new ones.
            Ok(history) => {
                // The history read every log, so one that doesn't read here has none.
                let logs: Vec<(&str, Option<Log>)> = recipes
                    .iter()
                    .map(|about| {
                        let log = log_text(art, about)
                            .ok()
                            .flatten()
                            .and_then(|text| Log::parse(&text).ok());
                        (about.id.as_str(), log)
                    })
                    .collect();
                let verdict = |tile: &Tile| {
                    logs.iter()
                        .find(|(id, _)| *id == tile.recipe)
                        .and_then(|(_, log)| log.as_ref())
                        .and_then(|log| verdict_of(log, tile, &bible_hash))
                };
                // A take painted from a reference the recipe no longer names isn't offered: it
                // was made from a superseded input (`DECISIONS.md`, 2026-11-14, "Sheets skip
                // takes painted from a superseded input").
                let current = |recipe: &str, variant: u32| -> bool {
                    let Some(named) = loaded
                        .recipes
                        .iter()
                        .find(|(_, r)| r.id == recipe)
                        .and_then(|(_, r)| r.model())
                        .and_then(|m| m.reference.as_deref())
                    else {
                        return true;
                    };
                    let made_from = logs
                        .iter()
                        .find(|(id, _)| *id == recipe)
                        .and_then(|(_, log)| log.as_ref())
                        .and_then(|log| {
                            log.events.iter().find(|e| {
                                e.kind == "generated"
                                    && e.integer("variant") == Some(i64::from(variant))
                            })
                        })
                        .map(|e| e.text("reference"));
                    // A take with no generated event to read is offered as before.
                    made_from.is_none_or(|r| r == Some(named))
                };
                let fresh: Vec<(String, Vec<(u32, String)>)> = variants
                    .iter()
                    .map(|(id, list)| {
                        let kept = list.iter().filter(|(n, _)| current(id, *n)).cloned();
                        (id.clone(), kept.collect())
                    })
                    .collect();
                let log_of = |recipe: &str| {
                    logs.iter()
                        .find(|(id, _)| *id == recipe)
                        .and_then(|(_, log)| log.as_ref())
                };
                let target_of = |recipe: &str| {
                    loaded
                        .recipes
                        .iter()
                        .find(|(_, r)| r.id == recipe)
                        .and_then(|(_, r)| r.colour_target.as_ref())
                };
                // A recipe with a colour target is ranked by each variant's score against it.
                let scores: Vec<(String, Vec<(u32, f64)>)> = fresh
                    .iter()
                    .filter_map(|(id, list)| {
                        let target = target_of(id)?;
                        let scored = list
                            .iter()
                            .filter_map(|(n, file)| {
                                colour_of(log_of(id), target, *n, file).map(|(s, _)| (*n, s))
                            })
                            .collect();
                        Some((id.clone(), scored))
                    })
                    .collect();
                let waiting = sheet::ranked(&parsed, &fresh, &history.seen, &scores);
                let tiles = sheet::failed_last(&parsed, waiting, |tile| {
                    verdict(tile).is_some_and(|v| v.outcome == CriticOutcome::Fail)
                });
                let critics = tiles.iter().map(&verdict).collect();
                let colours = tiles
                    .iter()
                    .map(|tile| {
                        let target = target_of(&tile.recipe)?;
                        colour_of(log_of(&tile.recipe), target, tile.variant, &tile.file)
                            .map(|(_, colour)| colour)
                    })
                    .collect();
                let sounds = tiles
                    .iter()
                    .map(|tile| {
                        let log = logs
                            .iter()
                            .find(|(id, _)| *id == tile.recipe)
                            .and_then(|(_, log)| log.as_ref());
                        sound_tile(log, tile)
                    })
                    .collect();
                let styles = tiles
                    .iter()
                    .map(|tile| {
                        let log = logs
                            .iter()
                            .find(|(id, _)| *id == tile.recipe)
                            .and_then(|(_, log)| log.as_ref());
                        style_tile(log, tile)
                    })
                    .collect();
                drop(logs);
                ready.push(Ready {
                    tiles,
                    critics,
                    sounds,
                    styles,
                    colours,
                    finished: (history.rounds > 0).then_some(history.rows),
                    round: history.rounds + 1,
                    recipes,
                    sheet: parsed,
                });
            }
            Err(problem) => problems.push(at(&problem)),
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

/// The number in a master's name, `<recipe>-<number>.png` for a picture and `.flac` or `.wav`
/// for a sound, if `name` is one of `recipe`'s.
pub fn master_number(name: &str, recipe: &str) -> Option<u32> {
    media_of(name)?
        .0
        .strip_prefix(recipe)?
        .strip_prefix('-')?
        .parse()
        .ok()
}

/// The number the next master of `recipe` takes: one past the highest among the files in its
/// class's masters folder and the masters its log names.
fn next_master(dir: &Path, recipe: &str, log: &Log) -> u32 {
    let on_disk = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| master_number(&entry.file_name().to_string_lossy(), recipe));
    let in_log = log
        .events
        .iter()
        .filter_map(|event| event.text("master"))
        .filter_map(|name| master_number(name, recipe));
    on_disk.chain(in_log).max().unwrap_or(0) + 1
}

/// The rejects manifest's text with `lines` added, each `<sha256>  <path under the art folder>`,
/// the form `sha256sum` writes and checks. A line already there isn't added twice.
pub fn manifest_with(old: &str, lines: &[String]) -> String {
    let mut all: Vec<&str> = old.lines().filter(|line| !line.trim().is_empty()).collect();
    for line in lines {
        if !all.contains(&line.as_str()) {
            all.push(line);
        }
    }
    all.iter().map(|line| format!("{line}\n")).collect()
}

/// What finishing a round of a sheet did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    /// The sheet's tally over every round, this one included.
    pub tally: Vec<TallyRow>,
    /// The masters this round's keeps are, in tile order. Empty for a score-only sheet.
    pub masters: Vec<String>,
}

/// Writes a finished round of a sheet. Into each recipe's log goes a `shown` event for every
/// tile and, for every tile the owner marked, the owner's event after it.
///
/// On a sheet that isn't score-only the marks are also carried out:
/// - **A keep** copies the variant's file, byte for byte, to `masters/<class>/<id>-<n>.png`,
///   numbered on from the recipe's highest master, and the `selected` event names it. A variant
///   that already has a master keeps that one: nothing is copied again.
/// - **A reject** adds the file's hash to `rejects.manifest`. The file stays where it is.
/// - **An unmarked tile** is recorded as shown and nothing else.
/// - Each recipe that has masters gets its whole log copied beside them.
///
/// A file that is kept or rejected must still hash to what its `generated` event recorded.
///
/// THIS IS THE ONLY PLACE AN OWNER'S EVENT IS BUILT (`OwnerMark`); a test below holds the rest of
/// the source to that. Everything is read, checked and built before anything is written, so a
/// fault found on the way leaves the folder as it was. Tiles the sheet has already shown are
/// refused: a log only grows, and a second pass would contradict the first.
pub fn finish(art: &Art, ready: &Ready, marks: &[Marked], date: Date) -> Result<Finished, String> {
    let id = ready.sheet.id.as_str();
    if ready.tiles.is_empty() {
        return Err("nothing on this sheet is waiting to be scored".into());
    }
    let before = history(art, &ready.sheet, &ready.recipes)?;
    let seen = |tile: &Tile| {
        before
            .seen
            .iter()
            .any(|(recipe, variant)| *recipe == tile.recipe && *variant == tile.variant)
    };
    if ready.tiles.iter().any(seen) {
        return Err("this sheet is already scored".into());
    }
    let round = before.rounds + 1;

    let mut logs: Vec<(PathBuf, String)> = Vec::new();
    let mut copies: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut rejects: Vec<String> = Vec::new();
    let mut masters: Vec<String> = Vec::new();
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
        let about = ready
            .recipes
            .iter()
            .find(|about| &about.id == recipe)
            .ok_or_else(|| format!("no recipe has the id `{recipe}`"))?;
        let path = if about.code {
            art.master_log(&about.class, recipe)
        } else {
            art.log(recipe)
        };
        let mut text = read_text(&path)?;
        let log = Log::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let master_dir = art.master_dir(&about.class);
        // The subject rules shown above this recipe's tiles, for each mark's record.
        let subjects: Vec<String> = about.subjects.iter().map(|s| s.rule.clone()).collect();
        let mut next = next_master(&master_dir, recipe, &log);
        let mut kept_here = false;
        for (place, tile) in mine {
            let shown = Shown {
                date,
                variant: tile.variant,
                tile: place,
                sheet: id,
                round,
            };
            text = provenance::append(&text, &shown.event());
            let Some(marked) = marks.iter().find(|m| m.tile == place) else {
                continue;
            };
            let mut master: Option<String> = None;
            // A keep of a code render is the choice of its seed, on any sheet.
            let seed = (about.code && marked.mark == Some(Mark::Keep))
                .then(|| {
                    log.events
                        .iter()
                        .find(|e| {
                            e.kind == "generated"
                                && e.integer("variant") == Some(i64::from(tile.variant))
                                && e.text("file") == Some(tile.file.as_str())
                        })
                        .and_then(|e| e.text("seed"))
                        .and_then(|seed| seed.parse::<u64>().ok())
                })
                .flatten();
            if about.code && marked.mark == Some(Mark::Keep) && seed.is_none() {
                return Err(format!(
                    "{}: no render in it is `{}`, so its seed is unknown; nothing was written",
                    path.display(),
                    tile.file
                ));
            }
            if !ready.sheet.score_only && marked.mark.is_some() {
                // What is kept or rejected must still be the file the runner wrote.
                let file = art.variants(recipe).join(&tile.file);
                let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                let hash = hex_digest(&bytes);
                let variant = i64::from(tile.variant);
                let recorded = log
                    .events
                    .iter()
                    .find(|e| {
                        e.kind == "generated"
                            && e.integer("variant") == Some(variant)
                            && e.text("file") == Some(tile.file.as_str())
                    })
                    .and_then(|e| e.text("sha256"));
                if recorded != Some(hash.as_str()) {
                    return Err(format!(
                        "{}: this isn't the file its log says was generated (the log has {}, the file is {hash}); nothing was written",
                        file.display(),
                        recorded.unwrap_or("no record of it")
                    ));
                }
                match marked.mark {
                    Some(Mark::Keep) if about.code => {}
                    Some(Mark::Keep) => {
                        let already = log
                            .events
                            .iter()
                            .filter(|e| {
                                (e.kind == "selected" || e.kind == "picked")
                                    && e.integer("variant") == Some(variant)
                            })
                            .find_map(|e| e.text("master").map(str::to_owned));
                        let name = already.unwrap_or_else(|| {
                            // A master ends as the variant it is a copy of does.
                            let ending = tile.file.rsplit_once('.').map_or("png", |(_, e)| e);
                            let name = format!("{recipe}-{next}.{ending}");
                            next += 1;
                            copies.push((master_dir.join(&name), bytes));
                            name
                        });
                        kept_here = true;
                        masters.push(name.clone());
                        master = Some(name);
                    }
                    Some(Mark::Reject) => {
                        rejects.push(format!("{hash}  variants/{recipe}/{}", tile.file));
                    }
                    None => {}
                }
            }
            let owner = OwnerMark {
                date,
                kind: match marked.mark {
                    Some(Mark::Keep) => OwnerKind::Selected,
                    Some(Mark::Reject) => OwnerKind::Rejected,
                    None => OwnerKind::Note,
                },
                variant: tile.variant,
                sheet: id,
                master: master.as_deref(),
                seed,
                note: (!marked.note.is_empty()).then_some(marked.note.as_str()),
                // A keep of a tile the critics failed is a rescue, and the event says so.
                over: ready.critics.get(place).and_then(Option::as_ref),
                subjects: &subjects,
            };
            text = provenance::append(&text, &owner.event());
        }
        // The copy beside the masters follows the working log whenever the recipe has masters.
        // It must be the start of the working log, or one of the two was changed by hand.
        let beside = art.master_log(&about.class, recipe);
        if about.code {
            logs.push((path, text));
            continue;
        }
        if beside.is_file() {
            let old = read_text(&beside)?;
            if !text.starts_with(&old) {
                return Err(format!(
                    "{} isn't the start of {}: a log only grows, so one of them was changed by hand; nothing was written",
                    beside.display(),
                    path.display()
                ));
            }
        }
        if kept_here || beside.is_file() {
            logs.push((beside, text.clone()));
        }
        logs.push((path, text));
    }
    let manifest = if rejects.is_empty() {
        None
    } else {
        let path = art.rejects();
        let old = if path.is_file() {
            read_text(&path)?
        } else {
            String::new()
        };
        Some((path, manifest_with(&old, &rejects)))
    };

    // Nothing has been written yet. Masters go first, each a new file: if one can't be made, the
    // ones made in this call are taken away again and no log has changed.
    let mut made: Vec<&PathBuf> = Vec::new();
    for (path, bytes) in &copies {
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
            })
            .and_then(|mut file| file.write_all(bytes));
        if let Err(e) = written {
            for path in made {
                let _ = std::fs::remove_file(path);
            }
            return Err(format!("{}: {e}; nothing was written", path.display()));
        }
        made.push(path);
    }
    for (path, text) in logs.iter().chain(&manifest) {
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(Finished {
        tally: history(art, &ready.sheet, &ready.recipes)?.rows,
        masters,
    })
}

/// The builder's pick of variant `variant` of recipe `id` as a master, where the owner handed the
/// choice over (`cargo xtask asset-pick`; `DECISIONS.md`, 2026-11-15, "M15: the builder may pick
/// fills"). Like a keep, it copies the variant's file byte for byte to
/// `masters/<class>/<id>-<n>.<ending>`, numbered on from the recipe's highest master, and copies
/// the log beside the masters; its event is `picked`, the agent's, with `why`. Returns the
/// master's name.
///
/// Refused: a recipe drawn in code (its seed is chosen on a sheet), an empty `why`, a variant the
/// log has no file for or whose file no longer hashes to what was generated, and a variant
/// already kept, picked or rejected. Nothing is written until everything is checked, and the
/// master is written first, as a new file.
pub fn pick(art: &Art, id: &str, variant: u32, why: &str, date: Date) -> Result<String, String> {
    if why.trim().is_empty() {
        return Err("a pick says why it was picked".into());
    }
    let loaded = load(art).map_err(|problems| problems.join("\n"))?;
    let recipe = loaded
        .recipes
        .iter()
        .map(|(_, recipe)| recipe)
        .find(|recipe| recipe.id == id)
        .ok_or_else(|| format!("no recipe has the id `{id}`"))?;
    if recipe.code().is_some() {
        return Err(format!(
            "`{id}` is drawn in code: its seed is chosen on a contact sheet, not picked"
        ));
    }
    let path = art.log(id);
    let text = read_text(&path)?;
    let log = Log::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let number = i64::from(variant);
    if let Some(done) = log.events.iter().find(|e| {
        matches!(e.kind.as_str(), "selected" | "picked" | "rejected")
            && e.integer("variant") == Some(number)
    }) {
        return Err(format!(
            "variant {variant} of `{id}` was already {} ({}); nothing was written",
            if done.kind == "rejected" {
                "rejected"
            } else {
                "made a master"
            },
            done.text("master").unwrap_or("by the owner")
        ));
    }
    let generated = log
        .events
        .iter()
        .find(|e| e.kind == "generated" && e.integer("variant") == Some(number))
        .ok_or_else(|| format!("{} has no generated variant {variant}", path.display()))?;
    let file = generated
        .text("file")
        .ok_or_else(|| format!("{}: variant {variant} names no file", path.display()))?;
    let source = art.variants(id).join(file);
    let bytes = std::fs::read(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let hash = hex_digest(&bytes);
    if generated.text("sha256") != Some(hash.as_str()) {
        return Err(format!(
            "{}: this isn't the file its log says was generated (the log has {}, the file is {hash}); nothing was written",
            source.display(),
            generated.text("sha256").unwrap_or("no hash")
        ));
    }
    let master_dir = art.master_dir(&recipe.class);
    let ending = file.rsplit_once('.').map_or("png", |(_, e)| e);
    let name = format!("{id}-{}.{ending}", next_master(&master_dir, id, &log));
    let picked = provenance::Picked {
        date,
        variant,
        master: &name,
        why: why.trim(),
    };
    let text = provenance::append(&text, &picked.event());
    let beside = art.master_log(&recipe.class, id);
    if beside.is_file() && !text.starts_with(&read_text(&beside)?) {
        return Err(format!(
            "{} isn't the start of {}: a log only grows, so one of them was changed by hand; nothing was written",
            beside.display(),
            path.display()
        ));
    }
    let master = master_dir.join(&name);
    std::fs::create_dir_all(&master_dir)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&master)
        })
        .and_then(|mut out| out.write_all(&bytes))
        .map_err(|e| format!("{}: {e}; nothing was written", master.display()))?;
    for log_path in [&beside, &path] {
        std::fs::write(log_path, &text).map_err(|e| format!("{}: {e}", log_path.display()))?;
    }
    Ok(name)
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
        // A sound's picture is its waveform.
        let sound = is_sound(&path.file_name().unwrap_or_default().to_string_lossy());
        let made = Arc::new(if sound {
            waveform(&sound_of(&bytes)?)?.encode_png()?
        } else {
            shrink(&Image::decode_png(&bytes)?, THUMB)?.encode_png()?
        });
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
                                scored: r.finished.iter().flatten().map(|row| row.shown).sum(),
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
                        let about = |recipe: &str| {
                            r.recipes
                                .iter()
                                .find(|about| about.id == recipe)
                                .map(|about| (about.brief.clone(), about.citations.clone()))
                                .unwrap_or_default()
                        };
                        let mut groups = sheet::groups(&r.tiles, about);
                        let touched = |recipe: &str| {
                            r.recipes
                                .iter()
                                .find(|about| about.id == recipe)
                                .map(|about| about.subjects.clone())
                                .unwrap_or_default()
                        };
                        for group in &mut groups {
                            group.subjects = touched(&group.recipe);
                            group.code = r
                                .recipes
                                .iter()
                                .any(|about| about.id == group.recipe && about.code);
                        }
                        // Every rule a waiting tile's recipe touches, for a blind sheet's page.
                        let mut subjects: Vec<Subject> = Vec::new();
                        for tile in &r.tiles {
                            for subject in touched(&tile.recipe) {
                                if !subjects.iter().any(|seen| seen.rule == subject.rule) {
                                    subjects.push(subject);
                                }
                            }
                        }
                        sheet::page(&sheet::Page {
                            sheet: &r.sheet,
                            tiles: r.tiles.len(),
                            token: &self.token,
                            stamp: &sheet::stamp(&r.sheet, &r.tiles),
                            groups: &groups,
                            subjects: &subjects,
                            critics: &r.critics,
                            sounds: &r.sounds,
                            styles: &r.styles,
                            colours: &r.colours,
                            tally: r.finished.as_deref(),
                        })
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
                // A sound has a picture, its waveform, and no full-size image: it is played.
                let sound = is_sound(&path.file_name().unwrap_or_default().to_string_lossy());
                if sound && *kind == "full" {
                    return respond(stream, "404 Not Found", "text/plain", b"a sound");
                }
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
            ("GET", ["sheet", id, "sound", n]) => {
                // A tile that is a sound, byte for byte, for the page's player.
                let path = n
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| self.tile_file(id, n))
                    .filter(|path| {
                        is_sound(&path.file_name().unwrap_or_default().to_string_lossy())
                    });
                let Some(path) = path else {
                    return respond(stream, "404 Not Found", "text/plain", b"no such sound");
                };
                let kind = if path.extension().is_some_and(|e| e == "wav") {
                    "audio/wav"
                } else {
                    "audio/flac"
                };
                match std::fs::read(&path) {
                    Ok(bytes) => respond(stream, "200 OK", kind, &bytes),
                    Err(e) => respond(
                        stream,
                        "404 Not Found",
                        "text/plain",
                        format!("{}: {e}", path.display()).as_bytes(),
                    ),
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
        if one.tiles.is_empty() {
            let problem = if one.finished.is_some() {
                "this sheet is already scored"
            } else {
                "nothing on this sheet is waiting to be scored"
            };
            return refuse(stream, "409 Conflict", problem);
        }
        let marks = match sheet::read_marks(
            &String::from_utf8_lossy(body),
            &self.token,
            &sheet::stamp(&one.sheet, &one.tiles),
            one.tiles.len(),
        ) {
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
                let path = picture_path(&self.art, id, one.round);
                std::fs::write(&path, &png).map_err(|e| format!("{}: {e}", path.display()))?;
                // A round whose keeps are real also keeps its picture beside the masters.
                let keeps =
                    !one.sheet.score_only && marks.iter().any(|m| m.mark == Some(Mark::Keep));
                if !keeps {
                    return Ok(None);
                }
                let beside = kept_picture_path(&self.art, id, one.round);
                beside
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(&beside, &png))
                    .map_err(|e| format!("{}: {e}", beside.display()))?;
                Ok(Some(beside))
            });
        let beside = match picture {
            Ok(beside) => beside,
            Err(problem) => return refuse(stream, "500 Internal Server Error", &problem),
        };
        let finished = finish(&self.art, one, &marks, today());
        if let (Err(_), Some(beside)) = (&finished, &beside) {
            // Nothing was kept after all, so its picture doesn't stay among the masters.
            let _ = std::fs::remove_file(beside);
        }
        match finished {
            Ok(done) => {
                let masters: Vec<String> = done.masters.iter().map(|m| json::quote(m)).collect();
                let body = format!(
                    "{{\"ok\":true,\"tally\":{},\"masters\":[{}]}}",
                    sheet::tally_json(&done.tally),
                    masters.join(",")
                );
                // The round is over: nothing waits until the recipes gain variants and the
                // server is started again. Places will mean other tiles then, so the
                // thumbnails kept for this round go.
                one.tiles.clear();
                one.critics.clear();
                one.sounds.clear();
                one.styles.clear();
                one.colours.clear();
                one.finished = Some(done.tally);
                one.round += 1;
                if let Ok(mut thumbs) = self.thumbs.lock() {
                    thumbs.retain(|(sheet, _), _| sheet != id);
                }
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
    /// What the critics measured before the server opened, a line per recipe; empty if no
    /// recipe had tiles waiting.
    measured: String,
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
        let mut ready = sheets(art, &loaded).map_err(|problems| problems.join("\n"))?;
        if ready.is_empty() {
            return Err(format!(
                "no sheets: put a `<id>{}` file in {}",
                sheet::FILE_SUFFIX,
                sheets_dir(art).display()
            ));
        }
        // Every recipe with tiles waiting is measured first, so each tile has the critics'
        // verdict under the bible as it is (`DECISIONS.md`, 2026-11-11, "Track G, M15 one model,
        // cut-out edges, and the critics on the sheet"), a code recipe's renders as well as a model
        // recipe's variants. A file that can't be measured stops the server, as a changed file
        // stops a sheet.
        let mut waiting: Vec<&str> = Vec::new();
        for tile in ready.iter().flat_map(|r| &r.tiles) {
            let model = loaded.recipes.iter().any(|(_, r)| r.id == tile.recipe);
            if model && !waiting.contains(&tile.recipe.as_str()) {
                waiting.push(&tile.recipe);
            }
        }
        let mut lines = Vec::new();
        let mut problems = Vec::new();
        for id in &waiting {
            match critic(art, Some(id)) {
                Ok(line) => lines.push(line),
                Err(problem) => problems.push(problem),
            }
        }
        if !problems.is_empty() {
            return Err(problems.join("\n"));
        }
        let measured = lines.join("\n");
        if !waiting.is_empty() {
            ready = sheets(art, &loaded).map_err(|problems| problems.join("\n"))?;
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
            measured,
        })
    }

    /// What the critics measured before the server opened: a line per recipe that had tiles
    /// waiting, or nothing.
    pub fn measured(&self) -> &str {
        &self.measured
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
    if !server.measured().is_empty() {
        eprintln!("{}", server.measured());
    }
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
        art_with(name, MINIMAL, |i, v| [40 * v, 200 * i as u8, 90, 255])
    }

    /// The same folder under another bible, with each variant's colour given by its recipe's
    /// place (0 the bottle, 1 the flask) and its number.
    fn art_with(name: &str, bible: &str, colour: impl Fn(usize, u8) -> [u8; 4]) -> Art {
        let root = std::env::temp_dir().join(format!("xtask-sheet-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let art = Art::new(root);
        put(&art, "bible.toml", bible.as_bytes());
        put(&art, "pipeline.toml", PIPELINE.as_bytes());
        put(&art, "templates/sprite.api.json", WORKFLOW);
        put(&art, "templates/weights.toml", WEIGHTS.as_bytes());
        put(&art, "sheets/test-jars.sheet.toml", SHEET.as_bytes());
        let bible = Bible::parse(bible).unwrap();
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
                add_variant(&art, id, v, colour(i, v));
            }
        }
        art
    }

    /// Adds a variant to a recipe as a run would: its file, and a `generated` event with the
    /// file's hash at the end of the working log.
    fn add_variant(art: &Art, id: &str, v: u8, rgba: [u8; 4]) {
        let png = flat((8, 8), rgba);
        put(art, &format!("variants/{id}/v{v:03}.png"), &png);
        let event = format!(
            "[[event]]\nkind = \"generated\"\nactor = \"tool\"\ndate = \"2026-11-10\"\nvariant = {v}\nfile = \"v{v:03}.png\"\nsha256 = \"{}\"\n",
            hex_digest(&png)
        );
        let log = std::fs::read_to_string(art.log(id)).unwrap();
        std::fs::write(art.log(id), provenance::append(&log, &event)).unwrap();
    }

    const OPEN: &str = "format = 1\nid = \"jars\"\ntitle = \"Jars\"\nrecipes = [\"test-bottle\", \"test-flask\"]\n";

    /// The same folder with one sheet that isn't blind and whose keeps are real: eight tiles,
    /// the bottle's four variants and then the flask's.
    fn open_art(name: &str) -> Art {
        let art = art(name);
        std::fs::remove_file(sheets_dir(&art).join("test-jars.sheet.toml")).unwrap();
        put(&art, "sheets/jars.sheet.toml", OPEN.as_bytes());
        art
    }

    fn only_sheet(art: &Art) -> Ready {
        let mut all = sheets(art, &load(art).unwrap()).unwrap();
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    fn mark(tile: usize, mark: Option<Mark>, note: &str) -> Marked {
        Marked {
            tile,
            mark,
            note: note.to_owned(),
        }
    }

    /// The events a sheet wrote into a recipe's log: every one but the run's own and the
    /// critics'.
    fn sheet_events(art: &Art, recipe: &str) -> Vec<provenance::Event> {
        log_of(art, recipe)
            .events
            .into_iter()
            .filter(|event| event.kind != "generated" && event.kind != "critic")
            .collect()
    }

    /// The minimal bible with pure black forbidden by an approved rule.
    fn strict_bible() -> String {
        let proposed = "no_pure_black = { value = true, status = \"proposed\", check = \"pixel\", ";
        assert!(MINIMAL.contains(proposed));
        MINIMAL.replace(
            proposed,
            "no_pure_black = { value = true, status = \"approved\", check = \"pixel\", decided = \"2026-11-11\", decision = \"A test decision\", ",
        )
    }

    /// The open sheet's folder under the strict bible, with the bottle's variant 1 pure black:
    /// the one tile of the eight that the critics fail.
    fn strict_art(name: &str) -> Art {
        let art = art_with(name, &strict_bible(), |i, v| {
            if (i, v) == (0, 1) {
                [0, 0, 0, 255]
            } else {
                [40 * v, 200 * i as u8, 90, 255]
            }
        });
        std::fs::remove_file(sheets_dir(&art).join("test-jars.sheet.toml")).unwrap();
        put(&art, "sheets/jars.sheet.toml", OPEN.as_bytes());
        art
    }

    fn critic_count(art: &Art, recipe: &str) -> usize {
        log_of(art, recipe)
            .events
            .iter()
            .filter(|event| event.kind == "critic" && event.text("critic") == Some("pixel"))
            .count()
    }

    #[test]
    fn a_sheet_puts_what_the_critics_failed_last_and_says_why() {
        let art = strict_art("critics");
        // Nothing is measured yet: no verdicts, and the tiles in number order.
        let before = only_sheet(&art);
        assert_eq!(before.critics.len(), 8);
        assert!(before.critics.iter().all(Option::is_none));
        assert_eq!(before.tiles[1].variant, 1);

        crate::asset::critic(&art, None).unwrap();
        let ready = only_sheet(&art);
        let order: Vec<(&str, u32)> = ready
            .tiles
            .iter()
            .map(|t| (t.recipe.as_str(), t.variant))
            .collect();
        assert_eq!(
            order,
            [
                ("test-bottle", 0),
                ("test-bottle", 2),
                ("test-bottle", 3),
                ("test-bottle", 1),
                ("test-flask", 0),
                ("test-flask", 1),
                ("test-flask", 2),
                ("test-flask", 3),
            ],
            "the bottle's pure black variant comes after the bottle's others"
        );
        assert_eq!(ready.critics.len(), 8);
        for (place, verdict) in ready.critics.iter().enumerate() {
            let verdict = verdict.as_ref().expect("every tile is measured");
            if place == 3 {
                assert_eq!(verdict.outcome, CriticOutcome::Fail);
                assert_eq!(verdict.failed, ["pixel"]);
                let fails = verdict.fails();
                assert_eq!(fails.len(), 1, "{fails:?}");
                assert!(
                    fails[0].starts_with("fail palette.no_pure_black: "),
                    "{fails:?}"
                );
            } else {
                assert_ne!(verdict.outcome, CriticOutcome::Fail, "tile {place}");
            }
        }
        // A blind sheet over the same variants keeps its own order, whatever the critics said.
        put(
            &art,
            "sheets/jars.sheet.toml",
            OPEN.replace("title", "blind = true\ntitle").as_bytes(),
        );
        let blind = only_sheet(&art);
        assert!(blind.sheet.blind);
        let variants: Vec<(String, Vec<(u32, String)>)> = blind
            .sheet
            .recipes
            .iter()
            .map(|recipe| (recipe.clone(), recipe_variants(&art, recipe)))
            .collect();
        assert_eq!(blind.tiles, sheet::tiles(&blind.sheet, &variants));
    }

    #[test]
    fn the_server_measures_what_the_critics_have_not_before_it_opens() {
        let art = strict_art("measure");
        assert_eq!(
            (
                critic_count(&art, "test-bottle"),
                critic_count(&art, "test-flask")
            ),
            (0, 0)
        );
        let server = Server::bind(&art, &options()).unwrap();
        assert_eq!(
            (
                critic_count(&art, "test-bottle"),
                critic_count(&art, "test-flask")
            ),
            (4, 4)
        );
        assert!(
            server.measured().contains(
                "`test-bottle`: 4 measured (0 pass, 3 report, 1 fail), 0 already measured"
            ),
            "{}",
            server.measured()
        );
        let (url, token) = (server.url(), server.token());
        let running = std::thread::spawn(move || server.run());
        let client = Client::new(url.trim_end_matches('/')).unwrap();
        // The page has each tile's verdict, the failed one in the bottle's last place.
        let text = client.get("/sheet/jars/").unwrap().text();
        let critics = text
            .split("const critics = ")
            .nth(1)
            .and_then(|rest| rest.split(";\n").next())
            .unwrap();
        let critics = json::parse(critics).unwrap();
        let outcomes: Vec<&str> = critics
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.get("outcome").and_then(Json::as_str).unwrap())
            .collect();
        assert_eq!(outcomes.len(), 8);
        assert_eq!(outcomes[3], "fail");
        assert_eq!(outcomes.iter().filter(|o| **o == "fail").count(), 1);
        let stop = format!(r#"{{"token": "{token}"}}"#);
        client
            .post("/stop", "application/json", stop.as_bytes())
            .unwrap();
        running.join().unwrap();

        // Started again, it has nothing left to measure.
        let again = Server::bind(&art, &options()).unwrap();
        assert_eq!(
            (
                critic_count(&art, "test-bottle"),
                critic_count(&art, "test-flask")
            ),
            (4, 4)
        );
        assert!(
            again
                .measured()
                .contains("`test-bottle`: 0 measured, 4 already measured"),
            "{}",
            again.measured()
        );
    }

    #[test]
    fn a_sheet_with_nothing_waiting_measures_nothing() {
        let art = strict_art("measure-none");
        let ready = only_sheet(&art);
        finish(&art, &ready, &[], Date::parse("2026-11-11").unwrap()).unwrap();
        let server = Server::bind(&art, &options()).unwrap();
        assert_eq!(
            (
                critic_count(&art, "test-bottle"),
                critic_count(&art, "test-flask")
            ),
            (0, 0)
        );
        assert_eq!(server.measured(), "");
    }

    #[test]
    fn keeping_a_tile_the_critics_failed_is_a_rescue_the_log_records() {
        let art = strict_art("rescue");
        crate::asset::critic(&art, None).unwrap();
        let ready = only_sheet(&art);
        assert_eq!(
            (ready.tiles[3].recipe.as_str(), ready.tiles[3].variant),
            ("test-bottle", 1)
        );
        // The owner keeps a bottle that passed and the one the critics failed.
        let done = finish(
            &art,
            &ready,
            &[
                mark(0, Some(Mark::Keep), ""),
                mark(3, Some(Mark::Keep), "the dark one is right"),
            ],
            Date::parse("2026-11-11").unwrap(),
        )
        .unwrap();
        assert_eq!(done.masters, ["test-bottle-1.png", "test-bottle-2.png"]);
        let log = log_of(&art, "test-bottle");
        let kept: Vec<&provenance::Event> =
            log.events.iter().filter(|e| e.kind == "selected").collect();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].integer("variant"), Some(0));
        assert_eq!(
            kept[0].texts("over_critics"),
            None,
            "it passed: nothing was overridden"
        );
        assert_eq!(kept[0].texts("overrode"), None);
        assert_eq!(kept[1].integer("variant"), Some(1));
        assert_eq!(kept[1].text("master"), Some("test-bottle-2.png"));
        assert_eq!(kept[1].texts("over_critics"), Some(vec!["pixel"]));
        let overrode = kept[1].texts("overrode").unwrap();
        assert_eq!(overrode.len(), 1, "{overrode:?}");
        assert!(
            overrode[0].starts_with("fail palette.no_pure_black: "),
            "{overrode:?}"
        );
        // The rescued file is a master like any other: the masters check passes it.
        let loaded = load(&art).unwrap();
        assert_eq!(loaded.keepers.len(), 2);
        assert!(art.master_dir("prop").join("test-bottle-2.png").is_file());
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
    fn a_pick_makes_a_master_the_masters_check_takes_and_says_it_was_the_builders() {
        let art = open_art("pick");
        let date = Date::parse("2026-11-15").unwrap();
        let name = pick(&art, "test-bottle", 2, "the darkest knee", date).unwrap();
        assert_eq!(name, "test-bottle-1.png");
        let log = log_of(&art, "test-bottle");
        let picked = log.events.iter().find(|e| e.kind == "picked").unwrap();
        assert_eq!(picked.actor, provenance::Actor::Agent);
        assert_eq!(picked.integer("variant"), Some(2));
        assert_eq!(picked.text("why"), Some("the darkest knee"));
        assert_eq!(
            std::fs::read(art.master_dir("prop").join(&name)).unwrap(),
            std::fs::read(art.variants("test-bottle").join("v002.png")).unwrap()
        );
        assert_eq!(
            std::fs::read_to_string(art.master_log("prop", "test-bottle")).unwrap(),
            std::fs::read_to_string(art.log("test-bottle")).unwrap()
        );
        // The masters check takes it as a master.
        assert_eq!(load(&art).unwrap().keepers.len(), 1);
        // The same variant again, or a pick that says nothing, is refused.
        assert!(pick(&art, "test-bottle", 2, "again", date).is_err());
        assert!(pick(&art, "test-bottle", 3, "  ", date).is_err());
        assert!(pick(&art, "test-bottle", 9, "none such", date).is_err());
        // A later keep of the owner's of the same variant names the same master.
        let ready = only_sheet(&art);
        let tile = ready
            .tiles
            .iter()
            .position(|t| t.recipe == "test-bottle" && t.variant == 2)
            .unwrap();
        let done = finish(&art, &ready, &[mark(tile, Some(Mark::Keep), "")], date).unwrap();
        assert_eq!(done.masters, [name]);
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
        assert_eq!(ready[0].round, 1);
        assert_eq!(ready[0].recipes.len(), 2);
        assert_eq!(ready[0].recipes[0].class, "prop");
        assert_eq!(
            picture_path(&art, "test-jars", 1),
            art.root.join("variants").join("test-jars.sheet.png")
        );
        assert_eq!(
            picture_path(&art, "test-jars", 2),
            art.root.join("variants").join("test-jars.sheet-2.png")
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
        let done = finish(&art, &ready, &marks, date).unwrap();
        assert_eq!(done.masters, [] as [String; 0], "a score makes no master");
        let rows = done.tally;
        assert_eq!(rows.iter().map(|r| r.shown).sum::<usize>(), 6);
        assert_eq!(rows.iter().map(|r| r.kept).sum::<usize>(), 1);
        assert_eq!(rows.iter().map(|r| r.rejected).sum::<usize>(), 1);

        // Each log grew, keeping what it had, and every tile is recorded as shown in its place.
        let after = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        assert!(after.starts_with(&before) && after.len() > before.len());
        let mut shown = Vec::new();
        let mut owners = Vec::new();
        for recipe in ["test-bottle", "test-flask"] {
            for event in &sheet_events(&art, recipe) {
                assert_eq!(event.text("sheet"), Some("test-jars"));
                assert_eq!(event.integer("round"), None, "round 1 isn't written");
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
        assert!(
            !art.rejects().exists(),
            "and a score's reject is listed nowhere"
        );

        // The logs now say the sheet is scored, with the same tally, and it can't be done twice.
        let again = sheets(&art, &load(&art).unwrap()).unwrap().remove(0);
        assert_eq!(again.finished, Some(rows));
        // Each recipe's fourth variant, past the three a round shows, waits for round 2.
        let waiting: Vec<u32> = again.tiles.iter().map(|t| t.variant).collect();
        assert_eq!(waiting, [3, 3]);
        assert_eq!(again.round, 2);
        assert_eq!(
            finish(&art, &ready, &marks, date).unwrap_err(),
            "this sheet is already scored"
        );
        finish(&art, &again, &[], date).unwrap();
        let last = sheets(&art, &load(&art).unwrap()).unwrap().remove(0);
        assert!(last.tiles.is_empty(), "nothing waits");
        assert_eq!(
            finish(&art, &last, &[], date).unwrap_err(),
            "nothing on this sheet is waiting to be scored"
        );
    }

    #[test]
    fn a_masters_name_carries_its_recipe_and_number() {
        assert_eq!(master_number("bottle-1.png", "bottle"), Some(1));
        assert_eq!(master_number("bottle-12.png", "bottle"), Some(12));
        assert_eq!(master_number("bottle.png", "bottle"), None);
        assert_eq!(master_number("bottle-1.prov.toml", "bottle"), None);
        // Another recipe whose id starts the same way isn't this one's.
        assert_eq!(master_number("bottle-green-1.png", "bottle"), None);
        assert_eq!(master_number("bottle-green-1.png", "bottle-green"), Some(1));
        assert_eq!(master_number("flask-1.png", "bottle"), None);
    }

    #[test]
    fn the_rejects_manifest_gains_each_line_once() {
        let a = format!("{}  variants/bottle/v001.png", "a".repeat(64));
        let b = format!("{}  variants/bottle/v002.png", "b".repeat(64));
        let first = manifest_with("", std::slice::from_ref(&a));
        assert_eq!(first, format!("{a}\n"));
        let second = manifest_with(&first, &[a.clone(), b.clone()]);
        assert_eq!(
            second,
            format!("{a}\n{b}\n"),
            "the line already there isn't repeated"
        );
        // A manifest checked out with Windows line endings reads the same.
        assert_eq!(
            manifest_with(&format!("{a}\r\n"), std::slice::from_ref(&b)),
            second
        );
    }

    #[test]
    fn keeps_become_numbered_masters_and_rejects_are_listed() {
        let art = open_art("keeps");
        let ready = only_sheet(&art);
        let order: Vec<(&str, u32)> = ready
            .tiles
            .iter()
            .map(|t| (t.recipe.as_str(), t.variant))
            .collect();
        assert_eq!(order[0], ("test-bottle", 0));
        assert_eq!(order[5], ("test-flask", 1));
        assert_eq!(order.len(), 8);
        let variant =
            |recipe: &str, file: &str| std::fs::read(art.variants(recipe).join(file)).unwrap();

        // Two bottles kept and one rejected, one flask kept, one tile with only a note, and
        // tiles 3, 6 and 7 left alone.
        let marks = [
            mark(0, Some(Mark::Keep), ""),
            mark(1, Some(Mark::Reject), "muddy"),
            mark(2, Some(Mark::Keep), "best lid"),
            mark(4, None, "maybe"),
            mark(5, Some(Mark::Keep), ""),
        ];
        let date = Date::parse("2026-11-11").unwrap();
        let done = finish(&art, &ready, &marks, date).unwrap();
        assert_eq!(
            done.masters,
            ["test-bottle-1.png", "test-bottle-2.png", "test-flask-1.png"]
        );

        // Each master is its variant's file, byte for byte, in its class's folder.
        let master = |name: &str| std::fs::read(art.master_dir("prop").join(name)).unwrap();
        assert_eq!(
            master("test-bottle-1.png"),
            variant("test-bottle", "v000.png")
        );
        assert_eq!(
            master("test-bottle-2.png"),
            variant("test-bottle", "v002.png")
        );
        assert_eq!(
            master("test-flask-1.png"),
            variant("test-flask", "v001.png")
        );
        // Nothing was moved or deleted: every variant still waits where it was made.
        for recipe in ["test-bottle", "test-flask"] {
            for v in 0..4 {
                assert!(art.variants(recipe).join(format!("v{v:03}.png")).is_file());
            }
        }

        // The owner's events say which master each keep became; nothing else names one.
        let bottle = sheet_events(&art, "test-bottle");
        let owners: Vec<(&str, i64, Option<&str>, Option<&str>)> = bottle
            .iter()
            .filter(|e| e.actor == provenance::Actor::Owner)
            .map(|e| {
                (
                    e.kind.as_str(),
                    e.integer("variant").unwrap(),
                    e.text("master"),
                    e.text("note"),
                )
            })
            .collect();
        assert_eq!(
            owners,
            [
                ("selected", 0, Some("test-bottle-1.png"), None),
                ("rejected", 1, None, Some("muddy")),
                ("selected", 2, Some("test-bottle-2.png"), Some("best lid")),
            ]
        );
        assert_eq!(bottle.iter().filter(|e| e.kind == "shown").count(), 4);
        let flask = sheet_events(&art, "test-flask");
        let flask_owners: Vec<(&str, i64, Option<&str>)> = flask
            .iter()
            .filter(|e| e.actor == provenance::Actor::Owner)
            .map(|e| {
                (
                    e.kind.as_str(),
                    e.integer("variant").unwrap(),
                    e.text("master"),
                )
            })
            .collect();
        assert_eq!(
            flask_owners,
            [("note", 0, None), ("selected", 1, Some("test-flask-1.png"))]
        );

        // The reject is listed by its hash; the file left unmarked and the one only noted aren't.
        assert_eq!(
            std::fs::read_to_string(art.rejects()).unwrap(),
            format!(
                "{}  variants/test-bottle/v001.png\n",
                hex_digest(&variant("test-bottle", "v001.png"))
            )
        );

        // Each recipe's whole log is copied beside its masters.
        for recipe in ["test-bottle", "test-flask"] {
            assert_eq!(
                std::fs::read_to_string(art.master_log("prop", recipe)).unwrap(),
                std::fs::read_to_string(art.log(recipe)).unwrap()
            );
        }
        let kept: usize = done.tally.iter().map(|r| r.kept).sum();
        let rejected: usize = done.tally.iter().map(|r| r.rejected).sum();
        assert_eq!((kept, rejected), (3, 1));

        // What the sheet made passes the folder's own check of its masters: all three are kept
        // assets, so a recipe may name one as its reference.
        let mut keepers = load(&art).unwrap().keepers;
        keepers.sort();
        let mut expected = [
            hex_digest(&variant("test-bottle", "v000.png")),
            hex_digest(&variant("test-bottle", "v002.png")),
            hex_digest(&variant("test-flask", "v001.png")),
        ];
        expected.sort();
        assert_eq!(keepers, expected);

        // The sheet is finished: nothing waits, and the same marks can't be written twice.
        let after = only_sheet(&art);
        assert!(after.tiles.is_empty());
        assert_eq!(
            finish(&art, &ready, &marks, date).unwrap_err(),
            "this sheet is already scored"
        );
    }

    #[test]
    fn a_finished_sheet_shows_only_the_variants_made_since() {
        let art = open_art("rounds");
        let date = Date::parse("2026-11-11").unwrap();
        let first = only_sheet(&art);
        finish(&art, &first, &[mark(0, Some(Mark::Keep), "")], date).unwrap();

        // The bottle is run again and gains a variant.
        add_variant(&art, "test-bottle", 4, [7, 7, 7, 255]);
        let second = only_sheet(&art);
        let waiting: Vec<(&str, u32)> = second
            .tiles
            .iter()
            .map(|t| (t.recipe.as_str(), t.variant))
            .collect();
        assert_eq!(
            waiting,
            [("test-bottle", 4)],
            "only what the sheet hasn't shown"
        );
        assert_eq!(second.round, 2);
        let before = second.finished.clone().unwrap();
        assert_eq!(before.iter().map(|r| r.shown).sum::<usize>(), 8);

        // Keeping it numbers the master on from the first round's, and says which round.
        let done = finish(&art, &second, &[mark(0, Some(Mark::Keep), "")], date).unwrap();
        assert_eq!(done.masters, ["test-bottle-2.png"]);
        assert_eq!(
            std::fs::read(art.master_dir("prop").join("test-bottle-2.png")).unwrap(),
            std::fs::read(art.variants("test-bottle").join("v004.png")).unwrap()
        );
        let events = sheet_events(&art, "test-bottle");
        let last_shown = events.iter().rev().find(|e| e.kind == "shown").unwrap();
        assert_eq!(last_shown.integer("variant"), Some(4));
        assert_eq!(last_shown.integer("round"), Some(2));
        assert_eq!(
            last_shown.integer("tile"),
            Some(0),
            "its place in its own round"
        );
        assert_eq!(done.tally.iter().map(|r| r.shown).sum::<usize>(), 9);
        assert_eq!(done.tally.iter().map(|r| r.kept).sum::<usize>(), 2);
        // The copy beside the masters followed the working log, the run's event included.
        assert_eq!(
            std::fs::read_to_string(art.master_log("prop", "test-bottle")).unwrap(),
            std::fs::read_to_string(art.log("test-bottle")).unwrap()
        );
        let third = only_sheet(&art);
        assert!(third.tiles.is_empty());
        assert_eq!(third.round, 3);
    }

    #[test]
    fn a_variant_kept_on_one_sheet_keeps_its_master_on_another() {
        let art = open_art("twice");
        let date = Date::parse("2026-11-11").unwrap();
        finish(
            &art,
            &only_sheet(&art),
            &[mark(0, Some(Mark::Keep), "")],
            date,
        )
        .unwrap();
        // A second sheet over the bottle alone hasn't shown anything yet.
        put(
            &art,
            "sheets/bottles.sheet.toml",
            b"format = 1\nid = \"bottles\"\ntitle = \"Bottles\"\nrecipes = [\"test-bottle\"]\n",
        );
        let all = sheets(&art, &load(&art).unwrap()).unwrap();
        let bottles = all.iter().find(|r| r.sheet.id == "bottles").unwrap();
        assert_eq!(bottles.tiles.len(), 4);
        assert_eq!(bottles.round, 1);
        let done = finish(
            &art,
            bottles,
            &[mark(0, Some(Mark::Keep), ""), mark(1, Some(Mark::Keep), "")],
            date,
        )
        .unwrap();
        assert_eq!(
            done.masters,
            ["test-bottle-1.png", "test-bottle-2.png"],
            "variant 0 already is master 1; variant 1 becomes master 2"
        );
        let names: Vec<String> = std::fs::read_dir(art.master_dir("prop"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".png"))
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
    }

    #[test]
    fn a_file_that_changed_since_its_run_stops_the_whole_sheet() {
        let art = open_art("changed");
        let ready = only_sheet(&art);
        let logs_before: Vec<String> = ["test-bottle", "test-flask"]
            .iter()
            .map(|r| std::fs::read_to_string(art.log(r)).unwrap())
            .collect();
        // Someone paints over variant 1 after it was generated.
        put(
            &art,
            "variants/test-bottle/v001.png",
            &flat((8, 8), [1, 2, 3, 255]),
        );
        let marks = [
            mark(0, Some(Mark::Keep), ""),
            mark(1, Some(Mark::Reject), ""),
            mark(5, Some(Mark::Keep), ""),
        ];
        let error = finish(&art, &ready, &marks, Date::parse("2026-11-11").unwrap()).unwrap_err();
        assert!(
            error.contains("v001.png: this isn't the file its log says was generated")
                && error.ends_with("nothing was written"),
            "{error}"
        );
        // Nothing at all was written: no master, no manifest, and both logs as they were.
        assert!(!art.masters().exists());
        assert!(!art.rejects().exists());
        let logs_after: Vec<String> = ["test-bottle", "test-flask"]
            .iter()
            .map(|r| std::fs::read_to_string(art.log(r)).unwrap())
            .collect();
        assert_eq!(logs_after, logs_before);
        // A variant the log never recorded can't be kept either.
        put(
            &art,
            "variants/test-flask/v009.png",
            &flat((8, 8), [9, 9, 9, 255]),
        );
        let with_stray = only_sheet(&art);
        let place = with_stray
            .tiles
            .iter()
            .position(|t| t.recipe == "test-flask" && t.variant == 9)
            .unwrap();
        let error = finish(
            &art,
            &with_stray,
            &[mark(place, Some(Mark::Keep), "")],
            Date::parse("2026-11-11").unwrap(),
        )
        .unwrap_err();
        assert!(error.contains("the log has no record of it"), "{error}");
        assert!(!art.masters().exists());
    }

    #[test]
    fn a_log_beside_the_masters_that_was_edited_stops_the_sheet() {
        let art = open_art("edited");
        let date = Date::parse("2026-11-11").unwrap();
        finish(
            &art,
            &only_sheet(&art),
            &[mark(0, Some(Mark::Keep), "")],
            date,
        )
        .unwrap();
        // The copy beside the masters is changed by hand, then the bottle gains a variant.
        let beside = art.master_log("prop", "test-bottle");
        let edited = std::fs::read_to_string(&beside)
            .unwrap()
            .replace("date = \"2026-11-11\"", "date = \"2026-11-12\"");
        assert_ne!(edited, std::fs::read_to_string(&beside).unwrap());
        std::fs::write(&beside, &edited).unwrap();
        add_variant(&art, "test-bottle", 4, [7, 7, 7, 255]);
        let working = std::fs::read_to_string(art.log("test-bottle")).unwrap();

        let error = finish(
            &art,
            &only_sheet(&art),
            &[mark(0, Some(Mark::Keep), "")],
            date,
        )
        .unwrap_err();
        assert!(
            error.contains("isn't the start of") && error.ends_with("nothing was written"),
            "{error}"
        );
        assert_eq!(
            std::fs::read_to_string(art.log("test-bottle")).unwrap(),
            working
        );
        assert_eq!(std::fs::read_to_string(&beside).unwrap(), edited);
        assert!(!art.master_dir("prop").join("test-bottle-2.png").exists());
    }

    #[test]
    fn the_server_names_an_open_sheets_recipes_and_says_which_masters_it_made() {
        let art = open_art("serve-open");
        let server = Server::bind(&art, &options()).unwrap();
        let (url, token) = (server.url(), server.token());
        let ready = only_sheet(&art);
        let stamp = sheet::stamp(&ready.sheet, &ready.tiles);
        let running = std::thread::spawn(move || server.run());
        let client = Client::new(url.trim_end_matches('/')).unwrap();

        // An open sheet's page says what each recipe is for, above its tiles.
        let text = client.get("/sheet/jars/").unwrap().text();
        assert!(text.contains("const scoreOnly = false;"));
        assert!(text.contains(&format!("const stamp = \"{stamp}\";")));
        assert!(
            text.contains("{\"recipe\":\"test-bottle\",\"brief\":"),
            "the bottle's group"
        );
        assert!(
            text.contains("\"first\":4,\"count\":4}"),
            "the flask's four tiles follow the bottle's"
        );

        let body = format!(
            r#"{{"token": "{token}", "stamp": "{stamp}", "marks": [{{"tile": 0, "mark": "keep"}}, {{"tile": 4, "mark": "reject"}}]}}"#
        );
        let done = client
            .post("/sheet/jars/finish", "application/json", body.as_bytes())
            .unwrap();
        assert_eq!(done.status, 200, "{}", done.text());
        let answer = json::parse(&done.text()).unwrap();
        let masters: Vec<&str> = answer
            .get("masters")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .filter_map(Json::as_str)
            .collect();
        assert_eq!(masters, ["test-bottle-1.png"]);
        assert!(art.master_dir("prop").join("test-bottle-1.png").is_file());
        assert!(
            std::fs::read_to_string(art.rejects())
                .unwrap()
                .ends_with("  variants/test-flask/v000.png\n")
        );
        assert!(picture_path(&art, "jars", 1).is_file());
        assert!(
            client
                .get("/")
                .unwrap()
                .text()
                .contains("8 tiles</span><span class=\"done\">scored")
        );

        let stop = format!(r#"{{"token": "{token}"}}"#);
        client
            .post("/stop", "application/json", stop.as_bytes())
            .unwrap();
        running.join().unwrap();
    }

    #[test]
    fn the_server_serves_a_blind_sheet_and_takes_its_marks_once() {
        let art = art("serve");
        let server = Server::bind(&art, &options()).unwrap();
        let (url, token) = (server.url(), server.token());
        let ready = sheets(&art, &load(&art).unwrap()).unwrap().remove(0);
        let stamp = sheet::stamp(&ready.sheet, &ready.tiles);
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
        assert!(sheet_events(&art, "test-bottle").is_empty());
        assert!(sheet_events(&art, "test-flask").is_empty());

        // So are marks made on some other set of tiles.
        let moved = post(&format!(
            r#"{{"token": "{token}", "stamp": "0000000000000000", "marks": [{{"tile": 0, "mark": "keep"}}]}}"#
        ));
        assert_eq!(moved.status, 400);
        assert!(
            moved.text().contains("tiles have changed"),
            "{}",
            moved.text()
        );
        assert!(sheet_events(&art, "test-bottle").is_empty());

        // With it, they are written, the tally comes back, and the picture is kept.
        let body = format!(
            r#"{{"token": "{token}", "stamp": "{stamp}", "marks": [{{"tile": 0, "mark": "keep", "note": "good"}}, {{"tile": 5, "mark": "reject"}}]}}"#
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
            sheet_events(&art, "test-bottle").len() + sheet_events(&art, "test-flask").len();
        assert_eq!(events, 8, "six shown, two of the owner's");
        assert_eq!(
            answer
                .get("masters")
                .and_then(Json::as_array)
                .map(<[Json]>::len),
            Some(0)
        );
        let picture =
            Image::decode_png(&std::fs::read(picture_path(&art, "test-jars", 1)).unwrap()).unwrap();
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

    /// Runs the server over `art`, does `first`, posts `marks` (a JSON list) for the sheet `id`,
    /// stops the server, and gives the reply's status.
    fn score_after(art: &Art, id: &str, marks: &str, first: impl FnOnce()) -> u16 {
        let server = Server::bind(art, &options()).unwrap();
        let (url, token) = (server.url(), server.token());
        let ready = sheets(art, &load(art).unwrap())
            .unwrap()
            .into_iter()
            .find(|r| r.sheet.id == id)
            .unwrap();
        let stamp = sheet::stamp(&ready.sheet, &ready.tiles);
        let running = std::thread::spawn(move || server.run());
        let client = Client::new(url.trim_end_matches('/')).unwrap();
        first();
        let body = format!(r#"{{"token": "{token}", "stamp": "{stamp}", "marks": {marks}}}"#);
        let done = client
            .post(
                &format!("/sheet/{id}/finish"),
                "application/json",
                body.as_bytes(),
            )
            .unwrap();
        let stop = format!(r#"{{"token": "{token}"}}"#);
        client
            .post("/stop", "application/json", stop.as_bytes())
            .unwrap();
        running.join().unwrap();
        done.status
    }

    fn score(art: &Art, id: &str, marks: &str) -> u16 {
        score_after(art, id, marks, || {})
    }

    #[test]
    fn a_sheet_that_made_masters_keeps_its_picture_beside_them() {
        // `DECISIONS.md`, 2026-11-11, "Track G, M15 open points".
        let art = open_art("picture-kept");
        let marks = r#"[{"tile": 0, "mark": "keep"}, {"tile": 4, "mark": "reject"}]"#;
        assert_eq!(score(&art, "jars", marks), 200);
        let kept = kept_picture_path(&art, "jars", 1);
        assert_eq!(kept, art.masters().join("jars.sheet.png"));
        assert_eq!(
            std::fs::read(&kept).unwrap(),
            std::fs::read(picture_path(&art, "jars", 1)).unwrap(),
            "the same picture as the one in the variants folder"
        );
        // It is not a master, and the masters check lets it be.
        assert_eq!(load(&art).unwrap().keepers.len(), 1);

        // A later round's picture sits beside it under the round's number.
        add_variant(&art, "test-bottle", 4, [9, 9, 90, 255]);
        assert_eq!(score(&art, "jars", r#"[{"tile": 0, "mark": "keep"}]"#), 200);
        assert_eq!(
            kept_picture_path(&art, "jars", 2),
            art.masters().join("jars.sheet-2.png")
        );
        assert!(kept_picture_path(&art, "jars", 2).is_file());
        assert_eq!(load(&art).unwrap().keepers.len(), 2);
    }

    #[test]
    fn a_round_with_no_keep_and_a_score_only_sheet_put_no_picture_among_the_masters() {
        let open = open_art("picture-none");
        assert_eq!(
            score(&open, "jars", r#"[{"tile": 4, "mark": "reject"}]"#),
            200
        );
        assert!(picture_path(&open, "jars", 1).is_file());
        assert!(!kept_picture_path(&open, "jars", 1).exists());

        let score_only = art("picture-score-only");
        assert_eq!(
            score(&score_only, "test-jars", r#"[{"tile": 0, "mark": "keep"}]"#),
            200
        );
        assert!(picture_path(&score_only, "test-jars", 1).is_file());
        assert!(!kept_picture_path(&score_only, "test-jars", 1).exists());
    }

    #[test]
    fn a_round_that_cannot_be_written_leaves_no_picture_among_the_masters() {
        let art = open_art("picture-undone");
        // The bottle's first variant changes after the page was served: its keep is refused.
        let status = score_after(&art, "jars", r#"[{"tile": 0, "mark": "keep"}]"#, || {
            put(
                &art,
                "variants/test-bottle/v000.png",
                &flat((8, 8), [1, 2, 3, 255]),
            );
        });
        assert_eq!(status, 409);
        assert!(!kept_picture_path(&art, "jars", 1).exists());
        assert!(
            !art.masters()
                .join("prop")
                .join("test-bottle-1.png")
                .exists()
        );
    }

    /// The open sheet's folder under a bible with a subjects rule that covers the class `prop`,
    /// which both recipes are.
    fn subject_art(name: &str) -> Art {
        let bible = format!(
            "{MINIMAL}\n[[subjects.rule]]\nid = \"props\"\napplies_to = [\"brief\"]\nclasses = [\"prop\"]\nsource = \"A test source\"\nrationale = \"Props are looked at.\"\nstatus = \"proposed\"\n"
        );
        let art = art_with(name, &bible, |i, v| [40 * v, 200 * i as u8, 90, 255]);
        std::fs::remove_file(sheets_dir(&art).join("test-jars.sheet.toml")).unwrap();
        put(&art, "sheets/jars.sheet.toml", OPEN.as_bytes());
        art
    }

    #[test]
    fn a_recipe_under_a_subject_rule_shows_its_sources_and_a_mark_records_them() {
        // `DECISIONS.md`, 2026-11-10, Q33, and 2026-11-11, "Track G, M15 sensitive subjects on
        // the contact sheet".
        let art = subject_art("subjects");
        let ready = only_sheet(&art);
        let bottle = &ready.recipes[0];
        assert_eq!(bottle.subjects.len(), 1);
        assert_eq!(bottle.subjects[0].rule, "subjects.props");
        assert_eq!(bottle.subjects[0].why, "its class is `prop`");
        assert_eq!(bottle.subjects[0].source, "A test source");

        // The page carries the rule and its source above the recipe's tiles.
        let server = Server::bind(&art, &options()).unwrap();
        let (url, token) = (server.url(), server.token());
        let running = std::thread::spawn(move || server.run());
        let client = Client::new(url.trim_end_matches('/')).unwrap();
        let text = client.get("/sheet/jars/").unwrap().text();
        assert!(
            text.contains(
                "\"subjects\":[{\"rule\":\"subjects.props\",\"source\":\"A test source\",\"rationale\":\"Props are looked at.\",\"why\":\"its class is `prop`\"}]"
            ),
            "{text}"
        );
        let stop = format!(r#"{{"token": "{token}"}}"#);
        client
            .post("/stop", "application/json", stop.as_bytes())
            .unwrap();
        running.join().unwrap();

        // A keep and a reject each record the rules that were shown; a tile left alone has
        // only its `shown` event.
        let ready = only_sheet(&art);
        finish(
            &art,
            &ready,
            &[
                mark(0, Some(Mark::Keep), ""),
                mark(1, Some(Mark::Reject), ""),
            ],
            Date::parse("2026-11-11").unwrap(),
        )
        .unwrap();
        let events = sheet_events(&art, "test-bottle");
        let marks: Vec<(&str, Option<Vec<&str>>)> = events
            .iter()
            .filter(|e| e.kind != "shown")
            .map(|e| (e.kind.as_str(), e.texts("subjects")))
            .collect();
        assert_eq!(
            marks,
            [
                ("selected", Some(vec!["subjects.props"])),
                ("rejected", Some(vec!["subjects.props"])),
            ]
        );
        assert!(
            events
                .iter()
                .filter(|e| e.kind == "shown")
                .all(|e| e.texts("subjects").is_none())
        );
        // The asset check says which recipes are under which rule. It is a note, not a problem.
        let said = crate::asset::Command::Check {
            art: art.root.clone(),
            exemplars: None,
        }
        .execute(&art.root, None)
        .unwrap();
        assert!(said.contains("no problems"), "{said}");
        assert!(
            said.contains("Note: `test-bottle` falls under `subjects.props` (its class is `prop`): its tiles are to be reviewed against: A test source"),
            "{said}"
        );
    }

    #[test]
    fn a_recipe_under_no_subject_rule_records_none() {
        let art = open_art("subjects-none");
        let ready = only_sheet(&art);
        assert!(ready.recipes.iter().all(|about| about.subjects.is_empty()));
        finish(
            &art,
            &ready,
            &[mark(0, Some(Mark::Keep), "")],
            Date::parse("2026-11-11").unwrap(),
        )
        .unwrap();
        assert!(
            sheet_events(&art, "test-bottle")
                .iter()
                .all(|e| e.texts("subjects").is_none())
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

    #[test]
    fn the_server_does_not_start_over_a_file_put_among_the_masters_by_hand() {
        let art = art("by-hand");
        put(
            &art,
            "masters/prop/test-bottle-1.png",
            &flat((2, 2), [9, 9, 9, 255]),
        );
        let Err(error) = Server::bind(&art, &options()) else {
            panic!("bound");
        };
        assert!(
            error.contains(
                "test-bottle-1.png: there is no test-bottle.prov.toml beside it; only a keep on the contact sheet makes a master"
            ),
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

    // -----------------------------------------------------------------------------------------
    // Sounds on a sheet (`DECISIONS.md`, 2026-11-11, "Track G, M15 sound on the contact sheet")
    // -----------------------------------------------------------------------------------------

    const CHIME: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-chime.recipe.toml");
    const SOUND_WORKFLOW: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/recipes/templates/sound.api.json");
    /// Half a second of two channels at 22.05 kHz, as the dev box's ComfyUI saved it.
    const TONES_FLAC: &[u8] =
        include_bytes!("../../engine/audio-decode/tests/fixtures/audio/tones.flac");
    const TONES_WAV: &[u8] =
        include_bytes!("../../engine/audio-decode/tests/fixtures/audio/tones.wav");
    const BELLS: &str = "format = 1\nid = \"bells\"\ntitle = \"Bells\"\nrecipes = [\"test-chime\", \"test-bottle\"]\n";

    /// A `generated` event as a run writes it for a sound saved as variant `v`.
    fn sound_event(v: u32, bytes: &[u8]) -> String {
        let info = crate::asset::sound_info(bytes).unwrap();
        provenance::GeneratedSound {
            date: Date::parse("2026-11-10").unwrap(),
            variant: v,
            file: &format!("v{v:03}.{}", info.format),
            sha256: &hex_digest(bytes),
            seed: 11,
            gpu_seconds: 1.0,
            runner: "a test",
            workflow_sha256: &hex_digest(SOUND_WORKFLOW),
            prompt: "a small bell",
            negative: None,
            weights: &[],
            format: info.format,
            rate: info.rate,
            channels: info.channels,
            bits: info.bits,
            frames: info.frames,
        }
        .event()
    }

    /// [`art`] with a sound recipe that has two variants waiting, a FLAC and a WAV of the same
    /// sound, and one open sheet over it and the bottle: the two sounds, then four pictures.
    fn sound_art(name: &str) -> Art {
        let art = art(name);
        std::fs::remove_file(sheets_dir(&art).join("test-jars.sheet.toml")).unwrap();
        put(&art, "sheets/bells.sheet.toml", BELLS.as_bytes());
        put(&art, "templates/sound.api.json", SOUND_WORKFLOW);
        put(
            &art,
            "recipes/prop/test-chime.recipe.toml",
            CHIME.as_bytes(),
        );
        let recipe = Recipe::parse(CHIME).unwrap();
        let mut log = provenance::header(&recipe, &Bible::parse(MINIMAL).unwrap());
        for (v, bytes) in [(0, TONES_FLAC), (1, TONES_WAV)] {
            let event = sound_event(v, bytes);
            let ending = if v == 0 { "flac" } else { "wav" };
            put(
                &art,
                &format!("variants/test-chime/v{v:03}.{ending}"),
                bytes,
            );
            log = provenance::append(&log, &event);
        }
        put(
            &art,
            "variants/test-chime/test-chime.prov.toml",
            log.as_bytes(),
        );
        art
    }

    #[test]
    fn a_sound_is_pictured_as_its_waveform() {
        let sound = crate::asset::sound_of(TONES_FLAC).unwrap();
        let picture = waveform(&sound).unwrap();
        assert_eq!(picture.size(), (WAVE.0, WAVE.1));
        let pixels = picture.rgba();
        let alpha = |x: u32, y: u32| pixels[((y * WAVE.0 + x) * 4 + 3) as usize];
        // The middle line runs the whole width, and the corners are clear.
        assert!((0..WAVE.0).all(|x| alpha(x, WAVE.1 / 2) == 255));
        assert_eq!((alpha(0, 0), alpha(WAVE.0 - 1, WAVE.1 - 1)), (0, 0));
        // The test tones swing to about half of full scale: the picture is drawn out to there
        // in the middle of the sound and no further.
        let x = WAVE.0 / 2;
        let top = (0..WAVE.1).find(|&y| alpha(x, y) == 255).unwrap();
        let reach = f64::from(WAVE.1 / 2 - top) / f64::from(WAVE.1 / 2);
        assert!((0.3..0.8).contains(&reach), "{reach}");
        // Silence is the middle line alone.
        let silent = Sound::new(8_000, vec![vec![0.0; 800]]).unwrap();
        let flat = waveform(&silent).unwrap();
        let drawn = flat
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] != 0)
            .count();
        assert_eq!(drawn as u32, WAVE.0 * WAVE_LINE);
    }

    #[test]
    fn a_sheet_lists_waiting_sounds_with_their_length_and_loudness() {
        let art = sound_art("sound-tiles");
        // Unmeasured, a sound's tile still says it is one.
        let before = only_sheet(&art);
        let files: Vec<&str> = before.tiles.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(
            files,
            [
                "v000.flac",
                "v001.wav",
                "v000.png",
                "v001.png",
                "v002.png",
                "v003.png"
            ]
        );
        assert_eq!(before.sounds.len(), 6);
        assert_eq!(
            before.sounds[0],
            Some(SoundTile {
                seconds: None,
                loudness: None
            })
        );
        assert_eq!(before.sounds[2], None, "a picture");
        // The server measures what waits as it starts, and then each sound has its figures.
        let server = Server::bind(&art, &options()).unwrap();
        assert!(server.measured().contains("`test-chime`: 2 measured"));
        let after = only_sheet(&art);
        for place in [0, 1] {
            let sound = after.sounds[place].unwrap();
            assert!((sound.seconds.unwrap() - 0.5).abs() < 1e-9);
            assert!((sound.loudness.unwrap() + 6.30).abs() < 0.01);
            assert_eq!(
                after.critics[place].as_ref().map(|v| v.outcome),
                Some(CriticOutcome::Pass),
                "the level critic is all that measures a sound"
            );
        }
    }

    #[test]
    fn the_server_serves_a_sounds_picture_and_the_sound_itself() {
        let art = sound_art("sound-serve");
        let server = Server::bind(&art, &options()).unwrap();
        let (url, token) = (server.url(), server.token());
        let ready = only_sheet(&art);
        let stamp = sheet::stamp(&ready.sheet, &ready.tiles);
        let running = std::thread::spawn(move || server.run());
        let client = Client::new(url.trim_end_matches('/')).unwrap();

        let page = client.get("/sheet/bells/").unwrap().text();
        assert!(
            page.contains("const sounds = [{\"seconds\":0.5,\"loudness\":-6.3"),
            "{page}"
        );
        // A sound's tile picture is its waveform.
        let thumb = client.get("/sheet/bells/tile/0.png").unwrap();
        assert_eq!(
            (thumb.status, thumb.content_type.as_str()),
            (200, "image/png")
        );
        assert_eq!(Image::decode_png(&thumb.body).unwrap().size(), WAVE);
        // The sound is served byte for byte, as what it is.
        let flac = client.get("/sheet/bells/sound/0").unwrap();
        assert_eq!(
            (flac.status, flac.content_type.as_str()),
            (200, "audio/flac")
        );
        assert_eq!(flac.body, TONES_FLAC);
        let wav = client.get("/sheet/bells/sound/1").unwrap();
        assert_eq!((wav.status, wav.content_type.as_str()), (200, "audio/wav"));
        assert_eq!(wav.body, TONES_WAV);
        // A picture is not a sound, and a sound has no full-size picture.
        assert_eq!(client.get("/sheet/bells/sound/2").unwrap().status, 404);
        assert_eq!(client.get("/sheet/bells/full/0.png").unwrap().status, 404);
        assert_eq!(client.get("/sheet/bells/sound/9").unwrap().status, 404);

        // Keeping the FLAC and rejecting the WAV: the keep is a master with its own ending.
        let marks = format!(
            "{{\"token\":\"{token}\",\"stamp\":\"{stamp}\",\"marks\":[{{\"tile\":0,\"mark\":\"keep\",\"note\":\"\"}},{{\"tile\":1,\"mark\":\"reject\",\"note\":\"\"}}]}}"
        );
        let reply = client
            .post("/sheet/bells/finish", "application/json", marks.as_bytes())
            .unwrap();
        assert_eq!(reply.status, 200, "{}", reply.text());
        assert!(reply.text().contains("\"masters\":[\"test-chime-1.flac\"]"));
        let _ = client.post(
            "/stop",
            "application/json",
            format!("{{\"token\":\"{token}\"}}").as_bytes(),
        );
        running.join().unwrap();

        assert_eq!(
            std::fs::read(art.master_dir("prop").join("test-chime-1.flac")).unwrap(),
            TONES_FLAC
        );
        let kept: Vec<_> = sheet_events(&art, "test-chime")
            .into_iter()
            .filter(|e| e.kind == "selected")
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].text("master"), Some("test-chime-1.flac"));
        let manifest = std::fs::read_to_string(art.rejects()).unwrap();
        assert!(
            manifest.contains(&format!(
                "{}  variants/test-chime/v001.wav\n",
                hex_digest(TONES_WAV)
            )),
            "{manifest}"
        );
        // The folder still checks: the kept sound is a master, and the round's picture, with
        // the waveforms in it, sits beside the masters.
        let loaded = load(&art).unwrap();
        assert_eq!(loaded.sound_keepers, [hex_digest(TONES_FLAC)]);
        assert!(kept_picture_path(&art, "bells", 1).is_file());
    }

    #[test]
    fn a_sounds_master_takes_the_next_number_whatever_its_ending() {
        assert_eq!(master_number("chime-1.flac", "chime"), Some(1));
        assert_eq!(master_number("chime-12.wav", "chime"), Some(12));
        assert_eq!(master_number("chime-1.mp3", "chime"), None);
    }

    // -----------------------------------------------------------------------------------------
    // Code-drawn assets on a sheet (`DECISIONS.md`, 2026-11-11, "Track G, M15 code-drawn
    // assets, and what comes next": a keep is a score-only choice of seed)
    // -----------------------------------------------------------------------------------------

    const LAMP: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-lamp.recipe.toml");

    /// [`open_art`] with the code recipe `test-lamp` and two renders of it as the game's test
    /// helper records them, seeds 3 and 9, and a sheet of its own.
    fn code_art(name: &str) -> Art {
        let art = open_art(name);
        put(&art, "recipes/prop/test-lamp.recipe.toml", LAMP.as_bytes());
        put(
            &art,
            "sheets/lamps.sheet.toml",
            b"format = 1\nid = \"lamps\"\ntitle = \"Lamps\"\nrecipes = [\"test-lamp\"]\n",
        );
        let recipe = Recipe::parse(LAMP).unwrap();
        let mut log = provenance::header(&recipe, &Bible::parse(MINIMAL).unwrap());
        for (variant, seed) in [(0u32, 3u64), (1, 9)] {
            let png = flat((8, 8), [200, 60 + 40 * variant as u8, 40, 255]);
            put(&art, &format!("variants/test-lamp/v{variant:03}.png"), &png);
            let event = provenance::GeneratedCode {
                date: Date::parse("2026-11-12").unwrap(),
                variant,
                file: &format!("v{variant:03}.png"),
                sha256: &hex_digest(&png),
                seed,
                function: "test_art::lamp",
                params: "{ arms = 3, glow = 0.5, label = \"east\", lit = true, rings = [1, 2] }",
                commit: "0123456789abcdef0123456789abcdef01234567",
                uncommitted: false,
                width: 8,
                height: 8,
                bits: 8,
                color: "rgba",
            }
            .event();
            log = provenance::append(&log, &event);
        }
        put(&art, "masters/prop/test-lamp.prov.toml", log.as_bytes());
        art
    }

    fn lamp_log(art: &Art) -> Log {
        Log::parse(&std::fs::read_to_string(art.master_log("prop", "test-lamp")).unwrap()).unwrap()
    }

    #[test]
    fn a_code_recipes_renders_are_measured_and_shown_from_the_log_beside_its_masters() {
        let art = code_art("code-sheet");
        let lamps = |art: &Art| {
            sheets(art, &load(art).unwrap())
                .unwrap()
                .into_iter()
                .find(|r| r.sheet.id == "lamps")
                .unwrap()
        };
        let before = lamps(&art);
        let files: Vec<&str> = before.tiles.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["v000.png", "v001.png"]);
        assert!(
            before.critics.iter().all(Option::is_none),
            "nothing measured yet"
        );
        // The server measures waiting code renders as it starts, as it does model variants,
        // and writes to the log beside the masters: there is no working log for a code asset.
        let server = Server::bind(&art, &options()).unwrap();
        assert!(
            server.measured().contains("`test-lamp`: 2 measured"),
            "{}",
            server.measured()
        );
        drop(server);
        assert!(!art.log("test-lamp").exists());
        let after = lamps(&art);
        assert!(
            after.critics.iter().all(Option::is_some),
            "{:?}",
            after.critics
        );
        assert!(lamp_log(&art).events.iter().any(|e| e.kind == "critic"));
    }

    #[test]
    fn keeping_a_code_render_records_its_seed_and_copies_nothing() {
        let art = code_art("code-keep");
        let ready = sheets(&art, &load(&art).unwrap())
            .unwrap()
            .into_iter()
            .find(|r| r.sheet.id == "lamps")
            .unwrap();
        let done = finish(
            &art,
            &ready,
            &[
                mark(0, Some(Mark::Reject), ""),
                mark(1, Some(Mark::Keep), "warmer"),
            ],
            Date::parse("2026-11-12").unwrap(),
        )
        .unwrap();
        // No master: the asset is still drawn at load.
        assert!(done.masters.is_empty());
        assert!(!art.master_dir("prop").join("test-lamp-1.png").exists());
        assert!(!art.log("test-lamp").exists());
        let log = lamp_log(&art);
        let kept = log.events.iter().find(|e| e.kind == "selected").unwrap();
        assert_eq!(kept.text("seed"), Some("9"));
        assert_eq!(kept.text("master"), None);
        assert_eq!(kept.text("note"), Some("warmer"));
        assert_eq!(log.chosen_seed(), Some(9));
        let rejected = log.events.iter().find(|e| e.kind == "rejected").unwrap();
        assert_eq!(rejected.integer("variant"), Some(0));
        assert!(
            std::fs::read_to_string(art.rejects())
                .unwrap()
                .contains("  variants/test-lamp/v000.png")
        );
        // The folder still checks; the recipe still carries seed 3, which asset-check notes.
        assert_eq!(crate::asset::check(&art, None), [] as [String; 0]);
        let notes = crate::asset::code_asset_findings(&art, &load(&art).unwrap());
        assert!(
            notes.iter().any(|n| n.contains(
                "the seed chosen on the contact sheet is 9, and the recipe carries seed 3"
            )),
            "{notes:#?}"
        );
    }

    #[test]
    fn a_tiles_latest_style_score_is_read_from_its_log() {
        let art = open_art("style-tile");
        let ready = only_sheet(&art);
        assert!(
            ready.styles.iter().all(Option::is_none),
            "nothing scored yet"
        );
        let tile = &ready.tiles[0];
        let sha = hex_digest(&std::fs::read(art.variants(&tile.recipe).join(&tile.file)).unwrap());
        let score = |value: f64, nearest: &str| {
            provenance::CriticEvent {
                date: Date::parse("2026-11-12").unwrap(),
                variant: tile.variant,
                file: &tile.file,
                sha256: &sha,
                critic: crate::style::STYLE,
                version: crate::style::STYLE_VERSION,
                bible_hash: "0000000000000000",
                outcome: CriticOutcome::Pass,
                measures: &[("style", value)],
                texts: &[("nearest", nearest), ("exemplars_hash", "0123456789abcdef")],
                findings: &[],
            }
            .event()
        };
        let log = std::fs::read_to_string(art.log(&tile.recipe)).unwrap();
        let log = provenance::append(
            &provenance::append(&log, &score(0.5, "old.png")),
            &score(0.75, "new.png"),
        );
        std::fs::write(art.log(&tile.recipe), log).unwrap();
        let ready = only_sheet(&art);
        assert_eq!(
            ready.styles[0],
            Some(StyleTile {
                score: 0.75,
                nearest: "new.png".to_owned()
            }),
            "the latest score counts"
        );
        assert!(ready.styles[1..].iter().all(Option::is_none));
    }

    /// The bottle's recipe with a colour target of its variant 2's colour, avoiding variant 3's,
    /// and wanting `share`.
    fn bottle_target(share: &str) -> String {
        let lab = |r: u8, b: u8| {
            let c =
                engine_agent::color::Oklab::from_srgb8(engine_agent::bible::Srgb8 { r, g: 0, b });
            format!("{{ l = {:?}, a = {:?}, b = {:?} }}", c.l, c.a, c.b)
        };
        format!(
            "{BOTTLE}\n[colour_target]\ncolours = [{}]\nnear = 0.01\nshare = {share}\n\n[colour_target.avoid]\ncolours = [{}]\nnear = 0.01\nshare = 0.1\n",
            lab(80, 90),
            lab(120, 90)
        )
    }

    #[test]
    fn a_colour_target_ranks_its_recipes_tiles_and_each_says_its_colour() {
        // `DECISIONS.md`, 2026-11-15, "Track G, M15's colour target: the details".
        let art = open_art("colour-rank");
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            bottle_target("0.5").as_bytes(),
        );
        let order = |ready: &Ready| -> Vec<(String, u32)> {
            ready
                .tiles
                .iter()
                .map(|tile| (tile.recipe.clone(), tile.variant))
                .collect()
        };
        let bottle = |n: u32| ("test-bottle".to_owned(), n);
        let flask = |n: u32| ("test-flask".to_owned(), n);
        let numbered = [
            bottle(0),
            bottle(1),
            bottle(2),
            bottle(3),
            flask(0),
            flask(1),
            flask(2),
            flask(3),
        ];
        // Nothing measured yet: every tile is unscored, so the order is the numbers'.
        let ready = only_sheet(&art);
        assert_eq!(order(&ready), numbered);
        assert!(ready.colours.iter().all(Option::is_none));

        critic(&art, None).unwrap();
        let ready = only_sheet(&art);
        // Variant 2 is all target colour, 3 all avoided: best first, ties by number. The flask
        // has no target and keeps its order.
        assert_eq!(
            order(&ready),
            [
                bottle(2),
                bottle(0),
                bottle(1),
                bottle(3),
                flask(0),
                flask(1),
                flask(2),
                flask(3)
            ]
        );
        assert_eq!(
            ready.colours[0],
            Some(ColourTile {
                share: 1.0,
                target: 0.5,
                avoided: Some(0.0)
            })
        );
        assert_eq!(
            ready.colours[3],
            Some(ColourTile {
                share: 0.0,
                target: 0.5,
                avoided: Some(1.0)
            })
        );
        assert!(ready.colours[4..].iter().all(Option::is_none));

        // A changed target makes the old scores stale: unscored until measured again.
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            bottle_target("0.6").as_bytes(),
        );
        let ready = only_sheet(&art);
        assert_eq!(order(&ready), numbered);
        assert!(ready.colours.iter().all(Option::is_none));
        critic(&art, None).unwrap();
        let ready = only_sheet(&art);
        assert_eq!(order(&ready)[0], bottle(2));
        assert_eq!(ready.colours[0].as_ref().map(|c| c.target), Some(0.6));
    }

    #[test]
    fn a_blind_sheet_is_not_ranked_by_colour() {
        let art = art("colour-blind");
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            bottle_target("0.5").as_bytes(),
        );
        let before = only_sheet(&art).tiles;
        critic(&art, None).unwrap();
        assert_eq!(only_sheet(&art).tiles, before);
    }
}
