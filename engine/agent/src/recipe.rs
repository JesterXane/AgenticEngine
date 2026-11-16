//! Recipes (M15 wave 2): the brief for one asset, as data. A recipe says what to make, by which
//! route (a model or code), with which seed, and where it sits in the style bible, so the bible's
//! rules for its class and place are resolved for it and never copied in.
//!
//! Decided in `DECISIONS.md`, 2026-11-10: "Track G wave 2, M15 the asset pipeline" (Q14 to Q16)
//! and "Track G, M15 recipes". One file per asset, `<id>.recipe.toml`, in the TOML subset [`doc`]
//! reads. Every key is read or rejected: an unknown key is an error that names its line.
//!
//! A model recipe names an exported ComfyUI API-format workflow and maps named slots to a node id
//! and an input name in it. The engine never needs to know a node's class.

use crate::Error;
use crate::bible::{Bible, Domain, TextKind};
use crate::check::{Outcome, Report, TextItem};
use crate::color::Oklab;
use crate::doc::{self, Entry, Item, Table};
use crate::layers::Target;
use crate::load::{
    Fields, check_id, integer, is_relative_path, is_sha256, number, string, strings, table, text,
};
use engine_core::json::Json;
use std::collections::BTreeMap;

/// The recipe format this engine reads.
pub const FORMAT_VERSION: u32 = 1;

/// How a recipe's file name ends, after its id.
pub const FILE_SUFFIX: &str = ".recipe.toml";

/// What a recipe makes: a picture or a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Audio,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Audio => "audio",
        }
    }
}

/// The fixed names a model recipe's values go by. Each maps to one input of one node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SlotName {
    Prompt,
    Negative,
    /// Filled by the engine for each variant, never by the recipe.
    Seed,
    Width,
    Height,
    Reference,
    /// A sound's length.
    Seconds,
}

impl SlotName {
    /// Every slot, in the order they are read and reported.
    pub const ALL: [SlotName; 7] = [
        SlotName::Prompt,
        SlotName::Negative,
        SlotName::Seed,
        SlotName::Width,
        SlotName::Height,
        SlotName::Reference,
        SlotName::Seconds,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SlotName::Prompt => "prompt",
            SlotName::Negative => "negative",
            SlotName::Seed => "seed",
            SlotName::Width => "width",
            SlotName::Height => "height",
            SlotName::Reference => "reference",
            SlotName::Seconds => "seconds",
        }
    }
}

/// Where a slot's value goes in the workflow: an input of a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    /// The node's id, a key of the workflow.
    pub node: String,
    /// The input's name, a key of the node's `inputs`.
    pub input: String,
}

/// A model recipe's call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// The workflow template's path, relative to the game's art folder, with `/` separators.
    pub workflow: String,
    /// The template's SHA-256, 64 lowercase hex digits.
    pub workflow_sha256: String,
    pub prompt: String,
    pub negative: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// One input image by SHA-256: a bible exemplar, or an earlier asset the owner kept.
    pub reference: Option<String>,
    /// A sound's length in milliseconds, written in the recipe as `seconds`. Only an audio
    /// recipe has one, and it may leave it to its template.
    pub seconds_ms: Option<u32>,
    pub slots: BTreeMap<SlotName, Slot>,
}

/// A value passed to a code recipe's function.
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    List(Vec<Param>),
    /// A table's entries in key order.
    Table(Vec<(String, Param)>),
}

/// A code recipe's call: art drawn in code, rendered at load.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub function: String,
    /// The function's parameters in key order.
    pub params: Vec<(String, Param)>,
}

impl Param {
    /// The value written out: text quoted, a float always with its fraction, a list in
    /// brackets, a table in braces with its keys in order.
    fn text(&self) -> String {
        match self {
            Param::Str(text) => doc::quote(text),
            Param::Int(n) => n.to_string(),
            Param::Float(n) => format!("{n:?}"),
            Param::Bool(flag) => flag.to_string(),
            Param::List(items) => {
                let items: Vec<String> = items.iter().map(Param::text).collect();
                format!("[{}]", items.join(", "))
            }
            Param::Table(entries) => table_text(entries),
        }
    }
}

