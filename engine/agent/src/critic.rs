//! The pixel critics (track G, M15 wave 2): what an image measures against the bible's palette
//! rules, and which of those rules it breaks.
//!
//! Decided in `DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q23 (which
//! critics), Q24 (ΔEOK) and Q28 (each pixel counts by its alpha); 2026-11-11, "Track G, M15 the
//! pixel critics" (the lightness range and the chroma ceiling leave out the extreme 1%; the
//! alpha-halo critic is its own step). Only an approved rule can fail an image; a proposed or
//! pending one reports (2026-11-09, "Track G, M15 style bible, wave 1").
//!
//! An image here is RGBA8 bytes with straight alpha, as a PNG holds them. Nothing in this module
//! needs the image's width or height.

use crate::bible::{Bible, Field, Metric, Rule, Srgb8, Value};
use crate::check::{Finding, Outcome, Report, outcome};
use crate::color::Oklab;
use crate::layers::Target;
use crate::provenance::CriticOutcome;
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
        if self.report.failed() {
            CriticOutcome::Fail
        } else if self.report.findings.is_empty() {
            CriticOutcome::Pass
        } else {
            CriticOutcome::Report
        }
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
        self.report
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
        match rule.value {
            // A yes/no rule takes no tolerance: any at all counts.
            Some(Value::Flag(true)) if share > 0.0 => add(
                field,
                rule,
                outcome(&rule.record),
                format!("{percent:.2}% of the image is {name}, which `{key}` rules out"),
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
