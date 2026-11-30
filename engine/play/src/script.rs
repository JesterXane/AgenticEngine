//! The play script (track D+Q step 5a): a TOML run.
//!
//! ```toml
//! [play]
//! room = "room-1"        # optional: which room, as the game names it
//! steps = 600            # how many steps the run takes
//! powers = ["paper"]     # optional: the moves held, as the game names them
//! debug = true           # optional: frames with the debug overlay
//!
//! [[input]]
//! at = 0                 # at a step, or
//! hold = "right"         # held to the end (or `for` steps)
//!
//! [[input]]
//! when = "blocked"       # each time a game condition becomes true
//! press = "jump"         # pressed and held `for` steps (1 if not given)
//! for = 4
//!
//! [[shot]]
//! event = "landed"       # the first time a game event happens (every time with
//! every = false          # `every = true`), or
//!
//! [[shot]]
//! at = 300               # at a step
//! ```
//!
//! Conditions, events, actions, powers and rooms are names the game defines. Every problem is named
//! at its line: a key's own, or its table's.

use engine_agent::doc::{self, Entry, Item, Table};

/// When an input or a shot happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// At this step.
    At(u32),
    /// When this game condition becomes true (an input), or this game event happens (a shot).
    When(String),
}

/// An action pressed or held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub trigger: Trigger,
    pub action: String,
    /// How many steps it is held; `None` to the end.
    pub hold: Option<u32>,
    pub line: usize,
}

/// A frame to save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub trigger: Trigger,
    /// For an event: every time it happens, not only the first.
    pub every: bool,
    pub line: usize,
}

/// A play script, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub room: Option<String>,
    pub steps: u32,
    pub powers: Vec<String>,
    pub debug: bool,
    pub inputs: Vec<Input>,
    pub shots: Vec<Shot>,
}

fn at(line: usize, message: impl std::fmt::Display) -> String {
    format!("line {line}: {message}")
}

/// A table's keys, checked against the ones it may have.
struct Fields<'a> {
    table: &'a Table,
    what: &'static str,
    line: usize,
}

impl<'a> Fields<'a> {
    fn new(
        table: &'a Table,
        what: &'static str,
        line: usize,
        keys: &[&str],
    ) -> Result<Self, String> {
        if let Some((k, e)) = table.iter().find(|(k, _)| !keys.contains(k)) {
            return Err(at(
                e.line,
                format!("{what} has no key `{k}` (it has {keys:?})"),
            ));
        }
        Ok(Fields { table, what, line })
    }

    fn get(&self, key: &str) -> Option<&'a Entry> {
        self.table.get(key)
    }

    fn text(&self, key: &str) -> Result<Option<String>, String> {
        match self.get(key) {
            None => Ok(None),
            Some(e) => match &e.item {
                Item::Str(s) => Ok(Some(s.clone())),
                _ => Err(at(e.line, format!("`{key}` must be a string"))),
            },
        }
    }

    fn whole(&self, key: &str) -> Result<Option<(u32, usize)>, String> {
        match self.get(key) {
            None => Ok(None),
            Some(e) => match e.item {
                Item::Int(v) if v >= 0 && v <= i64::from(u32::MAX) => Ok(Some((v as u32, e.line))),
                _ => Err(at(
                    e.line,
                    format!("`{key}` must be a whole number, 0 or more"),
                )),
            },
        }
    }

    fn flag(&self, key: &str) -> Result<bool, String> {
        match self.get(key) {
            None => Ok(false),
            Some(e) => match e.item {
                Item::Bool(b) => Ok(b),
                _ => Err(at(e.line, format!("`{key}` must be true or false"))),
            },
        }
    }

    /// `at` or `when`, exactly one.
    fn trigger(&self, steps: u32) -> Result<Trigger, String> {
        match (self.whole("at")?, self.text("when")?) {
            (Some((step, line)), None) => {
                if step >= steps {
                    return Err(at(
                        line,
                        format!("`at = {step}` is past the run's {steps} steps"),
                    ));
                }
                Ok(Trigger::At(step))
            }
            (None, Some(name)) => Ok(Trigger::When(name)),
            _ => Err(at(
                self.line,
                format!("{} needs one of `at` or `when`", self.what),
            )),
        }
    }
}

