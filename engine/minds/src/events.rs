//! Events: how a game tells Living Minds that something happened.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Living Minds host contract, step 9"):
//! - **Event kinds come from data.** The events document names each kind and what witnessing it
//!   does: a change to the witness's feeling about the place, changes to named moods, and whether
//!   the place and whoever it is about become known.
//! - **The game sends a message,** [`Happened`]: the kind, the region, and who or what it is
//!   about. A message may add effects of its own, or carry all of them for a one-off.
//! - **Witnesses** are every awake NPC in the event's region.
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;
use engine_ecs::commands::Commands;
use engine_ecs::entity::Entity;
use engine_ecs::message::MessageReader;
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::Res;
use engine_ecs::signal::Asleep;

use crate::data::{DataError, FeelingsSchema, MAX_MOODS, Report, join, member, number, read_named};
use crate::feelings::{Drives, GameTime, Moods, SettledAt, settle_to};
use crate::gatherings::{GatheringSettings, read_gatherings};
use crate::geography::{Geography, RegionId};
use crate::known::{EntityNumber, EntityNumbers, KnownEntities};
use crate::pace::Pace;
use crate::places::{PlaceFeelings, Whereabouts};
use crate::relationships::Regard;
use crate::senses::{Census, Percepts};
use crate::sleep::Sleep;
use crate::standing::{Ground, Standing};
use crate::temperament::{self, Rate, Temperament};
use crate::tiers::Roused;

pub use crate::senses::SENSES_SET;

/// An event kind's id: its place in the events document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventKindId(pub u16);

/// What witnessing an event does to an NPC. The default does nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Witnessing {
    /// The change to the witness's feeling about the event's region: negative is fear.
    pub place_feeling: f32,
    /// The change to each of the witness's moods, in the feelings document's order.
    pub moods: [f32; MAX_MOODS],
    /// Whether the event's region, and whoever it is about, become known to the witness.
    pub makes_known: bool,
    /// Whether the event wakes the sleeping NPCs in its region, so they witness it too. An event
    /// that doesn't wake passes a sleeper by.
    pub wakes: bool,
    /// How memorable witnessing it is, from 0 to 1: the intensity of the episode it makes. At 0
    /// it is never remembered.
    pub salience: f32,
}

impl Witnessing {
    /// Both sets of effects together.
    fn and(mut self, other: &Witnessing) -> Witnessing {
        self.place_feeling += other.place_feeling;
        for (mood, more) in self.moods.iter_mut().zip(other.moods) {
            *mood += more;
        }
        self.makes_known |= other.makes_known;
        self.wakes |= other.wakes;
        self.salience = self.salience.max(other.salience);
        self
    }
}

/// How a kind of event happens by chance, as the events document says it. The places and the
/// subject are names here; [`ChanceEvents::resolve`](crate::chance::ChanceEvents::resolve) reads
/// them against the geography and the world's entities.
#[derive(Clone, Debug, PartialEq)]
pub struct Chance {
    /// The mean game time between two of them, in seconds. Above 0.
    pub every_seconds: f64,
    /// Where it may happen: regions by name, or by tag. At least one.
    pub places: Vec<String>,
    /// Who or what it is about, by the name the start document gives it.
    pub about: Option<String>,
}

/// One kind of event.
#[derive(Clone, Debug, PartialEq)]
pub struct EventKind {
    /// The kind's name, such as `wolf_attack`.
    pub name: String,
    /// What witnessing it does.
    pub effects: Witnessing,
    /// How it happens by chance, if it does. A game that wants chance events adds
    /// [`chance_events`](crate::chance::chance_events) to its schedule.
    pub chance: Option<Chance>,
    /// What a memory of this kind is told as in talk: the kind a hearer remembers it as
    /// (decided Nov 14, `DECISIONS.md`, "organic events, build 8"). A kind that tells as itself
    /// is a tale, retold fainter each time. Nothing, for a kind that isn't told.
    pub told_as: Option<EventKindId>,
    /// For a kind that is heard: the change to a hearer's regard for the one it is about,
    /// before the hearer's belief in the teller, the teller's slant and the hearer's own bend.
    pub heard: Regard,
    /// How far it carries, for a kind that is loud (decided Nov 15, `DECISIONS.md`, "trees block
    /// sight, what is loud"); nothing for a quiet one. [`hear`] reads it on a map.
    pub loud: Option<Loud>,
}

