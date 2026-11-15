//! Provenance (M15 wave 2): one log per asset, `<id>.prov.toml`, that only ever grows. It says
//! what made each variant, what was shown, and what the owner did, with the owner's actions kept
//! apart from a tool's and an agent's.
//!
//! Decided in `DECISIONS.md`: 2026-11-04, "Image and audio models, after the research" (a log
//! beside each asset, the owner's actions apart from agents'); 2026-11-10, "Track G wave 2, M15
//! the asset pipeline" (Q34: a TOML-subset file with append-only events and IPTC's
//! digital-source-type names; Q35: what it records) and "Track G, M15 provenance layout, and the
//! model test's look and size" (the layout, accepted as drawn).
//!
//! A log is written a piece at a time ([`header`], then [`append`] of each event's text), never
//! rebuilt, so nothing already in it can change. [`Log::parse`] reads one back and holds every
//! event to its actor: only the owner selects, rejects, notes, overrides or changes.
//!
//! IPTC's names are the ones `docs/design/g-asset-pipeline.md` cites (source IP1):
//! `trainedAlgorithmicMedia` for an image a generative model made, `algorithmicMedia` for one
//! drawn by code with no trained model.

use crate::Error;
use crate::bible::{Bible, Date};
use crate::doc::{self, Item, Table};
use crate::load::{Fields, integer, is_relative_path, is_sha256, string, table, tables, text};
use crate::recipe::{Recipe, Route};
use engine_core::json::Json;

/// The log format this engine reads and writes.
pub const FORMAT_VERSION: u32 = 1;

/// How a log's file name ends, after the asset's id.
pub const FILE_SUFFIX: &str = ".prov.toml";

/// The name an asset's log has: `<id>.prov.toml`.
pub fn file_name(asset: &str) -> String {
    format!("{asset}{FILE_SUFFIX}")
}

/// Who did what an event records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    /// A program doing what it always does: running a job, showing a sheet.
    Tool,
    /// An AI agent's judgment, such as a critic's finding.
    Agent,
    /// The owner. Only the contact sheet's server writes these.
    Owner,
}

impl Actor {
    pub const ALL: [Actor; 3] = [Actor::Tool, Actor::Agent, Actor::Owner];

    pub fn name(self) -> &'static str {
        match self {
            Actor::Tool => "tool",
            Actor::Agent => "agent",
            Actor::Owner => "owner",
        }
    }

    pub fn from_name(name: &str) -> Option<Actor> {
        Actor::ALL.into_iter().find(|actor| actor.name() == name)
    }
}

/// Every kind of event, with the one actor it belongs to. `cut` traces a derived master: a part
/// cut from a kept master along an outline (`DECISIONS.md`, 2026-11-13, "The part cutter fits M15
/// as derived masters"). `picked` is the builder's choice of a variant where the owner handed the
/// choice over (`DECISIONS.md`, 2026-11-15, "M15: the builder may pick fills"): it makes a master
/// as a keep does, and says it was the builder's and why.
const KINDS: [(&str, Actor); 10] = [
    ("generated", Actor::Tool),
    ("cut", Actor::Tool),
    ("shown", Actor::Tool),
    ("critic", Actor::Agent),
    ("picked", Actor::Agent),
    ("selected", Actor::Owner),
    ("rejected", Actor::Owner),
    ("note", Actor::Owner),
    ("override", Actor::Owner),
    ("changed", Actor::Owner),
];

/// A model file a workflow loads, as the game's weights list declares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Weights {
    /// Its path under ComfyUI's `models` folder, with `/` separators.
    pub file: String,
    /// 64 lowercase hex digits, as published where it was downloaded.
    pub sha256: String,
    /// The licence it was read under.
    pub licence: String,
    /// The day the licence was read.
    pub licence_read: Date,
    /// Where it was downloaded from.
    pub source: String,
}

impl Weights {
    /// The file's name without its folder, which is how a workflow names it.
    pub fn name(&self) -> &str {
        self.file.rsplit('/').next().unwrap_or(&self.file)
    }

    /// The line a log keeps for it: name, hash, licence, and when the licence was read.
    pub fn line(&self) -> String {
        format!(
            "{} {} {} (read {})",
            self.name(),
            self.sha256,
            self.licence,
            self.licence_read
        )
    }
}

