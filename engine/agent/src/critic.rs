//! The pixel critics (track G, M15 wave 2): what an image measures against the bible's palette
//! rules, and which of those rules it breaks. The halo critic, which measures a cut-out's edge
//! against what is just inside it and reports only. The geometry critic, which measures a
//! cut-out's shape from its alpha against the bible's shape rules (Q27; 2026-11-11, "Track G,
//! M15 the geometry critics"). And the cast critic, which compares a cut-out's silhouette with
//! the game's other kept cut-outs.
//!
//! Decided in `DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q23 (which
//! critics), Q24 (ΔEOK) and Q28 (each pixel counts by its alpha); 2026-11-11, "Track G, M15 the
//! pixel critics" (the lightness range and the chroma ceiling leave out the extreme 1%; the
//! alpha-halo critic is its own step). Only an approved rule can fail an image; a proposed or
//! pending one reports (2026-11-09, "Track G, M15 style bible, wave 1").
//!
//! An image here is RGBA8 bytes with straight alpha, as a PNG holds them. The halo and geometry
//! critics also need the image's width and height.

use crate::bible::{Bible, Field, Metric, Rule, Srgb8, Value};
use crate::check::{Finding, Outcome, Report, outcome};
use crate::color::Oklab;
use crate::layers::Target;
use crate::loudness::{integrated, true_peak};
use crate::provenance::CriticOutcome;
use crate::recipe::ColourTarget;
use engine_audio_decode::wav::Sound;
use engine_core::xxh3::xxh3_64;
use std::collections::HashMap;

/// How much of each end the lightness range and the chroma ceiling leave out, in percent of
/// what is visible (the owner's choice; the number is the builder's guess, to be looked at again
/// with the calibration report).
pub const TRIM_PERCENT: u64 = 1;

/// What the pixel critics measure in one image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelStats {
    /// Every pixel's alpha, added up: how much of the image is visible. An opaque pixel is 255.
    pub weight: u64,
    /// OKLab lightness with the darkest [`TRIM_PERCENT`] left out.
    pub lightness_low: f64,
    /// OKLab lightness with the lightest [`TRIM_PERCENT`] left out.
    pub lightness_high: f64,
    /// OKLab chroma with the most colourful [`TRIM_PERCENT`] left out.
    pub chroma_high: f64,
    /// The share of what is visible that is exactly `#000000`, from 0 to 1.
    pub pure_black: f64,
    /// The share of what is visible that is exactly `#ffffff`, from 0 to 1.
    pub pure_white: f64,
}

/// The image's colours with the alpha each adds up to, clear pixels left out, and the total.
/// Counting each colour once keeps the cube roots to one set per colour.
fn colours(rgba: &[u8]) -> Result<(Vec<(Srgb8, u64)>, u64), String> {
    if !rgba.len().is_multiple_of(4) {
        return Err(format!(
            "an RGBA image is 4 bytes a pixel; {} bytes isn't a whole number of pixels",
            rgba.len()
        ));
    }
    let mut weights: HashMap<Srgb8, u64> = HashMap::new();
    let mut total = 0;
    for &[r, g, b, alpha] in rgba.as_chunks::<4>().0 {
        if alpha > 0 {
            let alpha = u64::from(alpha);
            *weights.entry(Srgb8 { r, g, b }).or_default() += alpha;
            total += alpha;
        }
    }
    // In colour order, so nothing depends on the map's own order.
    let mut list: Vec<(Srgb8, u64)> = weights.into_iter().collect();
    list.sort();
    Ok((list, total))
}

/// The first value, going through `sorted` in its order, at which more than [`TRIM_PERCENT`] of
/// `total` has been passed: the end of the range with that much left out.
fn trimmed(sorted: impl Iterator<Item = (f64, u64)>, total: u64) -> f64 {
    let mut passed = 0;
    let mut last = 0.0;
    for (value, weight) in sorted {
        passed += weight;
        last = value;
        if passed * 100 > total * TRIM_PERCENT {
            break;
        }
    }
    last
}

/// Measures an image. `None` if nothing in it is visible.
pub fn pixel_stats(rgba: &[u8]) -> Result<Option<PixelStats>, String> {
    let (colours, total) = colours(rgba)?;
    if total == 0 {
        return Ok(None);
    }
    let share = |colour: Srgb8| {
        let weight = colours
            .iter()
            .find(|(c, _)| *c == colour)
            .map_or(0, |(_, weight)| *weight);
        weight as f64 / total as f64
    };
    let labs: Vec<(Oklab, u64)> = colours
        .iter()
        .map(|(colour, weight)| (Oklab::from_srgb8(*colour), *weight))
        .collect();
    let mut lightness: Vec<(f64, u64)> = labs.iter().map(|(lab, w)| (lab.l, *w)).collect();
    lightness.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut chroma: Vec<(f64, u64)> = labs.iter().map(|(lab, w)| (lab.chroma(), *w)).collect();
    chroma.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(Some(PixelStats {
        weight: total,
        lightness_low: trimmed(lightness.iter().copied(), total),
        lightness_high: trimmed(lightness.iter().rev().copied(), total),
        chroma_high: trimmed(chroma.iter().rev().copied(), total),
        pure_black: share(Srgb8 { r: 0, g: 0, b: 0 }),
        pure_white: share(Srgb8 {
            r: 255,
            g: 255,
            b: 255,
        }),
    }))
}

/// The share of what is visible that is within `near` of any of `palette`, from 0 to 1. `None`
/// if nothing is visible or the palette is empty.
pub fn share_near(
    rgba: &[u8],
    palette: &[Srgb8],
    near: f64,
    metric: Metric,
) -> Result<Option<f64>, String> {
    let (colours, total) = colours(rgba)?;
    if total == 0 || palette.is_empty() {
        return Ok(None);
    }
    let palette: Vec<Oklab> = palette.iter().map(|c| Oklab::from_srgb8(*c)).collect();
    let mut within = 0;
    for (colour, weight) in colours {
        let lab = Oklab::from_srgb8(colour);
        if palette.iter().any(|p| metric.between(lab, *p) <= near) {
            within += weight;
        }
    }
    Ok(Some(within as f64 / total as f64))
}

/// The colour critic's name in a provenance log (`DECISIONS.md`, 2026-11-15, "Track G, M15's
/// colour target: the details").
pub const COLOUR: &str = "colour";

/// The colour critic's version in a provenance log. It goes up when what it measures changes.
pub const COLOUR_VERSION: u32 = 1;