/// How far a loud thing is heard: `tiles` in the open, `through_walls` when something that can't
/// be seen through stands between. The events document's `"loud": { "tiles": 20,
/// "through_walls": 12 }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loud {
    pub tiles: f32,
    pub through_walls: f32,
}

/// The events document. A resource.
///
/// ```json
/// { "events": [
///     { "name": "wolf_attack", "place_feeling": -0.8, "moods": { "afraid": 0.9 }, "makes_known": true }
/// ] }
/// ```
///
/// Only `name` is required: what a kind leaves out has no effect. `place_feeling` and each mood
/// change are from −1 to 1.
///
/// A kind may say how it passes in talk (decided Nov 14, `DECISIONS.md`, "organic events, build
/// 8"): `"told_as": "heard_quarrel"` names the kind a hearer remembers it as, and on that kind
/// `"heard": { "regard": { "trust": -0.04, "affection": -0.04 } }` is what a hearer comes to
/// think of the one it is about. [`tell_news`](crate::gossip::tell_news) does the telling.
///
/// A kind may also happen by chance (decided Nov 13, `DECISIONS.md`, "Living Minds Phase 1 step
/// 2b"):
///
/// ```json
/// { "name": "wolf_attack", "place_feeling": -0.8,
///   "chance": { "every_seconds": 109500, "where": ["wild", "river"], "about": "wolf" } }
/// ```
///
/// `every_seconds` is the mean game time between two of them and `where` lists regions by name
/// or by tag; both are required. `about` names an entity of the start document.
#[derive(Clone, Debug, PartialEq)]
pub struct EventKinds {
    kinds: Vec<EventKind>,
    /// The `gatherings` section, if it has one (routines build 8a).
    gatherings: Option<GatheringSettings>,
}

impl EventKinds {
    /// Reads the `events` document against the game's moods, or returns every problem in it.
    pub fn parse(text: &str, feelings: &FeelingsSchema) -> Result<EventKinds, Vec<DataError>> {
        let mut report = Report::new("events");
        let mut kinds = Vec::new();
        let mut gatherings = None;
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &["events", "gatherings"]);
            if let Some(items) = report.array("", &members, "events") {
                if items.len() > usize::from(u16::MAX) {
                    report.error(
                        "events",
                        format!(
                            "has {} kinds, and an event kind's id counts to {}",
                            items.len(),
                            u16::MAX
                        ),
                    );
                }
                let mut taken = Vec::new();
                let moods = feelings.mood_names();
                // What each kind read says it is told as, by name, with where it says so.
                let mut told: Vec<(usize, String, String)> = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    let path = format!("events[{index}]");
                    if let Some((kind, told_as)) =
                        read_kind(&mut report, &path, item, &moods, &mut taken)
                    {
                        if let Some(name) = told_as {
                            told.push((kinds.len(), name, join(&path, "told_as")));
                        }
                        kinds.push(kind);
                    }
                }
                // A kind may be told as one written after it, so they are found once all are
                // read.
                for (at, name, path) in told {
                    match kinds.iter().position(|kind: &EventKind| kind.name == name) {
                        Some(place) => kinds[at].told_as = Some(EventKindId(place as u16)),
                        None => report.error(path, format!("\"{name}\" isn't an event kind")),
                    }
                }
            }
            // Gatherings (routines build 8a), each kind remembered as one of the event kinds.
            if let Some(value) = member(&members, "gatherings") {
                gatherings = read_gatherings(&mut report, value, feelings);
                for (index, kind) in gatherings
                    .iter()
                    .flat_map(|held| held.kinds.iter().enumerate())
                {
                    if let Some(name) = &kind.remember
                        && !kinds.iter().any(|known: &EventKind| known.name == *name)
                    {
                        report.error(
                            format!("gatherings.kinds[{index}].remember"),
                            format!("\"{name}\" isn't an event kind"),
                        );
                    }
                }
            }
        }
        report.finish(EventKinds { kinds, gatherings })
    }

    /// The `gatherings` section, if the document has one (routines build 8a).
    pub fn gatherings(&self) -> Option<&GatheringSettings> {
        self.gatherings.as_ref()
    }

    /// Every kind, in the document's order.
    pub fn kinds(&self) -> &[EventKind] {
        &self.kinds
    }

    /// A kind's id, by name.
    pub fn kind(&self, name: &str) -> Option<EventKindId> {
        self.kinds
            .iter()
            .position(|kind| kind.name == name)
            .map(|place| EventKindId(place as u16))
    }

    /// A kind, by id.
    pub fn get(&self, id: EventKindId) -> Option<&EventKind> {
        self.kinds.get(usize::from(id.0))
    }
}