/// A game's weights list, `weights.toml`: every model file its workflow templates load.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeightsList {
    list: Vec<Weights>,
}

/// The endings that mark a workflow input as a model file.
const MODEL_ENDINGS: [&str; 7] = [
    ".safetensors",
    ".gguf",
    ".ckpt",
    ".pt",
    ".pth",
    ".sft",
    ".bin",
];

/// The model files a workflow names: every input that is text ending like a weights file, each
/// once, in the workflow's order. A workflow names a file without its folder.
pub fn model_files(workflow: &Json) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for (_, node) in workflow.as_object().unwrap_or(&[]) {
        let inputs = node.get("inputs").and_then(Json::as_object).unwrap_or(&[]);
        for (_, value) in inputs {
            let Some(name) = value.as_str() else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            let is_model = MODEL_ENDINGS
                .iter()
                .any(|ending| lower.ends_with(ending) && lower.len() > ending.len());
            if is_model && !files.iter().any(|f| f == name) {
                files.push(name.to_string());
            }
        }
    }
    files
}

impl WeightsList {
    /// Reads a weights list. Errors name their line.
    pub fn parse(source: &str) -> Result<WeightsList, Error> {
        let doc = doc::parse(source)?;
        let mut f = Fields::new(&doc, "the top level".into(), 1);
        let Some(format) = f.take("format") else {
            return Err(Error::at(
                1,
                format!("a weights list starts with `format = {FORMAT_VERSION}`"),
            ));
        };
        let n = integer(format, "format")?;
        if n != i64::from(FORMAT_VERSION) {
            return Err(Error::at(
                format.line,
                format!("format {n} isn't one this engine reads; it reads format {FORMAT_VERSION}"),
            ));
        }
        let mut list: Vec<Weights> = Vec::new();
        if let Some(e) = f.take("weights") {
            for (t, line) in tables(e, "weights")? {
                let mut w = Fields::new(t, "[[weights]]".into(), line);
                let file_entry = w.require("file")?;
                let file = string(file_entry, "file")?;
                if !is_relative_path(file) {
                    return Err(Error::at(
                        file_entry.line,
                        format!(
                            "the weights file `{file}` must be a path under ComfyUI's models folder, with `/` separators and no `.` or `..` parts"
                        ),
                    ));
                }
                let sha_entry = w.require("sha256")?;
                let sha256 = string(sha_entry, "sha256")?;
                if !is_sha256(sha256) {
                    return Err(Error::at(
                        sha_entry.line,
                        format!("`sha256` must be 64 lowercase hex digits, not `{sha256}`"),
                    ));
                }
                let licence = text(w.require("licence")?, "licence")?;
                let read_entry = w.require("licence_read")?;
                let licence_read = Date::parse(string(read_entry, "licence_read")?)
                    .map_err(|m| Error::at(read_entry.line, m))?;
                let source = text(w.require("source")?, "source")?;
                w.finish()?;
                let entry = Weights {
                    file: file.to_string(),
                    sha256: sha256.to_string(),
                    licence,
                    licence_read,
                    source,
                };
                if list.iter().any(|other| other.name() == entry.name()) {
                    return Err(Error::at(
                        file_entry.line,
                        format!(
                            "two weights files are named `{}`; a workflow names a file without its folder, so names must differ",
                            entry.name()
                        ),
                    ));
                }
                list.push(entry);
            }
        }
        f.finish()?;
        Ok(WeightsList { list })
    }

    /// Every entry, in file order.
    pub fn all(&self) -> &[Weights] {
        &self.list
    }

    /// The entries for the model files a workflow names, in the workflow's order. A file the
    /// list doesn't have is a problem, in words: its licence and hash aren't on record.
    pub fn for_workflow(&self, workflow: &Json) -> Result<Vec<&Weights>, Vec<String>> {
        let mut found = Vec::new();
        let mut problems = Vec::new();
        for name in model_files(workflow) {
            match self.list.iter().find(|w| w.name() == name) {
                Some(entry) => found.push(entry),
                None => problems.push(format!(
                    "the workflow loads `{name}`, which the weights list doesn't have: add it with its SHA-256 and the licence it was read under"
                )),
            }
        }
        if problems.is_empty() {
            Ok(found)
        } else {
            Err(problems)
        }
    }
}