/// What a picture measured against its recipe's colour target. It ranks the recipe's variants on
/// the contact sheet and fails nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColourReading {
    /// The share of what is visible within the target's `near` of any of its colours, each
    /// pixel counted once and by its alpha, from 0 to 1.
    pub share: f64,
    /// The share within the avoid list's `near` of any of its colours, when the target has one.
    pub avoided: Option<f64>,
    /// `share` less `avoided` (none counts as 0): higher is better, from -1 to 1.
    pub score: f64,
}

impl ColourReading {
    /// The measures by the keys a `critic` event writes them under: `share`, `avoided` where
    /// there is an avoid list, and `score`.
    pub fn measures(&self) -> Vec<(&'static str, f64)> {
        let mut measures = vec![("share", self.share)];
        if let Some(avoided) = self.avoided {
            measures.push(("avoided", avoided));
        }
        measures.push(("score", self.score));
        measures
    }
}

/// Measures a picture against a colour target: how much of what is visible is near the target's
/// colours, how much is near the colours it avoids, and the first less the second. Each pixel
/// counts by its alpha (Q28), so a clear pixel counts for nothing. Near is ΔEOK, with the
/// distance itself included. `None` if nothing is visible.
pub fn colour_reading(target: &ColourTarget, rgba: &[u8]) -> Result<Option<ColourReading>, String> {
    let (colours, total) = colours(rgba)?;
    if total == 0 {
        return Ok(None);
    }
    let labs: Vec<(Oklab, u64)> = colours
        .into_iter()
        .map(|(colour, weight)| (Oklab::from_srgb8(colour), weight))
        .collect();
    let share_of = |set: &[Oklab], near: f64| -> f64 {
        let within: u64 = labs
            .iter()
            .filter(|(lab, _)| {
                set.iter()
                    .any(|p| Metric::DeltaEOk.between(*lab, *p) <= near)
            })
            .map(|(_, weight)| weight)
            .sum();
        within as f64 / total as f64
    };
    let share = share_of(&target.colours, target.near);
    let avoided = target
        .avoid
        .as_ref()
        .map(|avoid| share_of(&avoid.colours, avoid.near));
    Ok(Some(ColourReading {
        share,
        avoided,
        score: share - avoided.unwrap_or(0.0),
    }))
}

/// 16 hex digits naming exactly one colour target: every colour, distance and share, wanted and
/// avoided. A `colour` event carries it, so a recipe whose target changes is measured again.
pub fn colour_stamp(target: &ColourTarget) -> String {
    let set = |colours: &[Oklab], near: f64, share: f64| -> String {
        let colours: Vec<String> = colours
            .iter()
            .map(|c| format!("{:?},{:?},{:?}", c.l, c.a, c.b))
            .collect();
        format!("[{}] near {near:?} share {share:?}", colours.join(";"))
    };
    let mut text = format!("want {}", set(&target.colours, target.near, target.share));
    if let Some(avoid) = &target.avoid {
        text.push_str(&format!(
            " avoid {}",
            set(&avoid.colours, avoid.near, avoid.share)
        ));
    }
    format!("{:016x}", xxh3_64(text.as_bytes()))
}

/// What one image measured, and what the bible's pixel rules say of it.
#[derive(Clone, Debug, PartialEq)]
pub struct PixelReading {
    pub stats: PixelStats,
    /// The palette share, when there was a `share_within` rule, a `near` distance and colours to
    /// measure against.
    pub share: Option<f64>,
    /// A finding for every rule the image breaks and for every pending rule, in the bible's line
    /// order. An approved rule's finding fails; the rest report.
    pub report: Report,
}

/// The pixel critics' name in a provenance log.
pub const PIXEL: &str = "pixel";

/// The pixel critics' version in a provenance log. It goes up when what they measure changes.
pub const PIXEL_VERSION: u32 = 1;

impl PixelReading {
    /// Fail if an approved rule is broken, report if there is anything else to say, or pass.
    pub fn outcome(&self) -> CriticOutcome {
        outcome_of(&self.report)
    }

    /// The measures by the keys a `critic` event writes them under. The palette share is there
    /// only when it was measured.
    pub fn measures(&self) -> Vec<(&'static str, f64)> {
        let stats = &self.stats;
        let mut measures = vec![
            ("weight", stats.weight as f64),
            ("lightness_low", stats.lightness_low),
            ("lightness_high", stats.lightness_high),
            ("chroma_high", stats.chroma_high),
            ("pure_black", stats.pure_black),
            ("pure_white", stats.pure_white),
        ];
        if let Some(share) = self.share {
            measures.push(("share_within", share));
        }
        measures
    }

    /// One line per finding for a `critic` event: `fail` or `report`, the rule, the message.
    pub fn finding_lines(&self) -> Vec<String> {
        lines_of(&self.report)
    }
}

/// The colours a palette share is measured against: the place's colour script if it has one
/// with colours, or else the bible's palette. With what to call them.
fn reference(bible: &Bible, target: &Target<'_>) -> (Vec<Srgb8>, &'static str) {
    let script = target
        .place
        .and_then(|id| bible.place(id))
        .and_then(|place| place.script.as_ref())
        .and_then(|rule| match &rule.value {
            Some(Value::Colors(colours)) => Some(colours.clone()),
            _ => None,
        });
    if let Some(colours) = script {
        return (colours, "the place's colour script");
    }
    let palette = bible
        .colors()
        .iter()
        .filter_map(|rule| match rule.value {
            Some(Value::Color(colour)) => Some(colour),
            _ => None,
        })
        .collect();
    (palette, "the palette")
}

/// A rule's tolerance, and how a message says it.
fn tolerance(rule: &Rule) -> (f64, String) {
    match rule.tolerance {
        Some(t) => (t, format!(" (tolerance {t:.3})")),
        None => (0.0, String::new()),
    }
}