fn read_kind(
    report: &mut Report,
    path: &str,
    item: &Json,
    moods: &[&str],
    taken: &mut Vec<(String, String)>,
) -> Option<(EventKind, Option<String>)> {
    let entry = report.object(path, item)?;
    report.keys(
        path,
        entry,
        &[
            "name",
            "place_feeling",
            "moods",
            "makes_known",
            "wakes",
            "salience",
            "chance",
            "told_as",
            "heard",
            "loud",
        ],
    );
    let name = report
        .required(path, entry, "name")
        .and_then(|value| report.name(join(path, "name"), value, taken));
    let place_feeling = match member(entry, "place_feeling") {
        None => Some(0.0),
        Some(value) => {
            let change = number(value).filter(|change| (-1.0..=1.0).contains(change));
            if change.is_none() {
                report.error(
                    join(path, "place_feeling"),
                    format!(
                        "has to be a number from -1 to 1, and is {}",
                        value.to_text()
                    ),
                );
            }
            change.map(|change| change as f32)
        }
    };
    let moods = read_named(
        report,
        path,
        entry,
        "moods",
        "mood",
        moods,
        Some((-1.0, 1.0)),
    );
    let mut flag = |key: &str| match member(entry, key) {
        None => Some(false),
        Some(value) => {
            let flag = value.as_bool();
            if flag.is_none() {
                report.error(
                    join(path, key),
                    format!("has to be true or false, and is {}", value.to_text()),
                );
            }
            flag
        }
    };
    let (makes_known, wakes) = (flag("makes_known"), flag("wakes"));
    let salience = match member(entry, "salience") {
        None => Some(0.0),
        Some(value) => {
            let salience = number(value).filter(|salience| (0.0..=1.0).contains(salience));
            if salience.is_none() {
                report.error(
                    join(path, "salience"),
                    format!("has to be a number from 0 to 1, and is {}", value.to_text()),
                );
            }
            salience.map(|salience| salience as f32)
        }
    };
    let chance = match member(entry, "chance") {
        None => Some(None),
        Some(value) => read_chance(report, &join(path, "chance"), value).map(Some),
    };
    let told_as = match member(entry, "told_as") {
        None => Some(None),
        Some(value) => match value.as_str().filter(|name| !name.is_empty()) {
            Some(name) => Some(Some(name.to_owned())),
            None => {
                report.error(
                    join(path, "told_as"),
                    format!("has to be an event kind's name, and is {}", value.to_text()),
                );
                None
            }
        },
    };
    let heard = match member(entry, "heard") {
        None => Some(Regard::default()),
        Some(value) => read_heard(report, &join(path, "heard"), value),
    };
    let loud = match member(entry, "loud") {
        None => Some(None),
        Some(value) => read_loud(report, &join(path, "loud"), value).map(Some),
    };
    Some((
        EventKind {
            name: name?,
            effects: Witnessing {
                place_feeling: place_feeling?,
                moods: moods?,
                makes_known: makes_known?,
                wakes: wakes?,
                salience: salience?,
            },
            chance: chance?,
            told_as: None,
            heard: heard?,
            loud: loud?,
        },
        told_as?,
    ))
}

