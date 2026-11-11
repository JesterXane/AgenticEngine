//! The calibration report's arithmetic (track G, M15 wave 2): what a rule's number would be if
//! it were set from the images the owner approved, and how such a number is written into a
//! bible as a `proposed` rule.
//!
//! Decided in `DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q29 (the
//! envelope: the worst value among the owner's approved images, written as `proposed` rules for
//! the owner to approve), and 2026-11-11, "Track G, M15 the calibration report" (per asset
//! class; the tool rewrites the rule lines; nothing becomes approved by itself).
//!
//! This module reads no files. xtask gathers the samples from the provenance logs and writes
//! the bible.

use crate::bible::{Bible, Field, Status, Value};
use crate::doc;
use crate::layers::{Layer, Target};

/// One approved image as the critics measured it: its name, its asset class, its size, and the
/// measures by the keys the critics' events use (`lightness_low`, `chroma_high`, `fill` ...).
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub name: String,
    pub class: String,
    /// The image's width and height, where known.
    pub size: Option<(u32, u32)>,
    pub measures: Vec<(String, f64)>,
}

impl Sample {
    /// One of its measures, if it has it.
    pub fn get(&self, key: &str) -> Option<f64> {
        self.measures
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| *value)
    }
}

/// What a rule would be if it were set from a group of samples.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub field: Field,
    pub value: Value,
    pub tolerance: Option<f64>,
    /// How many samples it rests on: those that had the measure.
    pub from: usize,
}

/// `x` rounded down to a number of decimals, with a hair's allowance so that a value already
/// written to those decimals stays itself.
fn down(x: f64, decimals: u32) -> f64 {
    let scale = f64::from(10u32.pow(decimals));
    (x * scale + 1e-9).floor() / scale
}

/// `x` rounded up to a number of decimals, with the same allowance.
fn up(x: f64, decimals: u32) -> f64 {
    let scale = f64::from(10u32.pow(decimals));
    (x * scale - 1e-9).ceil() / scale
}

/// The least and the most of one measure over the samples that have it, and how many do.
fn spread(samples: &[&Sample], key: &str) -> Option<(f64, f64, usize)> {
    let values: Vec<f64> = samples.iter().filter_map(|s| s.get(key)).collect();
    let least = values.iter().copied().reduce(f64::min)?;
    let most = values.iter().copied().reduce(f64::max)?;
    Some((least, most, values.len()))
}

/// The envelope of a group of samples: for each rule that images can set, the widest value any
/// of them measured, rounded outward so that every one of them is inside it. Ranges and
/// ceilings are rounded to three decimals and shares to four. In rule order; a rule none of
/// the samples was measured for is left out.
///
/// - `lightness_range`: from the lowest low to the highest high.
/// - `max_chroma`: the highest.
/// - `no_pure_black` and `no_pure_white`: the rule stays `true`, with the largest share seen as
///   its tolerance (none where no sample had any).
/// - `figure_ground`: the least any of them stood from its backdrop in average lightness,
///   rounded down.
/// - `canvas`: the samples' size, if they all share one.
/// - `feet_line`: the middle of where the shapes stood, with half the spread as its tolerance.
/// - `silhouette_fill`: from the least to the most.
/// - `silhouette_overlap`: the most any of them overlapped another.
/// - `loudness`: from the quietest to the loudest, to one decimal. `max_true_peak`: the
///   highest, to one decimal.
///
/// The roundings, and the feet line as a middle and a spread, are the builder's.
pub fn envelope(samples: &[&Sample]) -> Vec<Proposal> {
    let mut out = Vec::new();
    let low = spread(samples, "lightness_low");
    let high = spread(samples, "lightness_high");
    if let (Some((least, _, from)), Some((_, most, _))) = (low, high) {
        out.push(Proposal {
            field: Field::LightnessRange,
            value: Value::Range(down(least, 3), up(most, 3)),
            tolerance: None,
            from,
        });
    }
    if let Some((_, most, from)) = spread(samples, "chroma_high") {
        out.push(Proposal {
            field: Field::MaxChroma,
            value: Value::Number(up(most, 3)),
            tolerance: None,
            from,
        });
    }
    for (field, key) in [
        (Field::NoPureBlack, "pure_black"),
        (Field::NoPureWhite, "pure_white"),
    ] {
        if let Some((_, most, from)) = spread(samples, key) {
            out.push(Proposal {
                field,
                value: Value::Flag(true),
                tolerance: (most > 0.0).then(|| up(most, 4)),
                from,
            });
        }
    }
    if let Some((least, _, from)) = spread(samples, "difference") {
        out.push(Proposal {
            field: Field::FigureGround,
            value: Value::Number(down(least, 3)),
            tolerance: None,
            from,
        });
    }
    let sizes: Vec<(u32, u32)> = samples.iter().filter_map(|s| s.size).collect();
    if let Some(first) = sizes.first()
        && sizes.iter().all(|size| size == first)
    {
        out.push(Proposal {
            field: Field::Canvas,
            value: Value::Size(first.0, first.1),
            tolerance: None,
            from: sizes.len(),
        });
    }
    if let Some((least, most, from)) = spread(samples, "feet_line") {
        let middle = ((least + most) / 2.0 + 0.5).floor();
        let reach = (middle - least).max(most - middle).ceil();
        out.push(Proposal {
            field: Field::FeetLine,
            value: Value::Count(middle as i64),
            tolerance: (reach > 0.0).then_some(reach),
            from,
        });
    }
    if let Some((least, most, from)) = spread(samples, "fill") {
        out.push(Proposal {
            field: Field::SilhouetteFill,
            value: Value::Range(down(least, 3), up(most, 3)),
            tolerance: None,
            from,
        });
    }
    if let Some((_, most, from)) = spread(samples, "overlap") {
        out.push(Proposal {
            field: Field::SilhouetteOverlap,
            value: Value::Number(up(most, 3)),
            tolerance: None,
            from,
        });
    }
    if let Some((least, most, from)) = spread(samples, "loudness") {
        out.push(Proposal {
            field: Field::Loudness,
            value: Value::Range(down(least, 1), up(most, 1)),
            tolerance: None,
            from,
        });
    }
    if let Some((_, most, from)) = spread(samples, "true_peak") {
        out.push(Proposal {
            field: Field::MaxTruePeak,
            value: Value::Number(up(most, 1)),
            tolerance: None,
            from,
        });
    }
    out
}