/// The start of an asset's log: what the asset is and which bible it was made under.
pub fn header(recipe: &Recipe, bible: &Bible) -> String {
    let (route, source_type, disclosure) = match recipe.route {
        Route::Model(_) if recipe.kind == crate::recipe::Kind::Audio => {
            ("model", "trainedAlgorithmicMedia", "sound")
        }
        Route::Model(_) => ("model", "trainedAlgorithmicMedia", "graphics"),
        Route::Code(_) => ("code", "algorithmicMedia", "code"),
    };
    format!(
        "format = {FORMAT_VERSION}\nasset = {}\nrecipe_hash = \"{:016x}\"\nroute = \"{route}\"\nsource_type = \"{source_type}\"\ndisclosure = \"{disclosure}\"\n\n[bible]\nname = {}\nformat = {}\nhash = \"{:016x}\"\n",
        doc::quote(&recipe.id),
        recipe.content_hash(),
        doc::quote(bible.name()),
        bible.format(),
        bible.content_hash()
    )
}

/// A log with one more event at its end. What was there is kept byte for byte; the event's text
/// is one of this module's writers' (it starts `[[event]]`).
pub fn append(log: &str, event: &str) -> String {
    let mut out = String::with_capacity(log.len() + event.len() + 2);
    out.push_str(log);
    if !log.ends_with('\n') {
        out.push('\n');
    }
    out.push('\n');
    out.push_str(event);
    out
}

/// What a `generated` event records: one file a model job made.
#[derive(Clone, Copy, Debug)]
pub struct Generated<'a> {
    pub date: Date,
    /// The variant's number.
    pub variant: u32,
    /// The file's name in the variants folder.
    pub file: &'a str,
    pub sha256: &'a str,
    /// Written as text: a seed may be above the subset's 64-bit signed integers.
    pub seed: u64,
    pub gpu_seconds: f64,
    /// The runner's own description.
    pub runner: &'a str,
    pub workflow_sha256: &'a str,
    pub prompt: &'a str,
    pub negative: Option<&'a str>,
    /// The reference image's SHA-256.
    pub reference: Option<&'a str>,
    /// The model files the workflow loaded.
    pub weights: &'a [&'a Weights],
    pub width: u32,
    pub height: u32,
    /// Bits a channel.
    pub bits: u8,
    /// The PNG's colour type, such as `rgba`.
    pub color: &'a str,
}

impl Generated<'_> {
    /// The event's text, ready for [`append`].
    pub fn event(&self) -> String {
        let mut out = format!(
            "[[event]]\nkind = \"generated\"\nactor = \"{}\"\ndate = \"{}\"\nvariant = {}\nfile = {}\nsha256 = {}\nseed = \"{}\"\ngpu_seconds = {:?}\nrunner = {}\nworkflow_sha256 = {}\nprompt = {}\n",
            Actor::Tool.name(),
            self.date,
            self.variant,
            doc::quote(self.file),
            doc::quote(self.sha256),
            self.seed,
            self.gpu_seconds,
            doc::quote(self.runner),
            doc::quote(self.workflow_sha256),
            doc::quote(self.prompt),
        );
        if let Some(negative) = self.negative {
            out.push_str(&format!("negative = {}\n", doc::quote(negative)));
        }
        if let Some(reference) = self.reference {
            out.push_str(&format!("reference = {}\n", doc::quote(reference)));
        }
        let weights: Vec<String> = self.weights.iter().map(|w| doc::quote(&w.line())).collect();
        out.push_str(&format!(
            "weights = [{}]\nwidth = {}\nheight = {}\nbits = {}\ncolor = {}\n",
            weights.join(", "),
            self.width,
            self.height,
            self.bits,
            doc::quote(self.color)
        ));
        out
    }
}

/// One event of a log, as read.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub kind: String,
    pub actor: Actor,
    pub date: Date,
    /// The line its `[[event]]` header is on.
    pub line: usize,
    fields: Table,
}

impl Event {
    /// A text value of the event, if it has that key as text.
    pub fn text(&self, key: &str) -> Option<&str> {
        match &self.fields.get(key)?.item {
            Item::Str(text) => Some(text),
            _ => None,
        }
    }

    /// A whole-number value of the event, if it has that key as one.
    pub fn integer(&self, key: &str) -> Option<i64> {
        match self.fields.get(key)?.item {
            Item::Int(n) => Some(n),
            _ => None,
        }
    }