fn table_text(entries: &[(String, Param)]) -> String {
    if entries.is_empty() {
        return "{}".to_string();
    }
    let entries: Vec<String> = entries
        .iter()
        .map(|(key, value)| format!("{key} = {}", value.text()))
        .collect();
    format!("{{ {} }}", entries.join(", "))
}

impl Code {
    /// The parameters in one written form, keys in order: what a code-drawn render's record
    /// holds beside the function's name.
    pub fn params_text(&self) -> String {
        table_text(&self.params)
    }
}

/// How the asset is made.
#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Model(Model),
    Code(Code),
}

/// A subjects rule a recipe touches, and why: what the contact sheet shows above the recipe's
/// tiles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    /// The rule's key, such as `subjects.plimoth-avoid-list`.
    pub rule: String,
    /// The rule's cited source.
    pub source: String,
    /// The rule's rationale; empty if it gives none.
    pub rationale: String,
    /// Why the recipe touches it: its class, or the word it uses.
    pub why: String,
}

/// What a recipe wants its picture's colours to be (`DECISIONS.md`, 2026-11-15, "Track G, M15: a
/// colour target on a recipe, and contact sheets ranked by it", and "Track G, M15's colour
/// target: the details"): colours in OKLab, how near a pixel must be to one of them, and the share
/// of the subject expected that near. Light and dark colours are listed to cover shading. It ranks
/// a recipe's variants on the contact sheet and never fails one.
#[derive(Clone, Debug, PartialEq)]
pub struct ColourTarget {
    pub colours: Vec<Oklab>,
    /// The OKLab distance (ΔEOK) within which a pixel counts as one of the colours.
    pub near: f64,
    /// The share of the subject expected near the colours, from 0 to 1.
    pub share: f64,
    /// Colours the subject should not have, if the recipe names any.
    pub avoid: Option<Avoid>,
}

/// A colour target's colours to avoid: the colours, their own distance, and the most of the
/// subject allowed near them.
#[derive(Clone, Debug, PartialEq)]
pub struct Avoid {
    pub colours: Vec<Oklab>,
    pub near: f64,
    /// The most of the subject allowed near these colours, from 0 to 1.
    pub share: f64,
}

/// A recipe, read with [`Recipe::parse`].
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub id: String,
    pub kind: Kind,
    /// The bible's asset class.
    pub class: String,
    /// The bible's place, if the asset belongs to one.
    pub place: Option<String>,
    pub brief: String,
    /// The sources the brief and prompts rely on.
    pub citations: Vec<String>,
    pub seed: u64,
    /// The recipe's own GPU-time budget, in place of its class's.
    pub gpu_seconds: Option<u32>,
    pub route: Route,
    /// The colours the picture should have, if the recipe names a target.
    pub colour_target: Option<ColourTarget>,
    hash: u64,
}

/// A whole number from 1 up that fits `u32`.
pub(crate) fn positive(e: &Entry, key: &str) -> Result<u32, Error> {
    u32::try_from(integer(e, key)?)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| {
            Error::at(
                e.line,
                format!("`{key}` must be a whole number from 1 to {}", u32::MAX),
            )
        })
}

fn sha256(e: &Entry, key: &str) -> Result<String, Error> {
    let hash = string(e, key)?;
    if is_sha256(hash) {
        Ok(hash.to_string())
    } else {
        Err(Error::at(
            e.line,
            format!("`{key}` must be 64 lowercase hex digits, not `{hash}`"),
        ))
    }
}

/// An id read from `key`: the class and the place are ids of the bible.
fn id(e: &Entry, key: &str, what: &str) -> Result<String, Error> {
    let id = string(e, key)?;
    check_id(id, e.line, what)?;
    Ok(id.to_string())
}