/// The check level a proposed rule is written with: what the critic that measures it is.
fn check_of(field: Field) -> &'static str {
    match field {
        Field::Canvas => "exact",
        Field::Loudness | Field::MaxTruePeak => "sound",
        Field::Near
        | Field::ShareWithin
        | Field::LightnessRange
        | Field::MaxChroma
        | Field::NoPureBlack
        | Field::NoPureWhite
        | Field::FigureGround => "pixel",
        _ => "geometry",
    }
}

impl Proposal {
    /// Whether a sample is inside the proposal: none if the sample has no such measure.
    pub fn admits(&self, sample: &Sample) -> Option<bool> {
        let tolerance = self.tolerance.unwrap_or(0.0);
        match (self.field, &self.value) {
            (Field::LightnessRange, Value::Range(from, to)) => {
                Some(sample.get("lightness_low")? >= *from && sample.get("lightness_high")? <= *to)
            }
            (Field::MaxChroma, Value::Number(most)) => Some(sample.get("chroma_high")? <= *most),
            (Field::NoPureBlack, Value::Flag(true)) => Some(sample.get("pure_black")? <= tolerance),
            (Field::NoPureWhite, Value::Flag(true)) => Some(sample.get("pure_white")? <= tolerance),
            (Field::FigureGround, Value::Number(least)) => {
                Some(sample.get("difference")? >= *least)
            }
            (Field::Canvas, Value::Size(width, height)) => Some(sample.size? == (*width, *height)),
            (Field::FeetLine, Value::Count(line)) => {
                Some((sample.get("feet_line")? - *line as f64).abs() <= tolerance)
            }
            (Field::SilhouetteFill, Value::Range(from, to)) => {
                let fill = sample.get("fill")?;
                Some(fill >= *from && fill <= *to)
            }
            (Field::Loudness, Value::Range(from, to)) => {
                let lufs = sample.get("loudness")?;
                Some(lufs >= *from && lufs <= *to)
            }
            (Field::MaxTruePeak, Value::Number(most)) => Some(sample.get("true_peak")? <= *most),
            (Field::SilhouetteOverlap, Value::Number(most)) => {
                Some(sample.get("overlap")? <= *most)
            }
            _ => None,
        }
    }

    /// The proposal in words, for the report.
    pub fn says(&self) -> String {
        if self.field == Field::FigureGround
            && let Value::Number(least) = &self.value
        {
            return format!("at least {least:.3} apart");
        }
        match (self.field, &self.value) {
            (Field::Loudness, Value::Range(from, to)) => {
                return format!("{from:.1} to {to:.1} LUFS");
            }
            (Field::MaxTruePeak, Value::Number(most)) => {
                return format!("at most {most:.1} dB TP");
            }
            _ => {}
        }
        match (&self.value, self.tolerance) {
            (Value::Range(from, to), _) => format!("{from:.3} to {to:.3}"),
            (Value::Number(number), _) => format!("{number:.3}"),
            (Value::Flag(_), Some(share)) => {
                format!("none, but for up to {:.2}% of the image", share * 100.0)
            }
            (Value::Flag(_), None) => "none".to_owned(),
            (Value::Size(width, height), _) => format!("{width} by {height}"),
            (Value::Count(line), Some(reach)) => {
                format!("{line} pixels down, give or take {reach:.0}")
            }
            (Value::Count(line), None) => format!("{line} pixels down"),
            (Value::Color(_) | Value::Colors(_), _) => String::new(),
        }
    }