/// Reads a kind's `loud`: how far it is heard in the open, above 0, and through walls, from 0 to
/// as far as in the open.
fn read_loud(report: &mut Report, path: &str, value: &Json) -> Option<Loud> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["tiles", "through_walls"]);
    let tiles = report.required(path, written, "tiles").and_then(|value| {
        let tiles = number(value).filter(|tiles| *tiles > 0.0 && tiles.is_finite());
        if tiles.is_none() {
            report.error(
                join(path, "tiles"),
                format!("has to be a number above 0, and is {}", value.to_text()),
            );
        }
        tiles
    });
    let through_walls = report
        .required(path, written, "through_walls")
        .and_then(|value| {
            let far = number(value).filter(|far| {
                *far >= 0.0 && far.is_finite() && tiles.is_none_or(|tiles| *far <= tiles)
            });
            if far.is_none() {
                report.error(
                    join(path, "through_walls"),
                    format!(
                        "has to be a number from 0 to as far as `tiles`, and is {}",
                        value.to_text()
                    ),
                );
            }
            far
        });
    Some(Loud {
        tiles: tiles? as f32,
        through_walls: through_walls? as f32,
    })
}

/// Reads a kind's `heard`: the change to a hearer's regard for the one it is about.
fn read_heard(report: &mut Report, path: &str, value: &Json) -> Option<Regard> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["regard"]);
    let Some(value) = member(written, "regard") else {
        return Some(Regard::default());
    };
    let regard_path = join(path, "regard");
    let parts = report.object(&regard_path, value)?;
    report.keys(&regard_path, parts, &["trust", "affection", "fear"]);
    let mut part = |key: &str| match member(parts, key) {
        None => Some(0.0),
        Some(value) => {
            let change = number(value).filter(|change| (-1.0..=1.0).contains(change));
            if change.is_none() {
                report.error(
                    join(&regard_path, key),
                    format!(
                        "has to be a number from -1 to 1, and is {}",
                        value.to_text()
                    ),
                );
            }
            change.map(|change| change as f32)
        }
    };
    let (trust, affection, fear) = (part("trust"), part("affection"), part("fear"));
    Some(Regard {
        trust: trust?,
        affection: affection?,
        fear: fear?,
    })
}

/// Reads a kind's `chance`, reporting every problem in it.
fn read_chance(report: &mut Report, path: &str, value: &Json) -> Option<Chance> {
    let entry = report.object(path, value)?;
    report.keys(path, entry, &["every_seconds", "where", "about"]);
    let every_seconds = report
        .required(path, entry, "every_seconds")
        .and_then(|value| {
            let every = number(value).filter(|every| *every > 0.0 && every.is_finite());
            if every.is_none() {
                report.error(
                    join(path, "every_seconds"),
                    format!("has to be a number above 0, and is {}", value.to_text()),
                );
            }
            every
        });
    let places = report.array(path, entry, "where").and_then(|items| {
        let at = join(path, "where");
        if items.is_empty() {
            report.error(at, "has to list at least one region or tag");
            return None;
        }
        let mut places = Vec::new();
        let mut all = true;
        for (index, item) in items.iter().enumerate() {
            match item.as_str().filter(|place| !place.is_empty()) {
                Some(place) => places.push(place.to_owned()),
                None => {
                    all = false;
                    report.error(
                        format!("{at}[{index}]"),
                        format!(
                            "has to be a region's name or a tag, and is {}",
                            item.to_text()
                        ),
                    );
                }
            }
        }
        all.then_some(places)
    });
    let about = match member(entry, "about") {
        None => Some(None),
        Some(value) => {
            let name = value.as_str().filter(|name| !name.is_empty());
            if name.is_none() {
                report.error(
                    join(path, "about"),
                    format!("has to be an entity's name, and is {}", value.to_text()),
                );
            }
            name.map(|name| Some(name.to_owned()))
        }
    };
    Some(Chance {
        every_seconds: every_seconds?,
        places: places?,
        about: about?,
    })
}