/// Measures an image and checks it against the pixel rules that apply to `target`: the palette
/// share, the lightness range, the chroma ceiling, and pure black and white. A tolerance widens
/// its rule by that much. A rule with no value yet reports what the image measured.
///
/// Errors: bytes that aren't whole pixels, an image with nothing visible, and a place or class
/// the bible doesn't have.
pub fn pixel_report(
    bible: &Bible,
    target: &Target<'_>,
    rgba: &[u8],
) -> Result<PixelReading, String> {
    let stats = pixel_stats(rgba)?.ok_or("nothing in the image is visible")?;
    let mut findings: Vec<Finding> = Vec::new();
    let mut add = |field: Field, rule: &Rule, outcome: Outcome, message: String| {
        findings.push(Finding {
            rule: field.path(),
            line: rule.record.line,
            outcome,
            message,
        })
    };

    let mut share = None;
    if let Some(found) = bible.resolve(Field::ShareWithin, target)? {
        let field = Field::ShareWithin;
        let rule = found.rule;
        let key = field.path();
        let near = bible
            .resolve(Field::Near, target)?
            .and_then(|near| match near.rule.value {
                Some(Value::Number(distance)) => {
                    Some((distance, near.rule.metric.unwrap_or(Metric::DeltaEOk)))
                }
                _ => None,
            });
        let (palette, what) = reference(bible, target);
        let unmeasured = if rule.value.is_none() {
            format!("`{key}` is pending, and wasn't measured")
        } else {
            format!("`{key}` wasn't measured")
        };
        match near {
            None => add(
                field,
                rule,
                Outcome::Report,
                format!("{unmeasured}: `{}` has no value", Field::Near.path()),
            ),
            Some(_) if palette.is_empty() => add(
                field,
                rule,
                Outcome::Report,
                format!(
                    "{unmeasured}: the bible has no palette colours and this place has no colour script"
                ),
            ),
            Some((near, metric)) => {
                share = share_near(rgba, &palette, near, metric)?;
                let measured = share.unwrap_or(0.0);
                let (tolerance, tolerance_text) = tolerance(rule);
                match rule.value {
                    Some(Value::Number(want)) if measured < want - tolerance => add(
                        field,
                        rule,
                        outcome(&rule.record),
                        format!(
                            "{measured:.3} of the image is within {near:.3} of {what}, below `{key}`, {want:.3}{tolerance_text}"
                        ),
                    ),
                    None => add(
                        field,
                        rule,
                        Outcome::Report,
                        format!(
                            "`{key}` is pending: this image measures {measured:.3} within {near:.3} of {what}"
                        ),
                    ),
                    _ => {}
                }
            }
        }
    }

    if let Some(found) = bible.resolve(Field::LightnessRange, target)? {
        let field = Field::LightnessRange;
        let rule = found.rule;
        let key = field.path();
        let (low, high) = (stats.lightness_low, stats.lightness_high);
        let (tolerance, tolerance_text) = tolerance(rule);
        match rule.value {
            Some(Value::Range(from, to)) => {
                if low < from - tolerance {
                    add(
                        field,
                        rule,
                        outcome(&rule.record),
                        format!(
                            "lightness goes down to {low:.3}, below `{key}`, {from:.3} to {to:.3}{tolerance_text}"
                        ),
                    );
                }
                if high > to + tolerance {
                    add(
                        field,
                        rule,
                        outcome(&rule.record),
                        format!(
                            "lightness goes up to {high:.3}, above `{key}`, {from:.3} to {to:.3}{tolerance_text}"
                        ),
                    );
                }
            }
            None => add(
                field,
                rule,
                Outcome::Report,
                format!("`{key}` is pending: this image measures {low:.3} to {high:.3}"),
            ),
            _ => {}
        }
    }

    if let Some(found) = bible.resolve(Field::MaxChroma, target)? {
        let field = Field::MaxChroma;
        let rule = found.rule;
        let key = field.path();
        let chroma = stats.chroma_high;
        let (tolerance, tolerance_text) = tolerance(rule);
        match rule.value {
            Some(Value::Number(most)) if chroma > most + tolerance => add(
                field,
                rule,
                outcome(&rule.record),
                format!("chroma reaches {chroma:.3}, above `{key}`, {most:.3}{tolerance_text}"),
            ),
            None => add(
                field,
                rule,
                Outcome::Report,
                format!("`{key}` is pending: this image measures {chroma:.3}"),
            ),
            _ => {}
        }
    }

    let pure = [
        (Field::NoPureBlack, stats.pure_black, "pure black (#000000)"),
        (Field::NoPureWhite, stats.pure_white, "pure white (#ffffff)"),
    ];
    for (field, share, name) in pure {
        let Some(found) = bible.resolve(field, target)? else {
            continue;
        };
        let rule = found.rule;
        let key = field.path();
        let percent = share * 100.0;
        // The rule's tolerance is the share of the image it allows. With none, any at all counts.
        let allowed = rule.tolerance.unwrap_or(0.0);
        match rule.value {
            Some(Value::Flag(true)) if share > allowed => add(
                field,
                rule,
                outcome(&rule.record),
                if allowed > 0.0 {
                    format!(
                        "{percent:.2}% of the image is {name}, above the {:.2}% `{key}` allows",
                        allowed * 100.0
                    )
                } else {
                    format!("{percent:.2}% of the image is {name}, which `{key}` rules out")
                },
            ),
            None => add(
                field,
                rule,
                Outcome::Report,
                format!("`{key}` is pending: this image measures {percent:.2}%"),
            ),
            _ => {}
        }
    }

    // Stable, so one rule's findings keep their order.
    findings.sort_by_key(|finding| finding.line);
    Ok(PixelReading {
        stats,
        share,
        report: Report { findings },
    })
}

/// The halo critic's name in a provenance log.
pub const HALO: &str = "halo";

/// The halo critic's version in a provenance log. It goes up when what it measures changes.
pub const HALO_VERSION: u32 = 1;

/// How far from an edge pixel its inside is looked for, in pixels each way (the builder's
/// number: wide enough to step over a soft edge a few pixels deep).
pub const HALO_REACH: usize = 3;

/// The alpha from which a pixel counts as solid. The builder's number, from the dev box's real
/// cut-outs (BiRefNet, 2026-11-11): a subject's body sat at alpha 250 to 254, not 255, and under
/// 0.25% of a picture was from 240 to 249.
pub const HALO_SOLID: u8 = 240;

/// What the halo critic measures in a cut-out: how the edge of what is visible differs from
/// what is just inside it. It reports only: the bible has no rule for it yet (`DECISIONS.md`,
/// 2026-11-11, "Track G, M15 the pixel critics").
///
/// - **The edge** is every soft pixel (alpha from 1 to just under [`HALO_SOLID`]), and every
///   solid pixel with a fully clear pixel directly above, below, left or right of it. The
///   picture's own border is not an edge.
/// - **The inside** of an edge pixel is the solid pixels that aren't edge within
///   [`HALO_REACH`] of it, averaged in OKLab.
///
/// The definitions are the builder's: no published measure was found for this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HaloStats {
    /// The share of what is visible that is edge, by alpha.
    pub edge_share: f64,
    /// The share of the edge, by alpha, that had an inside to compare with.
    pub compared: f64,
    /// The edge's OKLab lightness less its inside's, averaged by alpha: above 0 is a light
    /// fringe, below 0 a dark one.
    pub lightness: f64,
    /// ΔEOK between the edge and its inside, averaged by alpha.
    pub distance: f64,
}