    /// A yes or no of the event, if it has that key as one.
    pub fn flag(&self, key: &str) -> Option<bool> {
        match self.fields.get(key)?.item {
            Item::Bool(flag) => Some(flag),
            _ => None,
        }
    }

    /// A measure of the event, if it has that key as a number with a fraction part written
    /// (`0.25`, `1.0`, `1e-7`), which is how a critic's measures are written.
    pub fn number(&self, key: &str) -> Option<f64> {
        match self.fields.get(key)?.item {
            Item::Float(n) => Some(n),
            _ => None,
        }
    }

    /// A list of texts of the event, if it has that key as one.
    pub fn texts(&self, key: &str) -> Option<Vec<&str>> {
        match &self.fields.get(key)?.item {
            Item::Array(array) if !array.of_tables => array
                .items
                .iter()
                .map(|entry| match &entry.item {
                    Item::Str(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect(),
            _ => None,
        }
    }
}

/// A `generated` event for a code-drawn asset: one render of it by the game's own drawing code
/// (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q36: provenance
/// records the recipe, seed and source commit; and 2026-11-11, "Track G, M15 code-drawn assets,
/// and what comes next"). The asset is still drawn at load: the file this names is the picture
/// the critics measured and the contact sheet shows, not something a game ships.
#[derive(Clone, Copy, Debug)]
pub struct GeneratedCode<'a> {
    pub date: Date,
    /// The variant's number.
    pub variant: u32,
    /// The render's file name in the variants folder.
    pub file: &'a str,
    pub sha256: &'a str,
    /// The seed the function was called with. Written as text, as a model's seed is.
    pub seed: u64,
    /// The recipe's function, as the recipe names it.
    pub function: &'a str,
    /// The function's parameters ([`crate::recipe::Code::params_text`]).
    pub params: &'a str,
    /// The commit of the game's source the render was drawn from.
    pub commit: &'a str,
    /// Whether the source had changes no commit holds when it was drawn. Such a record is
    /// kept, and packaging for a store refuses an asset whose latest record has it.
    pub uncommitted: bool,
    pub width: u32,
    pub height: u32,
    /// Bits a channel.
    pub bits: u8,
    /// The PNG's colour type, such as `rgba`.
    pub color: &'a str,
}

impl GeneratedCode<'_> {
    /// The event's text, ready for [`append`].
    pub fn event(&self) -> String {
        format!(
            "[[event]]\nkind = \"generated\"\nactor = \"{}\"\ndate = \"{}\"\nvariant = {}\nfile = {}\nsha256 = {}\nseed = \"{}\"\nfunction = {}\nparams = {}\ncommit = {}\nuncommitted = {}\nwidth = {}\nheight = {}\nbits = {}\ncolor = {}\n",
            Actor::Tool.name(),
            self.date,
            self.variant,
            doc::quote(self.file),
            doc::quote(self.sha256),
            self.seed,
            doc::quote(self.function),
            doc::quote(self.params),
            doc::quote(self.commit),
            self.uncommitted,
            self.width,
            self.height,
            self.bits,
            doc::quote(self.color)
        )
    }
}

/// A `generated` event for a sound: what made one of a variant's files, and what the file is
/// (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q22, and 2026-11-11,
/// "Track G, M15 generated sound arrives as FLAC"). It carries what a picture's event carries
/// about its making, and in place of a picture's size and colour type the sound's file format,
/// sampling rate, channels, bits a sample and samples a channel.
#[derive(Clone, Copy, Debug)]
pub struct GeneratedSound<'a> {
    pub date: Date,
    /// The variant's number.
    pub variant: u32,
    /// The file's name in the variants folder.
    pub file: &'a str,
    pub sha256: &'a str,
    /// Written as text: a seed may be above the subset's 64-bit signed integers.
    pub seed: u64,
    pub gpu_seconds: f64,
    /// The runner's own description.
    pub runner: &'a str,
    pub workflow_sha256: &'a str,
    pub prompt: &'a str,
    pub negative: Option<&'a str>,
    /// The model files the workflow loaded.
    pub weights: &'a [&'a Weights],
    /// `flac` or `wav`.
    pub format: &'a str,
    /// Samples a second.
    pub rate: u32,
    pub channels: u16,
    /// Bits a sample.
    pub bits: u16,
    /// Samples a channel.
    pub frames: u64,
}

