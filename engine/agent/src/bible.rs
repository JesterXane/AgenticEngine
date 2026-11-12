//! The style bible's types (`docs/design/g-style-bible.md`; decided in `DECISIONS.md`,
//! 2026-11-09, "Track G, M15 style bible, wave 1"). The file layout is in `docs/spec/agent.md`.
//!
//! - Domains are typed where a check can exist soon (palette and light, line and shape,
//!   characters, places); motion, sound, and humour and tone hold structured notes; never-do and
//!   subjects hold text rules; UI is reserved.
//! - Every rule is a record of value, tolerance, status, check level, rationale and source.
//! - Colours are sRGB hex; colour rules name their distance metric, ΔEOK by default.

use crate::doc::Table;
use std::collections::BTreeMap;
use std::fmt;

/// The bible format this engine reads.
pub const FORMAT_VERSION: u32 = 1;

/// An sRGB colour, stored as `#rrggbb`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Srgb8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Srgb8 {
    /// `#` and six hex digits, in either case.
    pub fn from_hex(text: &str) -> Result<Srgb8, String> {
        let bad = || format!("`{text}` isn't an sRGB colour written #rrggbb");
        let digits = text.strip_prefix('#').ok_or_else(bad)?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).expect("hex digits");
        Ok(Srgb8 {
            r: byte(0),
            g: byte(2),
            b: byte(4),
        })
    }

    /// `#rrggbb`, lowercase.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// A calendar date, written `YYYY-MM-DD` (as a string: the TOML subset reads no dates).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl Date {
    /// Days since 1970-01-01 as a calendar date (the proleptic Gregorian calendar). The
    /// arithmetic is the well-known days-to-civil conversion. Moved from xtask on 2026-11-12, so
    /// the code-drawn asset helper in engine-testkit can date its records too; xtask's tests of
    /// it check it against dates worked by hand.
    pub fn from_unix_days(days: u64) -> Date {
        let z = days + 719_468;
        let era = z / 146_097;
        let day_of_era = z % 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_index = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_index + 2) / 5 + 1;
        let month = if month_index < 10 {
            month_index + 3
        } else {
            month_index - 9
        };
        let year = year_of_era + era * 400 + u64::from(month <= 2);
        Date {
            year: u16::try_from(year).unwrap_or(u16::MAX),
            month: u8::try_from(month).unwrap_or(1),
            day: u8::try_from(day).unwrap_or(1),
        }
    }

    /// Today's date in UTC, from the system clock.
    pub fn today() -> Date {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        Date::from_unix_days(seconds / 86_400)
    }

    pub fn parse(text: &str) -> Result<Date, String> {
        let bad = || format!("`{text}` isn't a date written YYYY-MM-DD");
        let b = text.as_bytes();
        if b.len() != 10
            || b[4] != b'-'
            || b[7] != b'-'
            || ![0, 1, 2, 3, 5, 6, 8, 9]
                .iter()
                .all(|&i| b[i].is_ascii_digit())
        {
            return Err(bad());
        }
        let year: u16 = text[0..4].parse().map_err(|_| bad())?;
        let month: u8 = text[5..7].parse().map_err(|_| bad())?;
        let day: u8 = text[8..10].parse().map_err(|_| bad())?;
        let leap =
            (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return Err(format!("`{text}` has no month {month}")),
        };
        if day == 0 || day > days {
            return Err(format!("`{text}` has no day {day}"));
        }
        Ok(Date { year, month, day })
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Generates a name table for a fieldless enum.
macro_rules! names {
    ($ty:ident { $($variant:ident => $name:literal),+ $(,)? }) => {
        impl $ty {
            pub const ALL: &'static [$ty] = &[$($ty::$variant),+];

            pub fn name(self) -> &'static str {
                match self {
                    $($ty::$variant => $name),+
                }
            }

            pub fn from_name(name: &str) -> Option<$ty> {
                match name {
                    $($name => Some($ty::$variant),)+
                    _ => None,
                }
            }

            /// The names, for error messages.
            pub fn names() -> String {
                [$($name),+].join(", ")
            }
        }
    };
}

/// A rule's status (M15-Q10 A). Agents write only `proposed` (or `pending`, a rule whose
/// threshold waits on the owner); only `approved` rules, each citing a `DECISIONS.md` row, can
/// fail a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Status {
    Proposed,
    Approved,
    Pending,
}

names!(Status {
    Proposed => "proposed",
    Approved => "approved",
    Pending => "pending",
});