impl HaloStats {
    /// The measures by the keys a `critic` event writes them under.
    pub fn measures(&self) -> Vec<(&'static str, f64)> {
        vec![
            ("edge_share", self.edge_share),
            ("compared", self.compared),
            ("lightness", self.lightness),
            ("distance", self.distance),
        ]
    }
}

/// Measures a cut-out's edge. `None` if no pixel is fully clear (nothing was cut out), or if no
/// edge pixel has an inside within reach.
pub fn halo_stats(rgba: &[u8], size: (u32, u32)) -> Result<Option<HaloStats>, String> {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let (pixels, rest) = rgba.as_chunks::<4>();
    if !rest.is_empty() || pixels.len() != width * height {
        return Err(format!(
            "a {width}x{height} RGBA image is {} bytes, not {}",
            width * height * 4,
            rgba.len()
        ));
    }
    if !pixels.iter().any(|pixel| pixel[3] == 0) {
        return Ok(None);
    }
    let alpha = |x: usize, y: usize| pixels[y * width + x][3];
    let edge = |x: usize, y: usize| match alpha(x, y) {
        0 => false,
        solid if solid >= HALO_SOLID => {
            (x > 0 && alpha(x - 1, y) == 0)
                || (x + 1 < width && alpha(x + 1, y) == 0)
                || (y > 0 && alpha(x, y - 1) == 0)
                || (y + 1 < height && alpha(x, y + 1) == 0)
        }
        _ => true,
    };
    // Each colour is converted once.
    let mut labs: HashMap<Srgb8, Oklab> = HashMap::new();
    let mut lab = |x: usize, y: usize| {
        let [r, g, b, _] = pixels[y * width + x];
        let colour = Srgb8 { r, g, b };
        *labs
            .entry(colour)
            .or_insert_with(|| Oklab::from_srgb8(colour))
    };
    let (mut visible, mut edge_weight, mut compared) = (0u64, 0u64, 0u64);
    let (mut lightness, mut distance) = (0.0, 0.0);
    for y in 0..height {
        for x in 0..width {
            let weight = u64::from(alpha(x, y));
            visible += weight;
            if !edge(x, y) {
                continue;
            }
            edge_weight += weight;
            let (mut l, mut a, mut b, mut count) = (0.0, 0.0, 0.0, 0u32);
            for ny in y.saturating_sub(HALO_REACH)..(y + HALO_REACH + 1).min(height) {
                for nx in x.saturating_sub(HALO_REACH)..(x + HALO_REACH + 1).min(width) {
                    if alpha(nx, ny) >= HALO_SOLID && !edge(nx, ny) {
                        let inside = lab(nx, ny);
                        l += inside.l;
                        a += inside.a;
                        b += inside.b;
                        count += 1;
                    }
                }
            }
            if count == 0 {
                continue;
            }
            let n = f64::from(count);
            let inside = Oklab {
                l: l / n,
                a: a / n,
                b: b / n,
            };
            let here = lab(x, y);
            compared += weight;
            lightness += weight as f64 * (here.l - inside.l);
            distance += weight as f64 * crate::color::delta_e_ok(here, inside);
        }
    }
    if compared == 0 {
        return Ok(None);
    }
    Ok(Some(HaloStats {
        edge_share: edge_weight as f64 / visible as f64,
        compared: compared as f64 / edge_weight as f64,
        lightness: lightness / compared as f64,
        distance: distance / compared as f64,
    }))
}

/// The geometry critic's name in a provenance log.
pub const GEOMETRY: &str = "geometry";

/// Raised whenever the measuring below changes, so a log says which measuring made its numbers.
pub const GEOMETRY_VERSION: u32 = 1;

/// A pixel is part of an image's shape from this alpha up: half opaque. The number is the
/// builder's.
pub const SHAPE_ALPHA: u8 = 128;

/// Which pixels of an image are its subject's shape, from alpha alone (`DECISIONS.md`,
/// 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q27).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    width: usize,
    height: usize,
    on: Vec<bool>,
}

/// What a shape measures. Every definition here is the builder's: no published measure was
/// found for any of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeStats {
    /// How many pixels are in the shape.
    pub area: u64,
    /// The shape's bounding box: its left column, its top row, and its size.
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    /// How much of its bounding box the shape covers, from 0 to 1.
    pub fill: f64,
    /// How far down from the picture's top edge the shape's lowest row ends, in pixels: where
    /// it stands.
    pub feet_line: u32,
    /// How much of the picture's outermost ring of pixels is shape, from 0 to 1. Above 0 the
    /// subject touches the edge, and may be cut off by it.
    pub edge_touch: f64,
    /// How much of the shape lies outside its largest piece, from 0 to 1. Pieces are joined by
    /// pixels' sides, not their corners.
    pub stray: f64,
    /// How many pieces the shape is in.
    pub pieces: u32,
}