/// Something happened. A message the game sends, with `world.send_message` or a `MessageWriter`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Happened {
    /// Where it happened.
    pub region: RegionId,
    /// Who or what it was about, if the game's data names it.
    pub about: Option<EntityNumber>,
    /// The kind of event, from the events document. `None` for a one-off.
    pub kind: Option<EventKindId>,
    /// Effects of this message's own, added to the kind's.
    pub extra: Witnessing,
    /// Up to two entities the event passes by, though they are there: the two an act was
    /// between, who take the act itself and are not its witnesses.
    pub apart: [Option<Entity>; 2],
    /// Where on the map it happened, in a world on a map; nothing elsewhere.
    pub spot: Option<(f32, f32)>,
    /// The map it happened on, by its place among the world's maps (map build 5).
    pub spot_map: u8,
}

impl Happened {
    /// Leaves two entities out: neither witnesses the event nor remembers it.
    pub fn apart_from(mut self, one: Entity, other: Entity) -> Happened {
        self.apart = [Some(one), Some(other)];
        self
    }

    /// Whether the event passes an entity by.
    pub fn passes_by(&self, entity: Entity) -> bool {
        self.apart.contains(&Some(entity))
    }

    /// Whether one in region `here` takes this event as a witness, by where it happened (the
    /// walkable village, map build 4): an act between two is taken, on a map, by the awake
    /// minds that perceive either of the two, wherever they are (decided Nov 15, a mind knows
    /// only what its eyes see); everything else, and everyone off a map or asleep, by region.
    ///
    /// An event with a spot, on the `ground` of a world on a map, is taken by the awake minds
    /// whose eyes see the spot, and by no sleeper: on a map sleepers wake by hearing ([`hear`]).
    pub fn reaches(
        &self,
        here: RegionId,
        standing: Option<&Standing>,
        asleep: bool,
        percepts: Option<&Percepts>,
        ground: Option<&Ground>,
    ) -> bool {
        let between = self.apart.iter().any(Option::is_some);
        match (standing, percepts) {
            (Some(_), Some(percepts)) if between && !asleep => percepts
                .iter()
                .any(|percept| self.apart.contains(&Some(percept.entity))),
            _ => match (ground, standing, self.spot) {
                (Some(ground), Some(standing), Some(spot)) => {
                    !asleep && standing.map() == self.spot_map && ground.sees(standing, spot)
                }
                _ => self.region == here,
            },
        }
    }

    /// Says where on the map it happened: the first of the world's maps.
    pub fn at_spot(self, spot: (f32, f32)) -> Happened {
        self.at_spot_on(0, spot)
    }

    /// Says where it happened: on the map of this place among the world's maps, at `spot`.
    pub fn at_spot_on(mut self, map: u8, spot: (f32, f32)) -> Happened {
        self.spot = Some(spot);
        self.spot_map = map;
        self
    }

    /// An event of a kind from the events document.
    pub fn of_kind(kind: EventKindId, region: RegionId) -> Happened {
        Happened {
            region,
            about: None,
            kind: Some(kind),
            extra: Witnessing::default(),
            apart: [None; 2],
            spot: None,
            spot_map: 0,
        }
    }

    /// A one-off event, with all its effects in the message.
    pub fn one_off(region: RegionId, effects: Witnessing) -> Happened {
        Happened {
            region,
            about: None,
            kind: None,
            extra: effects,
            apart: [None; 2],
            spot: None,
            spot_map: 0,
        }
    }