impl GeneratedSound<'_> {
    /// The event's text, ready for [`append`].
    pub fn event(&self) -> String {
        let mut out = format!(
            "[[event]]\nkind = \"generated\"\nactor = \"{}\"\ndate = \"{}\"\nvariant = {}\nfile = {}\nsha256 = {}\nseed = \"{}\"\ngpu_seconds = {:?}\nrunner = {}\nworkflow_sha256 = {}\nprompt = {}\n",
            Actor::Tool.name(),
            self.date,
            self.variant,
            doc::quote(self.file),
            doc::quote(self.sha256),
            self.seed,
            self.gpu_seconds,
            doc::quote(self.runner),
            doc::quote(self.workflow_sha256),
            doc::quote(self.prompt),
        );
        if let Some(negative) = self.negative {
            out.push_str(&format!("negative = {}\n", doc::quote(negative)));
        }
        let lines: Vec<String> = self.weights.iter().map(|w| doc::quote(&w.line())).collect();
        out.push_str(&format!("weights = [{}]\n", lines.join(", ")));
        out.push_str(&format!(
            "format = {}\nrate = {}\nchannels = {}\nbits = {}\nframes = {}\n",
            doc::quote(self.format),
            self.rate,
            self.channels,
            self.bits,
            self.frames
        ));
        out
    }
}

/// A log, read with [`Log::parse`].
#[derive(Clone, Debug, PartialEq)]
pub struct Log {
    pub asset: String,
    /// The recipe's content hash when the log began, 16 hex digits.
    pub recipe_hash: String,
    /// `model` or `code`.
    pub route: String,
    /// IPTC's digital source type.
    pub source_type: String,
    /// The store disclosure kind.
    pub disclosure: String,
    pub bible_name: String,
    pub bible_format: u32,
    /// The bible's content hash when the log began, 16 hex digits.
    pub bible_hash: String,
    /// Every event, in the order written.
    pub events: Vec<Event>,
}

impl Log {
    /// The seed the owner chose for a code-drawn asset: the seed of the latest keep that names
    /// one. None if no keep does.
    pub fn chosen_seed(&self) -> Option<u64> {
        self.events
            .iter()
            .rev()
            .filter(|event| event.kind == "selected")
            .find_map(|event| event.text("seed")?.parse().ok())
    }

    /// Reads a log. Errors name their line: a wrong format, an unknown key at the top, an event
    /// of an unknown kind, or an event written by an actor its kind doesn't belong to.
    pub fn parse(source: &str) -> Result<Log, Error> {
        let doc = doc::parse(source)?;
        let mut f = Fields::new(&doc, "the top level".into(), 1);
        let Some(format) = f.take("format") else {
            return Err(Error::at(
                1,
                format!("a provenance log starts with `format = {FORMAT_VERSION}`"),
            ));
        };
        let n = integer(format, "format")?;
        if n != i64::from(FORMAT_VERSION) {
            return Err(Error::at(
                format.line,
                format!("format {n} isn't one this engine reads; it reads format {FORMAT_VERSION}"),
            ));
        }
        let asset = text(f.require("asset")?, "asset")?;
        let recipe_hash = text(f.require("recipe_hash")?, "recipe_hash")?;
        let route_entry = f.require("route")?;
        let route = string(route_entry, "route")?;
        if route != "model" && route != "code" {
            return Err(Error::at(
                route_entry.line,
                format!("unknown route `{route}` (one of model, code)"),
            ));
        }
        let source_type = text(f.require("source_type")?, "source_type")?;
        let disclosure = text(f.require("disclosure")?, "disclosure")?;

        let bible_entry = f.require("bible")?;
        let mut b = Fields::new(
            table(bible_entry, "bible")?,
            "[bible]".into(),
            bible_entry.line,
        );
        let bible_name = text(b.require("name")?, "name")?;
        let format_entry = b.require("format")?;
        let bible_format = u32::try_from(integer(format_entry, "format")?)
            .map_err(|_| Error::at(format_entry.line, "`format` must be 0 or more"))?;
        let bible_hash = text(b.require("hash")?, "hash")?;
        b.finish()?;

        let mut events = Vec::new();
        if let Some(e) = f.take("event") {
            for (t, line) in tables(e, "event")? {
                let mut ev = Fields::new(t, "an event".into(), line);
                let kind_entry = ev.require("kind")?;
                let kind = string(kind_entry, "kind")?;
                let Some((_, owner_of_kind)) = KINDS.iter().find(|(name, _)| *name == kind) else {
                    let names: Vec<&str> = KINDS.iter().map(|(name, _)| *name).collect();
                    return Err(Error::at(
                        kind_entry.line,
                        format!("unknown event kind `{kind}` (one of {})", names.join(", ")),
                    ));
                };
                let actor_entry = ev.require("actor")?;
                let actor_name = string(actor_entry, "actor")?;
                let actor = Actor::from_name(actor_name).ok_or_else(|| {
                    Error::at(
                        actor_entry.line,
                        format!("unknown actor `{actor_name}` (one of tool, agent, owner)"),
                    )
                })?;
                if actor != *owner_of_kind {
                    return Err(Error::at(
                        actor_entry.line,
                        format!(
                            "a `{kind}` event is the {}'s, not the {}'s",
                            owner_of_kind.name(),
                            actor.name()
                        ),
                    ));
                }
                let date_entry = ev.require("date")?;
                let date = Date::parse(string(date_entry, "date")?)
                    .map_err(|m| Error::at(date_entry.line, m))?;
                // An event's other keys depend on its kind and are read by whoever needs them.
                events.push(Event {
                    kind: kind.to_string(),
                    actor,
                    date,
                    line,
                    fields: t.clone(),
                });
            }
        }
        f.finish()?;
        Ok(Log {
            asset,
            recipe_hash,
            route: route.to_string(),
            source_type,
            disclosure,
            bible_name,
            bible_format,
            bible_hash,
            events,
        })
    }
}