impl Shape {
    /// The shape of an RGBA8 image with straight alpha.
    pub fn from_rgba(rgba: &[u8], size: (u32, u32)) -> Result<Shape, String> {
        let (width, height) = (size.0 as usize, size.1 as usize);
        if rgba.len() != width * height * 4 {
            return Err(format!(
                "{} bytes aren't the pixels of an image {} by {}",
                rgba.len(),
                size.0,
                size.1
            ));
        }
        let on = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| pixel[3] >= SHAPE_ALPHA)
            .collect();
        Ok(Shape { width, height, on })
    }

    fn at(&self, x: usize, y: usize) -> bool {
        self.on[y * self.width + x]
    }

    /// The shape's bounding box as `(left, top, width, height)`, or none if nothing is in it.
    fn bounds(&self) -> Option<(usize, usize, usize, usize)> {
        let mut found: Option<(usize, usize, usize, usize)> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.at(x, y) {
                    found = Some(match found {
                        None => (x, y, x, y),
                        Some((left, top, right, bottom)) => {
                            (left.min(x), top.min(y), right.max(x), bottom.max(y))
                        }
                    });
                }
            }
        }
        found.map(|(left, top, right, bottom)| (left, top, right - left + 1, bottom - top + 1))
    }

    /// The sizes of the shape's pieces, each a run of pixels joined by their sides.
    fn pieces(&self) -> Vec<u64> {
        let mut seen = vec![false; self.on.len()];
        let mut sizes = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        for start in 0..self.on.len() {
            if !self.on[start] || seen[start] {
                continue;
            }
            seen[start] = true;
            stack.push(start);
            let mut size = 0u64;
            while let Some(i) = stack.pop() {
                size += 1;
                let (x, y) = (i % self.width, i / self.width);
                let mut visit = |j: usize| {
                    if self.on[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                };
                if x > 0 {
                    visit(i - 1);
                }
                if x + 1 < self.width {
                    visit(i + 1);
                }
                if y > 0 {
                    visit(i - self.width);
                }
                if y + 1 < self.height {
                    visit(i + self.width);
                }
            }
            sizes.push(size);
        }
        sizes
    }

    /// What the shape measures, or none if nothing is in it.
    pub fn stats(&self) -> Option<ShapeStats> {
        let (left, top, width, height) = self.bounds()?;
        let area = self.on.iter().filter(|on| **on).count() as u64;
        // The picture's outermost ring, each pixel counted once.
        let mut ring = 0u64;
        let mut touching = 0u64;
        for y in 0..self.height {
            for x in 0..self.width {
                if x == 0 || y == 0 || x + 1 == self.width || y + 1 == self.height {
                    ring += 1;
                    touching += u64::from(self.at(x, y));
                }
            }
        }
        let pieces = self.pieces();
        let largest = pieces.iter().copied().max().unwrap_or(0);
        Some(ShapeStats {
            area,
            left: left as u32,
            top: top as u32,
            width: width as u32,
            height: height as u32,
            fill: area as f64 / (width * height) as f64,
            feet_line: (top + height) as u32,
            edge_touch: touching as f64 / ring as f64,
            stray: (area - largest) as f64 / area as f64,
            pieces: pieces.len() as u32,
        })
    }

    /// How much of the shape survives being drawn `thumbnail_height` pixels tall, from 0 to 1:
    /// the shape is shrunk within its bounding box (a small pixel is on where at least half of
    /// the block it covers is), blown back up, and compared with itself, as what the two share
    /// over what either covers. A shape no taller than that is unchanged, 1. None if nothing is
    /// in the shape or the height is 0.
    pub fn readability(&self, thumbnail_height: u32) -> Option<f64> {
        let (left, top, width, height) = self.bounds()?;
        let rows = thumbnail_height as usize;
        if rows == 0 {
            return None;
        }
        if rows >= height {
            return Some(1.0);
        }
        // As many columns as keep the box's proportions, to the nearest, and at least one.
        let columns = ((2 * width * rows + height) / (2 * height)).clamp(1, width);
        let mut small = vec![false; rows * columns];
        for row in 0..rows {
            let (y0, y1) = (row * height / rows, (row + 1) * height / rows);
            for column in 0..columns {
                let (x0, x1) = (column * width / columns, (column + 1) * width / columns);
                let mut covered = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        covered += usize::from(self.at(left + x, top + y));
                    }
                }
                small[row * columns + column] = 2 * covered >= (y1 - y0) * (x1 - x0);
            }
        }
        let (mut shared, mut either) = (0u64, 0u64);
        for y in 0..height {
            // The small row whose block holds this row.
            let row = ((y + 1) * rows).div_ceil(height) - 1;
            for x in 0..width {
                let column = ((x + 1) * columns).div_ceil(width) - 1;
                let back = small[row * columns + column];
                let was = self.at(left + x, top + y);
                shared += u64::from(back && was);
                either += u64::from(back || was);
            }
        }
        Some(shared as f64 / either as f64)
    }
}

/// What the geometry critic measured in an image, and what the bible's shape rules said of it.
#[derive(Clone, Debug, PartialEq)]
pub struct GeometryReading {
    /// None where nothing in the image is part of a shape.
    pub stats: Option<ShapeStats>,
    /// How the shape reads at the bible's thumbnail height; none where the bible gives no
    /// height.
    pub readability: Option<f64>,
    pub report: Report,
}

/// Fail if an approved rule is broken, report if there is anything else to say, or pass.
pub(crate) fn outcome_of(report: &Report) -> CriticOutcome {
    if report.failed() {
        CriticOutcome::Fail
    } else if report.findings.is_empty() {
        CriticOutcome::Pass
    } else {
        CriticOutcome::Report
    }
}

/// One line per finding for a `critic` event: `fail` or `report`, the rule, the message.
pub(crate) fn lines_of(report: &Report) -> Vec<String> {
    report
        .findings
        .iter()
        .map(|finding| {
            let outcome = match finding.outcome {
                Outcome::Fail => "fail",
                Outcome::Report => "report",
            };
            format!("{outcome} {}: {}", finding.rule, finding.message)
        })
        .collect()
}

impl GeometryReading {
    /// Fail if an approved rule is broken, report if there is anything else to say, or pass.
    pub fn outcome(&self) -> CriticOutcome {
        outcome_of(&self.report)
    }

    /// The measures by the keys a `critic` event writes them under: none where there is no
    /// shape, and `readability` only where it was measured.
    pub fn measures(&self) -> Vec<(&'static str, f64)> {
        let Some(stats) = self.stats else {
            return Vec::new();
        };
        let mut measures = vec![
            ("area", stats.area as f64),
            ("box_width", f64::from(stats.width)),
            ("box_height", f64::from(stats.height)),
            ("fill", stats.fill),
            ("feet_line", f64::from(stats.feet_line)),
            ("edge_touch", stats.edge_touch),
            ("stray", stats.stray),
            ("pieces", f64::from(stats.pieces)),
        ];
        if let Some(readability) = self.readability {
            measures.push(("readability", readability));
        }
        measures
    }

    /// One line per finding for a `critic` event: `fail` or `report`, the rule, the message.
    pub fn finding_lines(&self) -> Vec<String> {
        lines_of(&self.report)
    }
}