    /// Says who or what the event was about.
    pub fn about(mut self, number: EntityNumber) -> Happened {
        self.about = Some(number);
        self
    }

    /// Adds effects of the message's own to its kind's.
    pub fn with_extra(mut self, extra: Witnessing) -> Happened {
        self.extra = extra;
        self
    }

    /// Everything witnessing this event does: its kind's effects and its own together. A kind the
    /// document lacks adds nothing.
    pub fn effects(&self, kinds: &EventKinds) -> Witnessing {
        self.kind
            .and_then(|kind| kinds.get(kind))
            .map_or(Witnessing::default(), |kind| kind.effects)
            .and(&self.extra)
    }
}

/// An NPC as an event can change it. Every part is optional. Naming `Asleep` is what lets an
/// event that wakes reach a sleeper.
type Witness<'a> = (
    Entity,
    &'a Whereabouts,
    Option<&'a mut PlaceFeelings>,
    Option<&'a mut KnownEntities>,
    // When its feelings were last settled, the pace they fade at, and its temperament.
    (
        Option<&'a mut SettledAt>,
        Option<&'a Pace>,
        Option<&'a Temperament>,
    ),
    Option<&'a mut Drives>,
    Option<&'a mut Moods>,
    // Whether it sleeps, and on a map where it stands and what it perceives; and its own sleep
    // (routines build 5: an event that wakes rouses it, and it witnesses as one woken).
    (
        Has<Asleep>,
        Option<&'a Standing>,
        Option<&'a Percepts>,
        Option<&'a mut Sleep>,
    ),
);