/// What a critic made of one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CriticOutcome {
    /// Nothing to say.
    Pass,
    /// Findings, none of them from an approved rule.
    Report,
    /// At least one approved rule is broken.
    Fail,
}

impl CriticOutcome {
    pub fn name(self) -> &'static str {
        match self {
            CriticOutcome::Pass => "pass",
            CriticOutcome::Report => "report",
            CriticOutcome::Fail => "fail",
        }
    }

    /// The outcome a `critic` event wrote under this name.
    pub fn from_name(name: &str) -> Option<CriticOutcome> {
        match name {
            "pass" => Some(CriticOutcome::Pass),
            "report" => Some(CriticOutcome::Report),
            "fail" => Some(CriticOutcome::Fail),
            _ => None,
        }
    }
}

/// What the critics made of one file under one bible, read back from its log with
/// [`Log::verdict`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The worst outcome any of the critics gave.
    pub outcome: CriticOutcome,
    /// Every critic's finding lines, in the order the critics were asked for.
    pub findings: Vec<String>,
    /// The critics that failed it.
    pub failed: Vec<String>,
}

impl Verdict {
    /// The findings an approved rule made: the lines a critic wrote as `fail`.
    pub fn fails(&self) -> Vec<&str> {
        self.findings
            .iter()
            .map(String::as_str)
            .filter(|line| line.starts_with("fail "))
            .collect()
    }
}

impl Log {
    /// What `critics` (each a name and a version) made of a file with this hash under the bible
    /// with this hash. None unless every one of them has an event for exactly that, so a file is
    /// either measured by all that should measure it or not measured. Where a critic has more
    /// than one such event, its latest counts.
    pub fn verdict(
        &self,
        file: &str,
        sha256: &str,
        bible_hash: &str,
        critics: &[(&str, u32)],
    ) -> Option<Verdict> {
        if critics.is_empty() {
            return None;
        }
        let mut verdict = Verdict {
            outcome: CriticOutcome::Pass,
            findings: Vec::new(),
            failed: Vec::new(),
        };
        for &(critic, version) in critics {
            let event = self.events.iter().rev().find(|e| {
                e.kind == "critic"
                    && e.text("file") == Some(file)
                    && e.text("sha256") == Some(sha256)
                    && e.text("critic") == Some(critic)
                    && e.integer("version") == Some(i64::from(version))
                    && e.text("bible_hash") == Some(bible_hash)
            })?;
            let outcome = CriticOutcome::from_name(event.text("outcome")?)?;
            if let Some(lines) = event.texts("findings") {
                verdict
                    .findings
                    .extend(lines.into_iter().map(str::to_owned));
            }
            match outcome {
                CriticOutcome::Fail => {
                    verdict.failed.push(critic.to_owned());
                    verdict.outcome = CriticOutcome::Fail;
                }
                CriticOutcome::Report if verdict.outcome == CriticOutcome::Pass => {
                    verdict.outcome = CriticOutcome::Report;
                }
                _ => {}
            }
        }
        Some(verdict)
    }
}