/// Measures an image's shape and checks it against the shape rules that apply to `target`: the
/// canvas, the feet line, the silhouette's fill, and (as a measure only) how it reads at the
/// thumbnail height. A tolerance widens its rule by that much. A rule with no value yet reports
/// what the image measured. The edge and stray-piece measures have no rule, so they are
/// recorded and fail nothing (`DECISIONS.md`, 2026-11-11, "Track G, M15 the geometry critics").
///
/// An image with nothing in its shape is checked for its size only.
///
/// Errors: bytes that aren't the image's pixels, and a place or class the bible doesn't have.
pub fn geometry_report(
    bible: &Bible,
    target: &Target<'_>,
    rgba: &[u8],
    size: (u32, u32),
) -> Result<GeometryReading, String> {
    let shape = Shape::from_rgba(rgba, size)?;
    let stats = shape.stats();
    let mut findings: Vec<Finding> = Vec::new();
    let mut add = |field: Field, rule: &Rule, outcome: Outcome, message: String| {
        findings.push(Finding {
            rule: field.path(),
            line: rule.record.line,
            outcome,
            message,
        })
    };

    if let Some(found) = bible.resolve(Field::Canvas, target)? {
        let field = Field::Canvas;
        let rule = found.rule;
        let key = field.path();
        let (width, height) = size;
        match rule.value {
            Some(Value::Size(w, h)) if (w, h) != size => add(
                field,
                rule,
                outcome(&rule.record),
                format!("this image is {width} by {height}, not `{key}`, {w} by {h}"),
            ),
            None => add(
                field,
                rule,
                Outcome::Report,
                format!("`{key}` is pending: this image is {width} by {height}"),
            ),
            _ => {}
        }
    }

    let mut readability = None;
    if let Some(stats) = stats {
        if let Some(found) = bible.resolve(Field::FeetLine, target)? {
            let field = Field::FeetLine;
            let rule = found.rule;
            let key = field.path();
            let feet = stats.feet_line;
            let (tolerance, tolerance_text) = tolerance(rule);
            match rule.value {
                Some(Value::Count(want)) if (f64::from(feet) - want as f64).abs() > tolerance => {
                    add(
                        field,
                        rule,
                        outcome(&rule.record),
                        format!(
                            "the shape stands {feet} pixels down, not `{key}`, {want}{tolerance_text}"
                        ),
                    )
                }
                None => add(
                    field,
                    rule,
                    Outcome::Report,
                    format!("`{key}` is pending: this shape stands {feet} pixels down"),
                ),
                _ => {}
            }
        }

        if let Some(found) = bible.resolve(Field::ThumbnailHeight, target)? {
            let field = Field::ThumbnailHeight;
            let rule = found.rule;
            let key = field.path();
            match rule.value {
                Some(Value::Count(rows)) => {
                    readability = u32::try_from(rows)
                        .ok()
                        .and_then(|rows| shape.readability(rows));
                }
                None => add(
                    field,
                    rule,
                    Outcome::Report,
                    format!("`{key}` is pending, so how the shape reads small wasn't measured"),
                ),
                _ => {}
            }
        }

        if let Some(found) = bible.resolve(Field::SilhouetteFill, target)? {
            let field = Field::SilhouetteFill;
            let rule = found.rule;
            let key = field.path();
            let fill = stats.fill;
            let (tolerance, tolerance_text) = tolerance(rule);
            match rule.value {
                Some(Value::Range(from, to)) => {
                    let said = if fill < from - tolerance {
                        Some("below")
                    } else if fill > to + tolerance {
                        Some("above")
                    } else {
                        None
                    };
                    if let Some(side) = said {
                        add(
                            field,
                            rule,
                            outcome(&rule.record),
                            format!(
                                "the shape fills {fill:.3} of its box, {side} `{key}`, {from:.3} to {to:.3}{tolerance_text}"
                            ),
                        );
                    }
                }
                None => add(
                    field,
                    rule,
                    Outcome::Report,
                    format!("`{key}` is pending: this shape fills {fill:.3} of its box"),
                ),
                _ => {}
            }
        }
    }

    // Stable, so one rule's findings keep their order.
    findings.sort_by_key(|finding| finding.line);
    Ok(GeometryReading {
        stats,
        readability,
        report: Report { findings },
    })
}

/// The cast critic's name in a provenance log.
pub const CAST: &str = "cast";

/// Raised whenever the measuring below changes, so a log says which measuring made its numbers.
pub const CAST_VERSION: u32 = 1;

/// The height in rows every shape is brought to before two are compared. The number is the
/// builder's.
pub const CAST_HEIGHT: usize = 64;

impl Shape {
    /// Whether the image is a cut-out: something is in the shape and something is outside it.
    pub fn is_cut_out(&self) -> bool {
        self.on.iter().any(|on| *on) && self.on.iter().any(|on| !*on)
    }

    /// The shape's bounding box redrawn [`CAST_HEIGHT`] rows tall, keeping its proportions: its
    /// width in columns, and which cells are on. Each cell takes the pixel under its middle.
    fn standing(&self) -> Option<(usize, Vec<bool>)> {
        let (left, top, width, height) = self.bounds()?;
        let rows = CAST_HEIGHT;
        let columns = ((2 * width * rows + height) / (2 * height)).max(1);
        let mut cells = vec![false; rows * columns];
        for row in 0..rows {
            let y = top + (2 * row + 1) * height / (2 * rows);
            for column in 0..columns {
                let x = left + (2 * column + 1) * width / (2 * columns);
                cells[row * columns + column] = self.at(x, y);
            }
        }
        Some((columns, cells))
    }

    /// How alike two silhouettes are, from 0 to 1 (`DECISIONS.md`, 2026-11-10, "Track G wave 2,
    /// M15 the asset pipeline", Q27): each shape's bounding box is brought to one height, the
    /// two are stood on one line with their middles together, and the measure is what they
    /// share over what either covers. Where and how large each was drawn makes no difference. A
    /// shape and its mirror image are not treated as alike. None if either shape is empty.
    pub fn overlap(&self, other: &Shape) -> Option<f64> {
        let (mine, a) = self.standing()?;
        let (theirs, b) = other.standing()?;
        let columns = mine.max(theirs);
        let (shift_a, shift_b) = ((columns - mine) / 2, (columns - theirs) / 2);
        let cell = |cells: &[bool], width: usize, shift: usize, row: usize, column: usize| {
            column >= shift && column - shift < width && cells[row * width + column - shift]
        };
        let (mut shared, mut either) = (0u64, 0u64);
        for row in 0..CAST_HEIGHT {
            for column in 0..columns {
                let one = cell(&a, mine, shift_a, row, column);
                let two = cell(&b, theirs, shift_b, row, column);
                shared += u64::from(one && two);
                either += u64::from(one || two);
            }
        }
        (either > 0).then(|| shared as f64 / either as f64)
    }
}