fn param(item: &Item) -> Param {
    match item {
        Item::Str(s) => Param::Str(s.clone()),
        Item::Int(i) => Param::Int(*i),
        Item::Float(f) => Param::Float(*f),
        Item::Bool(b) => Param::Bool(*b),
        Item::Array(a) => Param::List(a.items.iter().map(|e| param(&e.item)).collect()),
        Item::Table(t) => Param::Table(
            t.iter()
                .map(|(key, e)| (key.to_string(), param(&e.item)))
                .collect(),
        ),
    }
}

/// `[model.slots]`: each slot with the line it was written on.
fn read_slots(e: &Entry) -> Result<Vec<(SlotName, Slot, usize)>, Error> {
    let mut f = Fields::new(table(e, "slots")?, "[model.slots]".into(), e.line);
    let mut slots: Vec<(SlotName, Slot, usize)> = Vec::new();
    for name in SlotName::ALL {
        let Some(entry) = f.take(name.name()) else {
            continue;
        };
        let mut slot = Fields::new(
            table(entry, name.name())?,
            format!("the `{}` slot", name.name()),
            entry.line,
        );
        let node = text(slot.require("node")?, "node")?;
        let input = text(slot.require("input")?, "input")?;
        slot.finish()?;
        if let Some((other, _, _)) = slots
            .iter()
            .find(|(_, s, _)| s.node == node && s.input == input)
        {
            return Err(Error::at(
                entry.line,
                format!(
                    "the `{}` and `{}` slots both set input `{input}` of node \"{node}\"",
                    other.name(),
                    name.name()
                ),
            ));
        }
        slots.push((name, Slot { node, input }, entry.line));
    }
    f.finish()?;
    Ok(slots)
}

fn read_model(e: &Entry) -> Result<Model, Error> {
    let mut f = Fields::new(table(e, "model")?, "[model]".into(), e.line);
    let workflow_entry = f.require("workflow")?;
    let workflow = string(workflow_entry, "workflow")?;
    if !is_relative_path(workflow) || !workflow.ends_with(".json") {
        return Err(Error::at(
            workflow_entry.line,
            format!(
                "the workflow path `{workflow}` must be relative to the art folder, with `/` separators and no `.` or `..` parts, and end in `.json`"
            ),
        ));
    }
    let workflow_sha256 = sha256(f.require("workflow_sha256")?, "workflow_sha256")?;
    let prompt = text(f.require("prompt")?, "prompt")?;
    let negative = f
        .take("negative")
        .map(|e| text(e, "negative"))
        .transpose()?;
    let width = f.take("width").map(|e| positive(e, "width")).transpose()?;
    let height = f
        .take("height")
        .map(|e| positive(e, "height"))
        .transpose()?;
    let reference = f
        .take("reference")
        .map(|e| sha256(e, "reference"))
        .transpose()?;
    let seconds_ms = match f.take("seconds") {
        None => None,
        Some(e) => {
            let seconds = number(e, "seconds")?;
            // Up to a day, which is far past any sound a recipe makes.
            if !(seconds > 0.0 && seconds <= 86_400.0) {
                return Err(Error::at(
                    e.line,
                    format!("`seconds` must be above 0 and at most 86400, not {seconds}"),
                ));
            }
            Some((seconds * 1000.0).round() as u32)
        }
    };
    let slots_entry = f.require("slots")?;
    let slots = read_slots(slots_entry)?;
    f.finish()?;

    let line_of = |name: SlotName| slots.iter().find(|(n, _, _)| *n == name).map(|s| s.2);
    for name in [SlotName::Prompt, SlotName::Seed] {
        if line_of(name).is_none() {
            return Err(Error::at(
                slots_entry.line,
                format!("`[model.slots]` needs `{}`", name.name()),
            ));
        }
    }
    let given = [
        (SlotName::Negative, negative.is_some()),
        (SlotName::Width, width.is_some()),
        (SlotName::Height, height.is_some()),
        (SlotName::Reference, reference.is_some()),
        (SlotName::Seconds, seconds_ms.is_some()),
    ];
    for (name, given) in given {
        let n = name.name();
        match (given, line_of(name)) {
            (true, None) => {
                return Err(Error::at(
                    slots_entry.line,
                    format!("`[model]` gives `{n}`, so `[model.slots]` needs `{n}`"),
                ));
            }
            (false, Some(line)) => {
                return Err(Error::at(
                    line,
                    format!("`[model.slots]` maps `{n}`, but `[model]` gives no `{n}`"),
                ));
            }
            _ => {}
        }
    }
    Ok(Model {
        workflow: workflow.to_string(),
        workflow_sha256,
        prompt,
        negative,
        width,
        height,
        reference,
        seconds_ms,
        slots: slots
            .into_iter()
            .map(|(name, slot, _)| (name, slot))
            .collect(),
    })
}