/// A `critic` event: what a critic measured in one of a variant's files, and what the bible's
/// rules said of it (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q35:
/// per rule the measure, the threshold, the status and the outcome, and the critic's version).
/// The file's hash and the bible's hash say exactly what was measured against what, so a later
/// event under changed rules sits beside this one and replaces nothing.
#[derive(Clone, Copy, Debug)]
pub struct CriticEvent<'a> {
    pub date: Date,
    /// The variant's number.
    pub variant: u32,
    /// The file that was measured, by its name in the variants folder.
    pub file: &'a str,
    pub sha256: &'a str,
    /// The critic's name, such as `pixel`.
    pub critic: &'a str,
    /// The critic's version: it goes up when what it measures changes.
    pub version: u32,
    /// The bible's content hash when the file was measured, 16 hex digits.
    pub bible_hash: &'a str,
    pub outcome: CriticOutcome,
    /// Each measure by its key. A key is a bare word that isn't one of the event's own.
    pub measures: &'a [(&'a str, f64)],
    /// Texts of the critic's own, each by its key, written after the measures: what a number
    /// can't say, such as which other image a measure is against. A key is a bare word that
    /// isn't one of the event's own.
    pub texts: &'a [(&'a str, &'a str)],
    /// One line per finding: `fail` or `report`, the rule's key, a colon and the message,
    /// which gives the measure and the rule's value.
    pub findings: &'a [String],
}

impl CriticEvent<'_> {
    /// The event's text, ready for [`append`].
    pub fn event(&self) -> String {
        let mut out = format!(
            "[[event]]
kind = \"critic\"
actor = \"{}\"
date = \"{}\"
variant = {}
file = {}
sha256 = {}
critic = {}
version = {}
bible_hash = {}
outcome = \"{}\"
",
            Actor::Agent.name(),
            self.date,
            self.variant,
            doc::quote(self.file),
            doc::quote(self.sha256),
            doc::quote(self.critic),
            self.version,
            doc::quote(self.bible_hash),
            self.outcome.name(),
        );
        for (key, value) in self.measures {
            // `{:?}` always writes a fraction part or an exponent, so it reads back as a measure.
            out.push_str(&format!(
                "{key} = {value:?}
"
            ));
        }
        for (key, value) in self.texts {
            out.push_str(&format!("{key} = {}", doc::quote(value)));
            out.push(char::from(10));
        }
        if !self.findings.is_empty() {
            let lines: Vec<String> = self.findings.iter().map(|f| doc::quote(f)).collect();
            out.push_str(&format!(
                "findings = [{}]
",
                lines.join(", ")
            ));
        }
        out
    }
}

/// A `shown` event: a variant was put on a contact sheet.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    pub date: Date,
    /// The variant's number.
    pub variant: u32,
    /// Its place on the sheet, counted from 0 along the rows.
    pub tile: usize,
    /// The sheet's id.
    pub sheet: &'a str,
    /// Which round of the sheet it was shown in, from 1. A sheet has a new round each time its
    /// recipes gain variants after it was finished. Round 1 is left out of the event's text.
    pub round: u32,
}

impl Shown<'_> {
    /// The event's text, ready for [`append`].
    pub fn event(&self) -> String {
        format!(
            "[[event]]\nkind = \"shown\"\nactor = \"{}\"\ndate = \"{}\"\nvariant = {}\ntile = {}\nsheet = {}\n",
            Actor::Tool.name(),
            self.date,
            self.variant,
            self.tile,
            doc::quote(self.sheet)
        ) + &if self.round > 1 {
            format!("round = {}\n", self.round)
        } else {
            String::new()
        }
    }
}

/// A `picked` event: the builder chose a variant as the asset's master, the owner having handed
/// that choice over, and says why.
#[derive(Clone, Copy, Debug)]
pub struct Picked<'a> {
    pub date: Date,
    /// The variant's number.
    pub variant: u32,
    /// The master it was copied to, `<id>-<n>.<ending>` beside the class's masters.
    pub master: &'a str,
    /// Why this one: what the builder looked at and saw.
    pub why: &'a str,
}