/// How a rule is checked (M15-Q2 C and the check-level table in Q5), which tells wave 2 which
/// critic owns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Check {
    /// An exact value: palette membership, canvas size, a frame count.
    Exact,
    /// A measure over an image's pixels.
    Pixel,
    /// A measure of shape: silhouettes, line weight.
    Geometry,
    /// A measure over a sound's samples: its level.
    Sound,
    /// A model critic.
    Critic,
    /// The owner's eye.
    Owner,
    /// Briefs, prompts and asset names.
    Text,
}

names!(Check {
    Exact => "exact",
    Pixel => "pixel",
    Geometry => "geometry",
    Sound => "sound",
    Critic => "critic",
    Owner => "owner",
    Text => "text",
});

/// A colour distance (M15-Q6 B).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Metric {
    /// ΔEOK, the Euclidean distance in OKLab (CSS Color 4). The default.
    DeltaEOk,
}

names!(Metric {
    DeltaEOk => "deltaE_ok",
});

/// The looks of the decided per-style palette table (`docs/research/asset-models.md`, section 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Style {
    Pixel,
    Vector,
    HandPainted,
    Rendered3d,
}

names!(Style {
    Pixel => "pixel",
    Vector => "vector",
    HandPainted => "hand_painted",
    Rendered3d => "rendered_3d",
});

/// The bible's domains (M15-Q1 C).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Domain {
    /// Palette and light.
    Palette,
    /// Line and shape.
    LineShape,
    Characters,
    /// Colour scripts per place, and the place layer.
    Places,
    /// Structured notes until M6 gives them a measure.
    Motion,
    /// Structured notes until M3 gives them a measure.
    Sound,
    /// Humour and tone: structured notes.
    HumorTone,
    /// Text rules and notes.
    NeverDo,
    /// Sensitive portrayal: text rules and notes, each with a source.
    Subjects,
    /// Reserved: nothing in it is decided yet.
    Ui,
}

names!(Domain {
    Palette => "palette",
    LineShape => "line_shape",
    Characters => "characters",
    Places => "places",
    Motion => "motion",
    Sound => "sound",
    HumorTone => "humor_tone",
    NeverDo => "never_do",
    Subjects => "subjects",
    Ui => "ui",
});

impl Domain {
    /// Whether the domain holds `[[<domain>.note]]` entries.
    pub fn has_notes(self) -> bool {
        !matches!(self, Domain::Places | Domain::Ui)
    }

    /// Whether the domain holds `[[<domain>.rule]]` text rules.
    pub fn has_text_rules(self) -> bool {
        matches!(self, Domain::NeverDo | Domain::Subjects)
    }
}

/// The kinds of text the text checker reads (M15-Q5 D).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextKind {
    Brief,
    Prompt,
    AssetName,
}

names!(TextKind {
    Brief => "brief",
    Prompt => "prompt",
    AssetName => "asset-name",
});

/// What a rule's value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A number from 0 to 1.
    Fraction,
    /// A number of at least 0.
    NonNegative,
    /// A colour distance of at least 0, in the rule's metric.
    Distance,
    /// `[low, high]`, each from 0 to 1.
    UnitRange,
    /// `[low, high]`, each at least 0.
    NonNegativeRange,
    /// `true` or `false`.
    Flag,
    /// An integer of at least 0.
    Count,
    /// An integer of at least 1.
    PositiveCount,
    /// Any number, such as a level in decibels.
    AnyNumber,
    /// `[low, high]`, any numbers with the lower first.
    AnyRange,
    /// `[width, height]`, integers of at least 1.
    Size,
    /// `"#rrggbb"`.
    Color,
    /// A non-empty list of `"#rrggbb"`.
    Colors,
}

impl Kind {
    /// Colour rules name a metric.
    pub fn takes_metric(self) -> bool {
        matches!(self, Kind::Distance | Kind::Color | Kind::Colors)
    }
}

/// The typed rules of the palette, line-and-shape and characters domains. Each may be set
/// globally, per place, per asset class, and overridden per asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    /// The distance within which a pixel counts as on the palette or colour script.
    Near,
    /// The share of pixels within `near` of the palette or colour script.
    ShareWithin,
    /// OKLab lightness, low and high (the value key and range).
    LightnessRange,
    /// The OKLCh chroma ceiling.
    MaxChroma,
    NoPureBlack,
    NoPureWhite,
    /// The least difference in average OKLab lightness between an asset's shape and its place's
    /// backdrop (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q26, and
    /// 2026-11-11, "Track G, M15 figure-ground, exemplars, the style critic and audio").
    FigureGround,
    /// Line width in pixels, low and high.
    LineWeight,
    /// A character's canvas in pixels.
    Canvas,
    /// Where a character's feet sit, in pixels down from the canvas top.
    FeetLine,
    /// The height in pixels at which a silhouette must still read.
    ThumbnailHeight,
    /// The share of a silhouette's bounding box its alpha fills, low and high.
    SilhouetteFill,
    /// The most two characters' normalized silhouettes may overlap (IoU).
    SilhouetteOverlap,
    /// A sound's integrated loudness in LUFS, quietest and loudest allowed (`DECISIONS.md`,
    /// 2026-11-11, "Track G, M15 figure-ground, exemplars, the style critic and audio").
    Loudness,
    /// The highest a sound's true peak may reach, in dB TP.
    MaxTruePeak,
}