    /// The proposal as a rule's line for a bible: `proposed`, with its check level and
    /// `rationale` saying where the number came from.
    pub fn line(&self, rationale: &str) -> String {
        let value = match &self.value {
            Value::Range(from, to) => format!("[{from:?}, {to:?}]"),
            Value::Number(number) => format!("{number:?}"),
            Value::Flag(flag) => format!("{flag}"),
            Value::Size(width, height) => format!("[{width}, {height}]"),
            Value::Count(count) => format!("{count}"),
            Value::Color(_) | Value::Colors(_) => String::new(),
        };
        let tolerance = self
            .tolerance
            .map(|t| format!(", tolerance = {t:?}"))
            .unwrap_or_default();
        format!(
            "{} = {{ value = {value}{tolerance}, status = \"proposed\", check = \"{}\", rationale = {} }}",
            self.field.key(),
            check_of(self.field),
            doc::quote(rationale)
        )
    }
}

/// Writes one asset class's rule lines into a bible's text, each `(field, line)` as
/// [`Proposal::line`] gives it, and returns the new text with notes on anything left alone.
///
/// A rule goes in the class's own table for its domain, `[classes.<class>.palette]` or
/// `[classes.<class>.characters]`. Where the table is there, a line for the same rule is
/// replaced and a new rule is added at the table's end; where it isn't, the table is added at
/// the end of the file. Nothing else in the text changes, and its line endings are kept.
///
/// A rule the class already has as `approved` is left as it is, with a note: only the owner
/// changes an approved rule. A rule written as its own table (`[classes.<class>.palette.<rule>]`)
/// is left too, with a note.
///
/// Errors: a class the bible doesn't have, a bible that doesn't read, and a result that
/// wouldn't read (in which case nothing should be written).
pub fn write_class_rules(
    bible: &str,
    class: &str,
    rules: &[(Field, String)],
) -> Result<(String, Vec<String>), String> {
    let parsed = Bible::parse(bible).map_err(|e| e.to_string())?;
    if parsed.class(class).is_none() {
        return Err(format!("the bible has no class `{class}`"));
    }
    let ending = if bible.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = bible.lines().map(str::to_owned).collect();
    let mut notes = Vec::new();
    let target = Target {
        class: Some(class),
        ..Target::default()
    };
    for (field, line) in rules {
        let path = field.path();
        let (domain, key) = path.split_once('.').unwrap_or(("", &path));
        let held = parsed.resolve(*field, &target)?;
        let approved_here = held.is_some_and(|found| {
            matches!(found.layer, Layer::Class(_)) && found.rule.record.status == Status::Approved
        });
        if approved_here {
            notes.push(format!(
                "`classes.{class}.{path}` is approved, so it was left as it is"
            ));
            continue;
        }
        let own_table = format!("[classes.{class}.{domain}.{key}]");
        if lines.iter().any(|l| l.trim() == own_table) {
            notes.push(format!(
                "`classes.{class}.{path}` is written as its own table, so it was left as it is"
            ));
            continue;
        }
        let header = format!("[classes.{class}.{domain}]");
        match lines.iter().position(|l| l.trim() == header) {
            None => {
                if lines.last().is_some_and(|last| !last.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(header);
                lines.push(line.clone());
            }
            Some(at) => {
                // The table runs to the next table's header or the end of the file.
                let end = lines[at + 1..]
                    .iter()
                    .position(|l| l.trim_start().starts_with('['))
                    .map_or(lines.len(), |next| at + 1 + next);
                let is_rule = |l: &String| {
                    l.trim_start()
                        .strip_prefix(key)
                        .is_some_and(|rest| rest.trim_start().starts_with('='))
                };
                match lines[at + 1..end].iter().position(is_rule) {
                    Some(found) => lines[at + 1 + found] = line.clone(),
                    None => {
                        // After the table's last line that isn't blank.
                        let last = (at..end)
                            .rev()
                            .find(|i| !lines[*i].trim().is_empty())
                            .unwrap_or(at);
                        lines.insert(last + 1, line.clone());
                    }
                }
            }
        }
    }
    let mut text = lines.join(ending);
    text.push_str(ending);
    Bible::parse(&text)
        .map_err(|e| format!("the bible wouldn't read with these rules written in: {e}"))?;
    Ok((text, notes))
}