fn read_code(e: &Entry) -> Result<Code, Error> {
    let mut f = Fields::new(table(e, "code")?, "[code]".into(), e.line);
    let function = text(f.require("function")?, "function")?;
    let params = match f.take("params") {
        None => Vec::new(),
        Some(e) => match param(&e.item) {
            Param::Table(entries) => entries,
            _ => return Err(Error::at(e.line, "`params` must be a table")),
        },
    };
    f.finish()?;
    Ok(Code { function, params })
}

/// A number from `low` to `high`, both included.
fn within(e: &Entry, key: &str, low: f64, high: f64) -> Result<f64, Error> {
    let n = number(e, key)?;
    if (low..=high).contains(&n) {
        Ok(n)
    } else {
        Err(Error::at(
            e.line,
            format!("`{key}` must be from {low} to {high}, not {n}"),
        ))
    }
}

/// The colours, distance and share of a `[colour_target]` or its `avoid` table.
fn read_colours<'t>(e: &'t Entry, at: &str) -> Result<(Vec<Oklab>, f64, f64, Fields<'t>), Error> {
    let mut f = Fields::new(table(e, at)?, format!("`[{at}]`"), e.line);
    let colours_entry = f.require("colours")?;
    let Item::Array(list) = &colours_entry.item else {
        return Err(Error::at(
            colours_entry.line,
            "`colours` must be an array of colours, each written { l, a, b }",
        ));
    };
    if list.items.is_empty() {
        return Err(Error::at(
            colours_entry.line,
            "`colours` must list at least one colour",
        ));
    }
    let mut colours = Vec::new();
    for item in &list.items {
        let Item::Table(colour) = &item.item else {
            return Err(Error::at(
                item.line,
                "a colour in `colours` must be a table, written { l, a, b } in OKLab",
            ));
        };
        let mut c = Fields::new(colour, "a colour in `colours`".into(), item.line);
        let l = within(c.require("l")?, "l", 0.0, 1.0)?;
        let a = within(c.require("a")?, "a", -0.5, 0.5)?;
        let b = within(c.require("b")?, "b", -0.5, 0.5)?;
        c.finish()?;
        colours.push(Oklab { l, a, b });
    }
    let near_entry = f.require("near")?;
    let near = number(near_entry, "near")?;
    if !(near > 0.0 && near <= 1.0) {
        return Err(Error::at(
            near_entry.line,
            format!("`near` must be above 0 and at most 1, not {near}"),
        ));
    }
    let share = within(f.require("share")?, "share", 0.0, 1.0)?;
    Ok((colours, near, share, f))
}

/// `[colour_target]`, with its optional `[colour_target.avoid]`.
fn read_colour_target(e: &Entry) -> Result<ColourTarget, Error> {
    let (colours, near, share, mut f) = read_colours(e, "colour_target")?;
    let avoid = match f.take("avoid") {
        None => None,
        Some(avoid) => {
            let (colours, near, share, rest) = read_colours(avoid, "colour_target.avoid")?;
            rest.finish()?;
            Some(Avoid {
                colours,
                near,
                share,
            })
        }
    };
    f.finish()?;
    Ok(ColourTarget {
        colours,
        near,
        share,
        avoid,
    })
}