/// Applies every [`Happened`] message to every NPC in its region that is awake (on a map, an act
/// between two to the awake minds that see it: [`Happened::reaches`]), and, for an event
/// that wakes, to the sleepers there too, which it wakes.
///
/// A game adds it to a step phase as `witness.in_set(SENSES_SET)`, **without tick rates**: an
/// event has to reach every NPC in the step it happens. It needs the [`GameTime`], [`EventKinds`],
/// [`Geography`], [`EntityNumbers`] and [`FeelingsSchema`] resources. An NPC takes what it has the
/// parts for. Its drives and moods are brought up to the present before a mood changes, so
/// `witness` and `settle_feelings` need an order between them in a schedule.
///
/// A woken sleeper is awake for the systems ordered after this one in the step. If it is a Far
/// mind, the `tier` system puts it back to sleep at the next step.
#[expect(
    clippy::too_many_arguments,
    reason = "a system's parameters say what it touches, and the ECS allows eight"
)]
pub fn witness(
    (time, census): (Res<GameTime>, Res<Census>),
    kinds: Res<EventKinds>,
    geography: Res<Geography>,
    numbers: Res<EntityNumbers>,
    schema: Res<FeelingsSchema>,
    mut happened: MessageReader<Happened>,
    mut commands: Commands,
    mut npcs: Query<Witness<'_>>,
) {
    // Each event with its kind's effects and its own together.
    let events: Vec<(Happened, Witnessing)> = happened
        .read()
        .map(|event| (*event, event.effects(&kinds)))
        .collect();
    if events.is_empty() {
        return;
    }
    let now = time.seconds;
    let at = geography.at(now);
    // Whether any mood scales events at all. Where none does, nothing below differs from an
    // event landing as it is.
    let shaped = schema.moods_shape_events();
    npcs.for_each(
        |(
            entity,
            whereabouts,
            mut places,
            mut known,
            (mut settled, pace, temperament),
            mut drives,
            mut moods,
            (asleep, standing, percepts, mut sleep),
        )| {
            // Asleep in its own sleep it sees nothing, as a mind asleep in its tier: only an event
            // that wakes reaches it, and wakes it (routines build 5).
            let sleeping = sleep.as_deref().is_some_and(Sleep::asleep);
            let mut roused = false;
            for (event, effects) in &events {
                if !event.reaches(
                    whereabouts.0,
                    standing,
                    asleep || sleeping,
                    percepts,
                    standing.and_then(|standing| census.ground_of(standing.map())),
                ) || event.passes_by(entity)
                {
                    continue;
                }
                if asleep || sleeping {
                    if !effects.wakes {
                        continue;
                    }
                    if asleep && !roused {
                        commands.signal(entity, Roused);
                        roused = true;
                    }
                    if let Some(sleep) = sleep.as_deref_mut() {
                        sleep.rouse();
                    }
                }
                // How the witness's moods, as they are when the event lands, scale it: a fright
                // by what each mood does to frights, a comfort by what each does to comforts.
                // An event that changes no place feeling is neither, and lands as it is.
                let mut scale = 1.0;
                if shaped
                    && effects.place_feeling != 0.0
                    && let Some(moods) = moods.as_deref_mut()
                {
                    if let Some(settled) = settled.as_deref_mut() {
                        settle_to(
                            now,
                            &schema,
                            pace.copied().unwrap_or_default(),
                            settled,
                            drives.as_deref_mut(),
                            Some(&mut *moods),
                        );
                    }
                    scale = schema.event_scale(moods.values(), effects.place_feeling < 0.0);
                }
                if effects.place_feeling != 0.0
                    && let Some(places) = places.as_deref_mut()
                {
                    // A fearless NPC takes less fright, an easily pleased one more comfort.
                    let change = temperament::felt(temperament, effects.place_feeling) * scale;
                    places.feel(event.region, change, at);
                }
                if effects.moods.iter().any(|&change| change != 0.0)
                    && let Some(moods) = moods.as_deref_mut()
                {
                    if let Some(settled) = settled.as_deref_mut() {
                        settle_to(
                            now,
                            &schema,
                            pace.copied().unwrap_or_default(),
                            settled,
                            drives.as_deref_mut(),
                            Some(&mut *moods),
                        );
                    }
                    let swing = temperament::of(temperament, Rate::MoodSwing);
                    for (index, &change) in effects.moods.iter().enumerate() {
                        if change != 0.0 {
                            moods.add(index, change * swing * scale);
                        }
                    }
                }
                if effects.makes_known
                    && let Some(known) = known.as_deref_mut()
                {
                    if let Some(region) = numbers.of_region(event.region) {
                        known.learn(region);
                    }
                    if let Some(about) = event.about {
                        known.learn(about);
                    }
                }
            }
        },
    );
}

/// A mind as it may hear: where it stands and is, what it perceives, whether it sleeps, and the
/// feelings a heard thing touches.
type Hearer<'a> = (
    Entity,
    &'a Whereabouts,
    &'a mut Standing,
    Option<&'a Percepts>,
    Has<Asleep>,
    Option<&'a mut Moods>,
    (
        Option<&'a mut SettledAt>,
        Option<&'a Pace>,
        Option<&'a mut Drives>,
    ),
    // Its temperament, and its own sleep, which a loud thing heard rouses (routines build 5).
    (Option<&'a Temperament>, Option<&'a mut Sleep>),
);

/// The share of a loud thing's mood that one who hears it and doesn't see it takes (decided
/// Nov 15, `DECISIONS.md`, "what hearing does": about half).
pub const HEARD_SHARE: f32 = 0.5;