impl Picked<'_> {
    /// The event's text, ready for [`append`].
    pub fn event(&self) -> String {
        format!(
            "[[event]]\nkind = \"picked\"\nactor = \"{}\"\ndate = \"{}\"\nvariant = {}\nmaster = {}\nwhy = {}\n",
            Actor::Agent.name(),
            self.date,
            self.variant,
            doc::quote(self.master),
            doc::quote(self.why)
        )
    }
}

/// What the owner did with a variant on a contact sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerKind {
    Selected,
    Rejected,
    /// A note on a variant that was neither kept nor rejected.
    Note,
}

impl OwnerKind {
    pub fn name(self) -> &'static str {
        match self {
            OwnerKind::Selected => "selected",
            OwnerKind::Rejected => "rejected",
            OwnerKind::Note => "note",
        }
    }
}

/// One of the owner's own events: a keep, a reject or a note made on a contact sheet.
///
/// Only the contact sheet's server may build one (`xtask/src/sheet.rs`), from what the owner
/// clicked on the page it served; a test there checks no other source names this type
/// (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q32). That is a guard
/// on the code, not proof of who clicked.
#[derive(Clone, Copy, Debug)]
pub struct OwnerMark<'a> {
    pub date: Date,
    pub kind: OwnerKind,
    /// The variant's number.
    pub variant: u32,
    /// The sheet it was marked on.
    pub sheet: &'a str,
    /// The master the keep was copied to; none for a score-only sheet, where nothing is copied.
    pub master: Option<&'a str>,
    /// For a keep of a code-drawn variant, the seed it was drawn with: the owner's choice of
    /// seed, which the recipe must then carry (`DECISIONS.md`, 2026-11-11, "Track G, M15
    /// code-drawn assets, and what comes next"). Nothing is copied to the masters for it.
    pub seed: Option<u64>,
    /// What the owner wrote on the tile.
    pub note: Option<&'a str>,
    /// What the critics made of the variant. Where they failed it and the owner kept it, the
    /// keep is a rescue (`DECISIONS.md`, 2026-11-11, "Track G, M15 one model, cut-out edges,
    /// and the critics on the sheet"): the event names the critics that failed it
    /// (`over_critics`) and the findings the keep overrode (`overrode`).
    pub over: Option<&'a Verdict>,
    /// The subjects rules whose sources were shown above the tile, by key: the recipe touches
    /// them (`DECISIONS.md`, 2026-11-11, "Track G, M15 sensitive subjects on the contact
    /// sheet"). Written as `subjects` on any mark, since the rules were in front of the owner
    /// either way.
    pub subjects: &'a [String],
}

impl OwnerMark<'_> {
    /// The event's text, ready for [`append`].
    pub fn event(&self) -> String {
        let mut out = format!(
            "[[event]]\nkind = \"{}\"\nactor = \"{}\"\ndate = \"{}\"\nvariant = {}\nsheet = {}\n",
            self.kind.name(),
            Actor::Owner.name(),
            self.date,
            self.variant,
            doc::quote(self.sheet)
        );
        if let Some(master) = self.master {
            out.push_str(&format!("master = {}\n", doc::quote(master)));
        }
        if let Some(seed) = self.seed.filter(|_| self.kind == OwnerKind::Selected) {
            out.push_str(&format!("seed = \"{seed}\"\n"));
        }
        if let Some(note) = self.note {
            out.push_str(&format!("note = {}\n", doc::quote(note)));
        }
        let rescued = self.over.filter(|verdict| {
            self.kind == OwnerKind::Selected && verdict.outcome == CriticOutcome::Fail
        });
        if let Some(verdict) = rescued {
            let list = |items: Vec<&str>| {
                let quoted: Vec<String> = items.into_iter().map(doc::quote).collect();
                quoted.join(", ")
            };
            out.push_str(&format!(
                "over_critics = [{}]\noverrode = [{}]\n",
                list(verdict.failed.iter().map(String::as_str).collect()),
                list(verdict.fails())
            ));
        }
        if !self.subjects.is_empty() {
            let quoted: Vec<String> = self.subjects.iter().map(|key| doc::quote(key)).collect();
            out.push_str(&format!("subjects = [{}]\n", quoted.join(", ")));
        }
        out
    }
}