impl Recipe {
    /// Reads a recipe. Errors name their line: a wrong format version, an unknown key, a value of
    /// the wrong kind, a slot without its value or a value without its slot.
    pub fn parse(text: &str) -> Result<Recipe, Error> {
        Recipe::from_doc(&doc::parse(text)?)
    }

    /// Reads a recipe from an already parsed document.
    pub fn from_doc(doc: &Table) -> Result<Recipe, Error> {
        let mut f = Fields::new(doc, "the top level".into(), 1);
        // The version first, so a newer file gives this error rather than one about a key.
        let Some(format) = f.take("format") else {
            return Err(Error::at(
                1,
                format!("a recipe starts with `format = {FORMAT_VERSION}`"),
            ));
        };
        let n = integer(format, "format")?;
        if n != i64::from(FORMAT_VERSION) {
            return Err(Error::at(
                format.line,
                format!("format {n} isn't one this engine reads; it reads format {FORMAT_VERSION}"),
            ));
        }
        let recipe_id = id(f.require("id")?, "id", "the id")?;
        let kind_entry = f.require("kind")?;
        let kind = match string(kind_entry, "kind")? {
            "image" => Kind::Image,
            "audio" => Kind::Audio,
            other => {
                return Err(Error::at(
                    kind_entry.line,
                    format!(
                        "unknown kind `{other}` (one of {}, {})",
                        Kind::Image.name(),
                        Kind::Audio.name()
                    ),
                ));
            }
        };
        let class = id(f.require("class")?, "class", "the class")?;
        let place = f
            .take("place")
            .map(|e| id(e, "place", "the place"))
            .transpose()?;
        let brief = text(f.require("brief")?, "brief")?;
        let mut citations = Vec::new();
        if let Some(e) = f.take("citations") {
            for (citation, line) in strings(e, "citations")? {
                if citation.trim().is_empty() {
                    return Err(Error::at(line, "a citation must not be blank"));
                }
                citations.push(citation.to_string());
            }
        }
        let seed_entry = f.require("seed")?;
        let seed = u64::try_from(integer(seed_entry, "seed")?)
            .map_err(|_| Error::at(seed_entry.line, "`seed` must be 0 or more"))?;
        let gpu_seconds = f
            .take("gpu_seconds")
            .map(|e| positive(e, "gpu_seconds"))
            .transpose()?;
        let route_entry = f.require("route")?;
        let (model, code) = (f.take("model"), f.take("code"));
        let route = match (string(route_entry, "route")?, model, code) {
            ("model", _, Some(code)) => {
                return Err(Error::at(code.line, "a `model` recipe has no `[code]`"));
            }
            ("model", None, None) => {
                return Err(Error::at(
                    route_entry.line,
                    "a `model` recipe needs `[model]`",
                ));
            }
            ("model", Some(model), None) => {
                let line = model.line;
                let read = read_model(model)?;
                let wrong = match kind {
                    Kind::Audio => [
                        ("width", read.width.is_some()),
                        ("height", read.height.is_some()),
                        ("reference", read.reference.is_some()),
                    ]
                    .into_iter()
                    .find(|(_, given)| *given)
                    .map(|(name, _)| format!("an audio recipe gives no `{name}`")),
                    Kind::Image => read
                        .seconds_ms
                        .map(|_| "only an audio recipe gives `seconds`".to_string()),
                };
                if let Some(wrong) = wrong {
                    return Err(Error::at(line, wrong));
                }
                Route::Model(read)
            }
            ("code", Some(model), _) => {
                return Err(Error::at(model.line, "a `code` recipe has no `[model]`"));
            }
            ("code", None, None) => {
                return Err(Error::at(
                    route_entry.line,
                    "a `code` recipe needs `[code]`",
                ));
            }
            ("code", None, Some(code)) => Route::Code(read_code(code)?),
            (other, _, _) => {
                return Err(Error::at(
                    route_entry.line,
                    format!("unknown route `{other}` (one of model, code)"),
                ));
            }
        };
        let colour_target = match f.take("colour_target") {
            None => None,
            Some(e) if kind != Kind::Image => {
                return Err(Error::at(
                    e.line,
                    "only an image recipe has a `[colour_target]`",
                ));
            }
            Some(e) => Some(read_colour_target(e)?),
        };
        f.finish()?;
        Ok(Recipe {
            id: recipe_id,
            kind,
            class,
            place,
            brief,
            citations,
            seed,
            gpu_seconds,
            route,
            colour_target,
            hash: doc::content_hash(doc),
        })
    }