/// What the cast critic found for one shape: which of the cast it is most like, and what the
/// bible's overlap rule said of that.
#[derive(Clone, Debug, PartialEq)]
pub struct CastReading {
    /// The cast member the shape overlaps most, by name, and by how much. None with nobody to
    /// compare with, or nothing to compare.
    pub nearest: Option<(String, f64)>,
    pub report: Report,
}

impl CastReading {
    /// Fail if an approved rule is broken, report if there is anything else to say, or pass.
    pub fn outcome(&self) -> CriticOutcome {
        outcome_of(&self.report)
    }

    /// `overlap`, where there was anyone to compare with.
    pub fn measures(&self) -> Vec<(&'static str, f64)> {
        self.nearest
            .iter()
            .map(|(_, overlap)| ("overlap", *overlap))
            .collect()
    }

    /// One line per finding for a `critic` event: `fail` or `report`, the rule, the message.
    pub fn finding_lines(&self) -> Vec<String> {
        lines_of(&self.report)
    }
}

/// Compares a shape with each of `cast` (a name and a shape apiece: the game's other kept
/// cut-outs, `DECISIONS.md`, 2026-11-11, "Track G, M15 the geometry critics") and checks the
/// most it overlaps any of them against `characters.silhouette_overlap`, the most the bible
/// allows. A tolerance widens the rule by that much. Of two it overlaps equally, the first in
/// `cast` is named.
///
/// Errors: a place or class the bible doesn't have.
pub fn cast_report(
    bible: &Bible,
    target: &Target<'_>,
    shape: &Shape,
    cast: &[(&str, &Shape)],
) -> Result<CastReading, String> {
    let mut nearest: Option<(String, f64)> = None;
    for (name, other) in cast {
        if let Some(overlap) = shape.overlap(other)
            && nearest.as_ref().is_none_or(|(_, most)| overlap > *most)
        {
            nearest = Some(((*name).to_owned(), overlap));
        }
    }
    let mut findings: Vec<Finding> = Vec::new();
    if let Some(found) = bible.resolve(Field::SilhouetteOverlap, target)? {
        let field = Field::SilhouetteOverlap;
        let rule = found.rule;
        let key = field.path();
        let (tolerance, tolerance_text) = tolerance(rule);
        let said = match (&nearest, &rule.value) {
            (Some((name, overlap)), Some(Value::Number(most))) if *overlap > *most + tolerance => {
                Some((
                    outcome(&rule.record),
                    format!(
                        "the shape overlaps `{name}` by {overlap:.3}, above `{key}`, {most:.3}{tolerance_text}"
                    ),
                ))
            }
            (Some((name, overlap)), None) => Some((
                Outcome::Report,
                format!("`{key}` is pending: this shape overlaps `{name}` most, by {overlap:.3}"),
            )),
            (None, None) if shape.bounds().is_some() => Some((
                Outcome::Report,
                format!(
                    "`{key}` is pending, and wasn't measured: there is no other kept cut-out to compare with"
                ),
            )),
            _ => None,
        };
        if let Some((outcome, message)) = said {
            findings.push(Finding {
                rule: key,
                line: rule.record.line,
                outcome,
                message,
            });
        }
    }
    Ok(CastReading {
        nearest,
        report: Report { findings },
    })
}

/// The figure-ground critic's name in a provenance log.
pub const GROUND: &str = "ground";

/// Raised whenever the measuring below changes, so a log says which measuring made its numbers.
pub const GROUND_VERSION: u32 = 1;

/// An image's average OKLab lightness, each pixel counted by its alpha. None if nothing in it
/// is visible.
pub fn mean_lightness(rgba: &[u8]) -> Result<Option<f64>, String> {
    let (mut colours, total) = colours(rgba)?;
    if total == 0 {
        return Ok(None);
    }
    // In a fixed order, so the sum is the same every time.
    colours.sort_by_key(|(colour, _)| (colour.r, colour.g, colour.b));
    let sum: f64 = colours
        .iter()
        .map(|(colour, weight)| Oklab::from_srgb8(*colour).l * *weight as f64)
        .sum();
    Ok(Some(sum / total as f64))
}

/// What the figure-ground critic found for one image: how light its shape is on average, which
/// of its place's backdrops it is nearest in lightness, and what the bible's rule said of that.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundReading {
    /// The image's average lightness; none if nothing in it is visible.
    pub figure: Option<f64>,
    /// The backdrop it differs from least: its name, its average lightness, and the difference.
    /// None with no backdrop to compare with.
    pub nearest: Option<(String, f64, f64)>,
    pub report: Report,
}

impl GroundReading {
    /// Fail if an approved rule is broken, report if there is anything else to say, or pass.
    pub fn outcome(&self) -> CriticOutcome {
        outcome_of(&self.report)
    }

    /// `figure`, and with a backdrop `ground` and `difference`.
    pub fn measures(&self) -> Vec<(&'static str, f64)> {
        let mut measures = Vec::new();
        if let Some(figure) = self.figure {
            measures.push(("figure", figure));
        }
        if let Some((_, ground, difference)) = &self.nearest {
            measures.push(("ground", *ground));
            measures.push(("difference", *difference));
        }
        measures
    }

    /// One line per finding for a `critic` event: `fail` or `report`, the rule, the message.
    pub fn finding_lines(&self) -> Vec<String> {
        lines_of(&self.report)
    }
}