impl Field {
    pub const ALL: &'static [Field] = &[
        Field::Near,
        Field::ShareWithin,
        Field::LightnessRange,
        Field::MaxChroma,
        Field::NoPureBlack,
        Field::NoPureWhite,
        Field::FigureGround,
        Field::LineWeight,
        Field::Canvas,
        Field::FeetLine,
        Field::ThumbnailHeight,
        Field::SilhouetteFill,
        Field::SilhouetteOverlap,
        Field::Loudness,
        Field::MaxTruePeak,
    ];

    /// The key in its domain's table.
    pub fn key(self) -> &'static str {
        match self {
            Field::Near => "near",
            Field::ShareWithin => "share_within",
            Field::LightnessRange => "lightness_range",
            Field::MaxChroma => "max_chroma",
            Field::NoPureBlack => "no_pure_black",
            Field::NoPureWhite => "no_pure_white",
            Field::FigureGround => "figure_ground",
            Field::LineWeight => "line_weight",
            Field::Canvas => "canvas",
            Field::FeetLine => "feet_line",
            Field::ThumbnailHeight => "thumbnail_height",
            Field::SilhouetteFill => "silhouette_fill",
            Field::SilhouetteOverlap => "silhouette_overlap",
            Field::Loudness => "loudness",
            Field::MaxTruePeak => "max_true_peak",
        }
    }

    pub fn domain(self) -> Domain {
        match self {
            Field::Near
            | Field::ShareWithin
            | Field::LightnessRange
            | Field::MaxChroma
            | Field::NoPureBlack
            | Field::NoPureWhite
            | Field::FigureGround => Domain::Palette,
            Field::LineWeight => Domain::LineShape,
            Field::Canvas
            | Field::FeetLine
            | Field::ThumbnailHeight
            | Field::SilhouetteFill
            | Field::SilhouetteOverlap => Domain::Characters,
            Field::Loudness | Field::MaxTruePeak => Domain::Sound,
        }
    }

    pub fn kind(self) -> Kind {
        match self {
            Field::Near => Kind::Distance,
            Field::ShareWithin | Field::SilhouetteOverlap | Field::FigureGround => Kind::Fraction,
            Field::LightnessRange | Field::SilhouetteFill => Kind::UnitRange,
            Field::MaxChroma => Kind::NonNegative,
            Field::NoPureBlack | Field::NoPureWhite => Kind::Flag,
            Field::LineWeight => Kind::NonNegativeRange,
            Field::Canvas => Kind::Size,
            Field::FeetLine => Kind::Count,
            Field::ThumbnailHeight => Kind::PositiveCount,
            Field::Loudness => Kind::AnyRange,
            Field::MaxTruePeak => Kind::AnyNumber,
        }
    }

    pub fn from_key(domain: Domain, key: &str) -> Option<Field> {
        Field::ALL
            .iter()
            .copied()
            .find(|f| f.domain() == domain && f.key() == key)
    }

    /// `<domain>.<key>`, as overrides name it.
    pub fn path(self) -> String {
        format!("{}.{}", self.domain().name(), self.key())
    }

    /// The fields of `domain`.
    pub fn of(domain: Domain) -> impl Iterator<Item = Field> {
        Field::ALL
            .iter()
            .copied()
            .filter(move |f| f.domain() == domain)
    }
}

/// A rule's value, of its field's [`Kind`].
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Range(f64, f64),
    Flag(bool),
    Count(i64),
    Size(u32, u32),
    Color(Srgb8),
    Colors(Vec<Srgb8>),
}

/// The approval an `approved` rule cites: a `DECISIONS.md` row's date and its title words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub decided: Date,
    pub decision: String,
}

/// What every rule carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: String,
    pub status: Status,
    pub check: Check,
    /// Set only on approved rules; an approved rule without one fails validation.
    pub approval: Option<Approval>,
    pub rationale: String,
    pub source: String,
    /// The line the rule starts on.
    pub line: usize,
}