    /// The xxh3-64 of the file's canonical form ([`doc::canonical`]), for provenance.
    pub fn content_hash(&self) -> u64 {
        self.hash
    }

    /// The name the recipe's file must have: `<id>.recipe.toml`.
    pub fn file_name(&self) -> String {
        format!("{}{FILE_SUFFIX}", self.id)
    }

    /// The model call, for a model recipe.
    pub fn model(&self) -> Option<&Model> {
        match &self.route {
            Route::Model(model) => Some(model),
            Route::Code(_) => None,
        }
    }

    /// The code call, for a recipe drawn in code.
    pub fn code(&self) -> Option<&Code> {
        match &self.route {
            Route::Code(code) => Some(code),
            Route::Model(_) => None,
        }
    }

    /// What the bible's rules are resolved for ([`Bible::resolve`]): this recipe's place, class
    /// and asset id.
    pub fn target(&self) -> Target<'_> {
        Target {
            place: self.place.as_deref(),
            class: Some(&self.class),
            asset: Some(&self.id),
        }
    }

    /// The subjects rules this recipe touches, in the bible's order: by its class, where a rule
    /// lists it, or else by a word of the rule's in its brief, prompts or id, cited or not
    /// (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q33, and
    /// 2026-11-11, "Track G, M15 sensitive subjects on the contact sheet"). Each such recipe's
    /// tiles are shown to the owner with the rule's source.
    pub fn subject_rules(&self, bible: &Bible) -> Vec<Subject> {
        let mut texts = vec![(TextKind::Brief, "brief", self.brief.as_str())];
        if let Route::Model(model) = &self.route {
            texts.push((TextKind::Prompt, "prompt", &model.prompt));
            if let Some(negative) = &model.negative {
                texts.push((TextKind::Prompt, "negative prompt", negative));
            }
        }
        texts.push((TextKind::AssetName, "name", &self.id));
        let mut touched = Vec::new();
        for rule in bible.text_rules() {
            if rule.domain != Domain::Subjects {
                continue;
            }
            let why = if rule.classes.contains(&self.class) {
                Some(format!("its class is `{}`", self.class))
            } else {
                texts.iter().find_map(|(kind, name, text)| {
                    bible
                        .mentions(rule, *kind, text)
                        .map(|term| format!("its {name} mentions \"{}\"", term.text))
                })
            };
            if let Some(why) = why {
                touched.push(Subject {
                    rule: format!("{}.{}", rule.domain.name(), rule.record.id),
                    source: rule.record.source.clone(),
                    rationale: rule.record.rationale.clone(),
                    why,
                });
            }
        }
        touched
    }

    /// The bible's text check over everything the recipe says: its brief, its prompt and negative
    /// prompt (both as prompts: a forbidden term in a negative prompt counts too), and its id as
    /// an asset name. The recipe's citations stand for all of them.
    pub fn check_text(&self, bible: &Bible) -> Report {
        let citations: Vec<&str> = self.citations.iter().map(String::as_str).collect();
        let mut texts = vec![(TextKind::Brief, self.brief.as_str())];
        if let Route::Model(model) = &self.route {
            texts.push((TextKind::Prompt, &model.prompt));
            if let Some(negative) = &model.negative {
                texts.push((TextKind::Prompt, negative));
            }
        }
        texts.push((TextKind::AssetName, &self.id));
        let mut report = Report::default();
        for (kind, text) in texts {
            let item = TextItem {
                kind,
                text,
                citations: &citations,
            };
            report.findings.extend(bible.check_text(&item).findings);
        }
        report
    }

    /// What stops this recipe from being run against `bible`, in words; empty when nothing does.
    /// `keepers` are the SHA-256s of earlier assets of the same game that the owner selected.
    ///
    /// It stops on a class or place the bible lacks, a reference that is neither a bible exemplar
    /// nor a keeper, and any text finding of an approved rule. Findings of rules that aren't
    /// approved only report ([`Recipe::check_text`]).
    pub fn problems(&self, bible: &Bible, keepers: &[&str]) -> Vec<String> {
        let mut problems = Vec::new();
        if bible.class(&self.class).is_none() {
            problems.push(format!("the bible has no asset class `{}`", self.class));
        }
        if let Some(place) = &self.place
            && bible.place(place).is_none()
        {
            problems.push(format!("the bible has no place `{place}`"));
        }
        if let Some(reference) = self.model().and_then(|m| m.reference.as_deref()) {
            let exemplar = bible.exemplars().iter().any(|x| x.sha256 == reference);
            if !exemplar && !keepers.contains(&reference) {
                problems.push(format!(
                    "the reference {reference} is neither one of the bible's exemplars nor an asset the owner kept"
                ));
            }
        }
        problems.extend(
            self.check_text(bible)
                .findings
                .into_iter()
                .filter(|finding| finding.outcome == Outcome::Fail)
                .map(|finding| finding.message),
        );
        problems
    }

    /// What is wrong between a model recipe's slots and its workflow template, in words; empty
    /// when every slot resolves, and always empty for a code recipe.
    ///
    /// The workflow must be in ComfyUI's API format: an object of nodes by id, each an object
    /// with `inputs`. A fault in that shape is reported alone. Otherwise each slot must name a
    /// node the workflow has and an input that node has, and the input must hold a value, not a
    /// wire to another node (`[node id, output index]`).
    pub fn workflow_problems(&self, workflow: &Json) -> Vec<String> {
        let Some(model) = self.model() else {
            return Vec::new();
        };
        let Some(nodes) = workflow.as_object() else {
            return vec![format!(
                "the workflow must be an object of nodes by id (ComfyUI's API format), not {}",
                workflow.kind()
            )];
        };
        for (id, node) in nodes {
            let found = match node {
                Json::Object(_) if node.get("inputs").and_then(Json::as_object).is_some() => {
                    continue;
                }
                Json::Object(_) => "an object without them",
                other => other.kind(),
            };
            return vec![format!(
                "the workflow's node \"{id}\" must be an object with `inputs`, not {found}"
            )];
        }
        for (i, (id, _)) in nodes.iter().enumerate() {
            if nodes[..i].iter().any(|(earlier, _)| earlier == id) {
                return vec![format!("the workflow has two nodes with the id \"{id}\"")];
            }
        }
        let mut problems = Vec::new();
        for (name, slot) in &model.slots {
            let (n, node, input) = (name.name(), &slot.node, &slot.input);
            let Some(inputs) = workflow.get(node).and_then(|node| node.get("inputs")) else {
                problems.push(format!(
                    "the `{n}` slot names node \"{node}\", which the workflow doesn't have"
                ));
                continue;
            };
            match inputs.get(input) {
                None => problems.push(format!(
                    "the `{n}` slot names input `{input}`, which node \"{node}\" doesn't have"
                )),
                Some(Json::Array(link)) => {
                    if let [Json::Str(from), Json::Number(_)] = link.as_slice() {
                        problems.push(format!(
                            "the `{n}` slot names input `{input}` of node \"{node}\", which is wired to node \"{from}\"; a slot sets a value, not a wire"
                        ));
                    }
                }
                Some(_) => {}
            }
        }
        problems
    }
}