/// Measures an image's average lightness against each of `grounds` (a name and an average
/// lightness apiece: the kept backdrops of the asset's place) and checks the least difference
/// against `palette.figure_ground`, the least the bible allows (`DECISIONS.md`, 2026-11-11,
/// "Track G, M15 figure-ground, exemplars, the style critic and audio": whole sprite against
/// whole backdrop). A tolerance widens the rule by that much. Of two backdrops equally near, the
/// first is named. With no backdrop the rule isn't measured, and says so without failing.
///
/// Errors: bytes that aren't whole pixels, and a place or class the bible doesn't have.
pub fn ground_report(
    bible: &Bible,
    target: &Target<'_>,
    rgba: &[u8],
    grounds: &[(&str, f64)],
) -> Result<GroundReading, String> {
    let figure = mean_lightness(rgba)?;
    let mut nearest: Option<(String, f64, f64)> = None;
    if let Some(figure) = figure {
        for (name, ground) in grounds {
            let difference = (figure - ground).abs();
            if nearest
                .as_ref()
                .is_none_or(|(_, _, least)| difference < *least)
            {
                nearest = Some(((*name).to_owned(), *ground, difference));
            }
        }
    }
    let mut findings: Vec<Finding> = Vec::new();
    if let Some(found) = bible.resolve(Field::FigureGround, target)? {
        let field = Field::FigureGround;
        let rule = found.rule;
        let key = field.path();
        let (tolerance, tolerance_text) = tolerance(rule);
        let said = match (&nearest, &rule.value, figure) {
            (Some((name, ground, difference)), Some(Value::Number(least)), Some(figure))
                if *difference < *least - tolerance =>
            {
                Some((
                    outcome(&rule.record),
                    format!(
                        "the shape's average lightness, {figure:.3}, is {difference:.3} from its backdrop `{name}`, {ground:.3}: under `{key}`, {least:.3}{tolerance_text}"
                    ),
                ))
            }
            (Some((name, _, difference)), None, _) => Some((
                Outcome::Report,
                format!(
                    "`{key}` is pending: this shape's average lightness is {difference:.3} from its backdrop `{name}`"
                ),
            )),
            (None, value, Some(_)) => {
                let pending = if value.is_none() {
                    " is pending, and"
                } else {
                    ""
                };
                Some((
                    Outcome::Report,
                    format!(
                        "`{key}`{pending} wasn't measured: there is no kept backdrop of this asset's place to compare with"
                    ),
                ))
            }
            _ => None,
        };
        if let Some((outcome, message)) = said {
            findings.push(Finding {
                rule: key,
                line: rule.record.line,
                outcome,
                message,
            });
        }
    }
    Ok(GroundReading {
        figure,
        nearest,
        report: Report { findings },
    })
}

/// The level critic's name in a provenance log.
pub const LEVEL: &str = "level";

/// Raised whenever the measuring it rests on changes, so a log says which measuring made its
/// numbers.
pub const LEVEL_VERSION: u32 = 1;

/// What the level critic measured in a sound, and what the bible's level rules said of it.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelReading {
    /// The integrated loudness in LUFS; none for a sound with nothing over the gate.
    pub loudness: Option<f64>,
    /// The true peak in dB TP; none for silence.
    pub true_peak: Option<f64>,
    /// How long the sound lasts.
    pub seconds: f64,
    pub report: Report,
}

impl LevelReading {
    /// Fail if an approved rule is broken, report if there is anything else to say, or pass.
    pub fn outcome(&self) -> CriticOutcome {
        outcome_of(&self.report)
    }

    /// `loudness` and `true_peak` where they were measured, and `seconds`.
    pub fn measures(&self) -> Vec<(&'static str, f64)> {
        let mut measures = Vec::new();
        if let Some(loudness) = self.loudness {
            measures.push(("loudness", loudness));
        }
        if let Some(peak) = self.true_peak {
            measures.push(("true_peak", peak));
        }
        measures.push(("seconds", self.seconds));
        measures
    }

    /// One line per finding for a `critic` event: `fail` or `report`, the rule, the message.
    pub fn finding_lines(&self) -> Vec<String> {
        lines_of(&self.report)
    }
}

/// Measures a sound's level ([`crate::loudness`]) and checks it against the level rules that
/// apply to `target`: `sound.loudness`, the quietest and loudest its integrated loudness may
/// be, and `sound.max_true_peak`, the highest its true peak may reach (`DECISIONS.md`,
/// 2026-11-11, "Track G, M15 figure-ground, exemplars, the style critic and audio"). A
/// tolerance widens its rule by that much. A rule with no value yet reports the measure, and a
/// silent sound isn't measured and says so.
///
/// Errors: a place or class the bible doesn't have.
pub fn level_report(
    bible: &Bible,
    target: &Target<'_>,
    sound: &Sound,
) -> Result<LevelReading, String> {
    let loudness = integrated(sound);
    let peak = true_peak(sound);
    let mut findings: Vec<Finding> = Vec::new();
    let mut add = |field: Field, rule: &Rule, outcome: Outcome, message: String| {
        findings.push(Finding {
            rule: field.path(),
            line: rule.record.line,
            outcome,
            message,
        })
    };
    let silent = |key: &str, rule: &Rule| {
        let pending = if rule.value.is_none() {
            " is pending, and"
        } else {
            ""
        };
        format!("`{key}`{pending} wasn't measured: the sound is silent")
    };

    if let Some(found) = bible.resolve(Field::Loudness, target)? {
        let field = Field::Loudness;
        let rule = found.rule;
        let key = field.path();
        let (tolerance, tolerance_text) = tolerance(rule);
        match (loudness, &rule.value) {
            (None, _) => add(field, rule, Outcome::Report, silent(&key, rule)),
            (Some(lufs), Some(Value::Range(from, to))) => {
                let side = if lufs < *from - tolerance {
                    Some("below")
                } else if lufs > *to + tolerance {
                    Some("above")
                } else {
                    None
                };
                if let Some(side) = side {
                    add(
                        field,
                        rule,
                        outcome(&rule.record),
                        format!(
                            "loudness is {lufs:.1} LUFS, {side} `{key}`, {from:.1} to {to:.1}{tolerance_text}"
                        ),
                    );
                }
            }
            (Some(lufs), None) => add(
                field,
                rule,
                Outcome::Report,
                format!("`{key}` is pending: this sound measures {lufs:.1} LUFS"),
            ),
            _ => {}
        }
    }

    if let Some(found) = bible.resolve(Field::MaxTruePeak, target)? {
        let field = Field::MaxTruePeak;
        let rule = found.rule;
        let key = field.path();
        let (tolerance, tolerance_text) = tolerance(rule);
        match (peak, &rule.value) {
            (None, _) => add(field, rule, Outcome::Report, silent(&key, rule)),
            (Some(db), Some(Value::Number(most))) if db > *most + tolerance => add(
                field,
                rule,
                outcome(&rule.record),
                format!(
                    "true peak reaches {db:.1} dB TP, above `{key}`, {most:.1}{tolerance_text}"
                ),
            ),
            (Some(db), None) => add(
                field,
                rule,
                Outcome::Report,
                format!("`{key}` is pending: this sound peaks at {db:.1} dB TP"),
            ),
            _ => {}
        }
    }

    // Stable, so one rule's findings keep their order.
    findings.sort_by_key(|finding| finding.line);
    Ok(LevelReading {
        loudness,
        true_peak: peak,
        seconds: sound.seconds(),
        report: Report { findings },
    })
}