/// A typed rule: a field, a colour, or a place's colour script.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub record: Record,
    /// `None` only while pending.
    pub value: Option<Value>,
    pub tolerance: Option<f64>,
    /// Set on colour rules (ΔEOK unless the file names another), `None` on the rest.
    pub metric: Option<Metric>,
}

/// A rule with no measure yet: an id, text, status and source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub domain: Domain,
    pub record: Record,
    pub text: String,
}

/// A term the text checker looks for, case-folded. Plurals and other forms match only when
/// listed.
/// - Without punctuation, it is one or more words, matched whole and in a row: "war whooping"
///   matches "War-whooping" but not "warwhooping".
/// - With punctuation (any character neither a letter, a digit nor whitespace), it matches only
///   with that punctuation (the owner, Nov 9): "How!" matches "How!" but not "how". Whitespace
///   in it matches any run of whitespace, and a letter or digit at either end must not touch
///   another, so "How!" doesn't match "somehow!".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub text: String,
    words: Vec<String>,
    /// The folded text ([`fold`]), set when the term has punctuation.
    punctuated: Option<String>,
}

fn is_punctuation(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace()
}

impl Term {
    pub fn new(text: &str) -> Result<Term, String> {
        let words = words(text);
        if words.is_empty() {
            return Err(format!("the term `{text}` has no letters or digits"));
        }
        Ok(Term {
            text: text.to_string(),
            words,
            punctuated: text.contains(is_punctuation).then(|| fold(text)),
        })
    }

    pub fn words(&self) -> &[String] {
        &self.words
    }

    pub fn is_punctuated(&self) -> bool {
        self.punctuated.is_some()
    }

    /// Whether the term appears in a text whose [`words`] are `words` and whose [`fold`] is
    /// `folded`.
    pub fn found_in(&self, words: &[String], folded: &str) -> bool {
        let Some(term) = &self.punctuated else {
            let w = &self.words;
            return words.windows(w.len()).any(|window| window == w.as_slice());
        };
        let first = term.chars().next().is_some_and(char::is_alphanumeric);
        let last = term.chars().last().is_some_and(char::is_alphanumeric);
        folded.match_indices(term.as_str()).any(|(at, _)| {
            let before = folded[..at].chars().last();
            let after = folded[at + term.len()..].chars().next();
            !(first && before.is_some_and(char::is_alphanumeric))
                && !(last && after.is_some_and(char::is_alphanumeric))
        })
    }
}

/// The words of `text`: runs of letters and digits, lowercased. Everything else separates.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// `text` lowercased, with each run of whitespace made one space and the ends trimmed: what a
/// punctuated term is matched against.
pub fn fold(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A text rule of the never-do or subjects domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRule {
    pub domain: Domain,
    pub record: Record,
    pub applies_to: Vec<TextKind>,
    /// Terms that must not appear.
    pub forbid: Vec<Term>,
    /// Terms whose appearance needs a cited source.
    pub cite_when: Vec<Term>,
    /// The asset classes a subjects rule covers whatever a recipe's wording (`DECISIONS.md`,
    /// 2026-11-11, "Track G, M15 sensitive subjects on the contact sheet"). Empty for a rule
    /// that goes by words alone, and always for a never-do rule.
    pub classes: Vec<String>,
}

/// A work that must never be named in a brief, prompt or asset name: a reference game or a
/// living artist (M15-Q12 B).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForbiddenWork {
    pub record: Record,
    pub names: Vec<Term>,
}

/// An owner-chosen exemplar image (M15-Q12 B). The images live on the owner's 5090 machine, so
/// only the list's format is checked, never the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exemplar {
    pub path: String,
    /// 64 lowercase hex digits.
    pub sha256: String,
    pub role: String,
    pub owner_date: Date,
    pub line: usize,
}

/// A place: its colour script and its layer of typed rules.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: String,
    /// The recipe whose kept masters are this place's backdrop, which the figure-ground rule
    /// measures assets of the place against. None if the place names none.
    pub backdrop: Option<String>,
    pub script: Option<Rule>,
    pub rules: BTreeMap<Field, Rule>,
    pub line: usize,
}

/// An asset class: its style and its layer of typed rules.
#[derive(Clone, Debug, PartialEq)]
pub struct Class {
    pub id: String,
    pub style: Style,
    pub rules: BTreeMap<Field, Rule>,
    pub line: usize,
}

/// A per-asset override of one typed rule, with its reason for the log.
#[derive(Clone, Debug, PartialEq)]
pub struct Override {
    pub asset: String,
    pub field: Field,
    pub reason: String,
    pub rule: Rule,
}