/// The `[[key]]` tables, each with its line.
fn tables<'a>(root: &'a Table, key: &str) -> Result<Vec<(&'a Table, usize)>, String> {
    match root.get(key).map(|e| (&e.item, e.line)) {
        None => Ok(Vec::new()),
        Some((Item::Array(a), _)) if a.of_tables => a
            .items
            .iter()
            .map(|e| match &e.item {
                Item::Table(t) => Ok((t, e.line)),
                _ => Err(at(e.line, format!("`{key}` must be [[{key}]] tables"))),
            })
            .collect(),
        Some((_, line)) => Err(at(line, format!("`{key}` must be [[{key}]] tables"))),
    }
}

impl Script {
    /// Reads a play script, or says what is wrong and where.
    pub fn read(source: &str) -> Result<Script, String> {
        let root = doc::parse(source).map_err(|e| e.to_string())?;
        const TABLES: [&str; 3] = ["play", "input", "shot"];
        if let Some((k, e)) = root.iter().find(|(k, _)| !TABLES.contains(k)) {
            return Err(at(
                e.line,
                format!("a play script has no table [{k}] (it has [play], [[input]] and [[shot]])"),
            ));
        }
        let (head, line) = match root.get("play") {
            Some(Entry {
                item: Item::Table(t),
                line,
                ..
            }) => (t, *line),
            _ => return Err("a play script needs a [play] table".into()),
        };
        let play = Fields::new(head, "[play]", line, &["room", "steps", "powers", "debug"])?;
        let steps = play
            .whole("steps")?
            .ok_or("[play] needs `steps`, how many steps the run takes")?
            .0;
        let powers = match play.get("powers") {
            None => Vec::new(),
            Some(e) => match &e.item {
                Item::Array(a) if !a.of_tables => a
                    .items
                    .iter()
                    .map(|p| match &p.item {
                        Item::Str(s) => Ok(s.clone()),
                        _ => Err(at(e.line, "`powers` must be move names")),
                    })
                    .collect::<Result<_, _>>()?,
                _ => return Err(at(e.line, "`powers` must be move names")),
            },
        };
        let mut inputs = Vec::new();
        for (t, line) in tables(&root, "input")? {
            let f = Fields::new(t, "an input", line, &["at", "when", "press", "hold", "for"])?;
            let trigger = f.trigger(steps)?;
            let held = match f.whole("for")? {
                Some((0, l)) => return Err(at(l, "`for` must be 1 or more steps")),
                Some((n, _)) => Some(n),
                None => None,
            };
            let (action, hold) = match (f.text("press")?, f.text("hold")?) {
                (Some(a), None) => (a, Some(held.unwrap_or(1))),
                (None, Some(a)) => (a, held),
                _ => return Err(at(line, "an input needs one of `press` or `hold`")),
            };
            inputs.push(Input {
                trigger,
                action,
                hold,
                line,
            });
        }
        let mut shots = Vec::new();
        for (t, line) in tables(&root, "shot")? {
            let f = Fields::new(t, "a shot", line, &["at", "event", "every"])?;
            let trigger = match (f.whole("at")?, f.text("event")?) {
                (Some((step, l)), None) if step >= steps => {
                    return Err(at(
                        l,
                        format!("`at = {step}` is past the run's {steps} steps"),
                    ));
                }
                (Some((step, _)), None) => Trigger::At(step),
                (None, Some(name)) => Trigger::When(name),
                _ => return Err(at(line, "a shot needs one of `at` or `event`")),
            };
            shots.push(Shot {
                trigger,
                every: f.flag("every")?,
                line,
            });
        }
        Ok(Script {
            room: play.text("room")?,
            steps,
            powers,
            debug: play.flag("debug")?,
            inputs,
            shots,
        })
    }
}