/// Hearing, on a map (decided Nov 15, `DECISIONS.md`, "map build 3, where a mind stands" and
/// "what hearing does"). For every [`Happened`] event of a [`Loud`] kind that has a spot, every
/// mind with a [`Standing`] that doesn't take it by sight ([`Happened::reaches`]) and is within
/// its hearing (its `tiles` when nothing that can't be seen through stands between, its
/// `through_walls` when something does) turns to face the spot and takes [`HEARD_SHARE`] of the
/// event's moods, as its temperament takes moods; and a sleeper among them wakes. It takes no
/// place feeling and no memory, and learns nothing of who.
///
/// A game adds it to a step phase as `hear.in_set(SENSES_SET).after("witness")`, **without tick
/// rates**. It needs the [`GameTime`], [`Census`], [`EventKinds`] and [`FeelingsSchema`]
/// resources. In a world with no map it does nothing.
pub fn hear(
    (time, census): (Res<GameTime>, Res<Census>),
    kinds: Res<EventKinds>,
    schema: Res<FeelingsSchema>,
    mut happened: MessageReader<Happened>,
    mut commands: Commands,
    mut npcs: Query<Hearer<'_>>,
) {
    if census.grounds().is_empty() {
        happened.read().for_each(drop);
        return;
    }
    // The loud events with a spot, with how far each carries and its moods.
    let loud: Vec<(Happened, Loud, Witnessing)> = happened
        .read()
        .filter_map(|event| {
            let loud = event.kind.and_then(|kind| kinds.get(kind))?.loud?;
            event.spot?;
            Some((*event, loud, event.effects(&kinds)))
        })
        .collect();
    if loud.is_empty() {
        return;
    }
    let now = time.seconds;
    npcs.for_each(
        |(
            entity,
            whereabouts,
            standing,
            percepts,
            asleep,
            mut moods,
            (mut settled, pace, mut drives),
            (temperament, mut sleep),
        )| {
            // Asleep in its own sleep, it sees nothing, so whatever is loud enough it hears.
            let sleeping = sleep.as_deref().is_some_and(Sleep::asleep);
            let mut roused = false;
            for (event, carries, effects) in &loud {
                let Some(spot) = event.spot else {
                    continue;
                };
                let Some(ground) = census.ground_of(standing.map()) else {
                    continue;
                };
                // On another map, heard through the door between them, if one joins them, and
                // turned to that door (map build 5).
                if event.spot_map != standing.map() {
                    let Some((far, clear)) = census.heard_through(standing, (event.spot_map, spot))
                    else {
                        continue;
                    };
                    let reach = if clear {
                        carries.tiles
                    } else {
                        carries.through_walls
                    };
                    if event.passes_by(entity) || far > reach {
                        continue;
                    }
                    let at = standing.at();
                    if let Some(door) = census.doorway(standing.map(), event.spot_map) {
                        standing.face((door.0 - at.0, door.1 - at.1));
                    }
                } else {
                    if event.passes_by(entity)
                        || event.reaches(
                            whereabouts.0,
                            Some(&*standing),
                            asleep || sleeping,
                            percepts,
                            Some(ground),
                        )
                    {
                        continue;
                    }
                    let at = standing.at();
                    let (across, down) = (spot.0 - at.0, spot.1 - at.1);
                    let far =
                        engine_core::math::sqrt(f64::from(across * across + down * down)) as f32;
                    let reach = if ground.clear_between(at, spot) {
                        carries.tiles
                    } else {
                        carries.through_walls
                    };
                    if far > reach {
                        continue;
                    }
                    standing.face((across, down));
                }
                if asleep && !roused {
                    commands.signal(entity, Roused);
                    roused = true;
                }
                // A sleeper within hearing wakes, whatever the thing (decided Nov 15, "Loud
                // things wake those who hear them").
                if let Some(sleep) = sleep.as_deref_mut() {
                    sleep.rouse();
                }
                if effects.moods.iter().any(|&change| change != 0.0)
                    && let Some(moods) = moods.as_deref_mut()
                {
                    if let Some(settled) = settled.as_deref_mut() {
                        settle_to(
                            now,
                            &schema,
                            pace.copied().unwrap_or_default(),
                            settled,
                            drives.as_deref_mut(),
                            Some(&mut *moods),
                        );
                    }
                    let swing = temperament::of(temperament, Rate::MoodSwing);
                    for (index, &change) in effects.moods.iter().enumerate() {
                        if change != 0.0 {
                            moods.add(index, change * HEARD_SHARE * swing);
                        }
                    }
                }
            }
        },
    );
}