/// A style bible, read with [`Bible::parse`].
#[derive(Clone, Debug, PartialEq)]
pub struct Bible {
    pub(crate) name: String,
    pub(crate) styles: Vec<Style>,
    pub(crate) rules: BTreeMap<Field, Rule>,
    pub(crate) colors: Vec<Rule>,
    pub(crate) notes: Vec<Note>,
    pub(crate) text_rules: Vec<TextRule>,
    pub(crate) forbidden_works: Vec<ForbiddenWork>,
    pub(crate) places: BTreeMap<String, Place>,
    pub(crate) classes: BTreeMap<String, Class>,
    pub(crate) overrides: Vec<Override>,
    pub(crate) exemplars: Vec<Exemplar>,
    pub(crate) hash: u64,
}

impl Bible {
    /// Reads a bible. Errors name their line: a wrong format version, an unknown key, a value
    /// of the wrong kind or out of range, a missing status or check level, a repeated id.
    pub fn parse(text: &str) -> Result<Bible, crate::Error> {
        let doc = crate::doc::parse(text)?;
        crate::load::bible(&doc)
    }

    /// Reads a bible from an already parsed document.
    pub fn from_doc(doc: &Table) -> Result<Bible, crate::Error> {
        crate::load::bible(doc)
    }

    pub fn format(&self) -> u32 {
        FORMAT_VERSION
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn styles(&self) -> &[Style] {
        &self.styles
    }

    /// The xxh3-64 of the file's canonical form ([`crate::doc::canonical`]), for provenance.
    pub fn content_hash(&self) -> u64 {
        self.hash
    }

    /// A field's global rule.
    pub fn rule(&self, field: Field) -> Option<&Rule> {
        self.rules.get(&field)
    }

    /// The named palette colours, in file order.
    pub fn colors(&self) -> &[Rule] {
        &self.colors
    }

    /// A named palette colour.
    pub fn color(&self, id: &str) -> Option<Srgb8> {
        self.colors
            .iter()
            .find(|c| c.record.id == id)
            .and_then(|c| match c.value {
                Some(Value::Color(color)) => Some(color),
                _ => None,
            })
    }

    /// Structured notes, by domain and then file order.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Text rules, never-do then subjects, each in file order.
    pub fn text_rules(&self) -> &[TextRule] {
        &self.text_rules
    }

    pub fn forbidden_works(&self) -> &[ForbiddenWork] {
        &self.forbidden_works
    }

    pub fn places(&self) -> &BTreeMap<String, Place> {
        &self.places
    }

    pub fn place(&self, id: &str) -> Option<&Place> {
        self.places.get(id)
    }

    pub fn classes(&self) -> &BTreeMap<String, Class> {
        &self.classes
    }

    pub fn class(&self, id: &str) -> Option<&Class> {
        self.classes.get(id)
    }

    pub fn overrides(&self) -> &[Override] {
        &self.overrides
    }

    pub fn exemplars(&self) -> &[Exemplar] {
        &self.exemplars
    }

    /// Every rule's record with its key (`palette.max_chroma`, `places.cistern.script`,
    /// `subjects.no-tepees`, ...), in line order.
    pub fn each_record(&self, mut f: impl FnMut(&str, &Record)) {
        let mut all: Vec<(String, &Record)> = Vec::new();
        for (field, rule) in &self.rules {
            all.push((field.path(), &rule.record));
        }
        for rule in &self.colors {
            all.push((format!("palette.{}", rule.record.id), &rule.record));
        }
        for note in &self.notes {
            all.push((
                format!("{}.{}", note.domain.name(), note.record.id),
                &note.record,
            ));
        }
        for rule in &self.text_rules {
            all.push((
                format!("{}.{}", rule.domain.name(), rule.record.id),
                &rule.record,
            ));
        }
        for work in &self.forbidden_works {
            all.push((format!("forbidden_work.{}", work.record.id), &work.record));
        }
        for (id, place) in &self.places {
            if let Some(script) = &place.script {
                all.push((format!("places.{id}.script"), &script.record));
            }
            for (field, rule) in &place.rules {
                all.push((format!("places.{id}.{}", field.path()), &rule.record));
            }
        }
        for (id, class) in &self.classes {
            for (field, rule) in &class.rules {
                all.push((format!("classes.{id}.{}", field.path()), &rule.record));
            }
        }
        for o in &self.overrides {
            all.push((
                format!("override.{}.{}", o.asset, o.field.path()),
                &o.rule.record,
            ));
        }
        all.sort_by_key(|(_, record)| record.line);
        for (key, record) in all {
            f(&key, record);
        }
    }
}
