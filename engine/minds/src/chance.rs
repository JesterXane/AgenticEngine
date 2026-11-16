//! World events by chance (`DECISIONS.md`, "Living Minds Phase 1 step 2b"): an event kind may say
//! how often it happens by chance, where and about whom, and [`chance_events`] draws them from
//! the world's entropy.
//!
//! - **A game opts in** by adding [`chance_events`] to its schedule. Without it the events
//!   document's `chance` entries do nothing, and the game sends every event itself, as before.
//! - **Each kind keeps its own time.** In a step of game time `dt`, a kind whose mean gap is
//!   `every` happens with chance `1 - e^(-dt / every)`, at most once, so how often it happens
//!   doesn't depend on the step except that a step never holds two of a kind.
//! - **Where:** one of the regions its `where` names or tags, each as likely as another.
//! - **The draws come from a stream of the set's own,** so chance events never move an NPC's
//!   draws.

use engine_core::math::exp;
use engine_ecs::message::MessageWriter;
use engine_ecs::schedule::{Res, ResMut};

use crate::data::DataError;
use crate::entropy::{Entropy, NpcStream};
use crate::events::{EventKindId, EventKinds, Happened};
use crate::feelings::GameTime;
use crate::geography::{Geography, RegionId};
use crate::known::{EntityNumber, EntityNumbers};
use crate::senses::Census;

/// One kind of event that happens by chance, with its places and subject found.
#[derive(Clone, Debug, PartialEq)]
pub struct ChanceKind {
    /// The kind, in the events document.
    pub kind: EventKindId,
    /// The mean game time between two of them, in seconds.
    pub every_seconds: f64,
    /// The regions it may happen in, in the geography's order, each once.
    pub regions: Vec<RegionId>,
    /// Who or what it is about.
    pub about: Option<EntityNumber>,
}

/// The events that happen by chance in a world, and how many have. A resource.
#[derive(Clone, Debug, PartialEq)]
pub struct ChanceEvents {
    kinds: Vec<ChanceKind>,
    /// How many of each kind in `kinds` have happened.
    happened: Vec<u64>,
    /// The stream the draws come from. Without one nothing is drawn.
    stream: Option<NpcStream>,
    /// The game time chance was last drawn up to.
    last: f64,
}

impl ChanceEvents {
    /// Finds the places and subjects of every kind that has a `chance`, or returns every one
    /// that can't be found. A place is a region of that name, and every region with that tag.
    pub fn resolve(
        kinds: &EventKinds,
        geography: &Geography,
        numbers: &EntityNumbers,
    ) -> Result<ChanceEvents, Vec<DataError>> {
        let mut errors = Vec::new();
        let mut found = Vec::new();
        for (index, kind) in kinds.kinds().iter().enumerate() {
            let Some(chance) = &kind.chance else {
                continue;
            };
            let path = format!("events[{index}].chance");
            let mut regions = Vec::new();
            for (place_index, place) in chance.places.iter().enumerate() {
                let before = regions.len();
                for (region_index, region) in geography.regions().iter().enumerate() {
                    if region.name == *place || region.tags.iter().any(|tag| tag == place) {
                        regions.push(RegionId(region_index as u8));
                    }
                }
                if regions.len() == before {
                    errors.push(DataError {
                        document: "events",
                        path: format!("{path}.where[{place_index}]"),
                        message: format!("no region is named or tagged `{place}`"),
                    });
                }
            }
            regions.sort_unstable();
            regions.dedup();
            let about = match &chance.about {
                None => None,
                Some(name) => {
                    let number = numbers.named(name);
                    if number.is_none() {
                        errors.push(DataError {
                            document: "events",
                            path: format!("{path}.about"),
                            message: format!("nothing in the start document is named `{name}`"),
                        });
                    }
                    number
                }
            };
            found.push(ChanceKind {
                kind: EventKindId(index as u16),
                every_seconds: chance.every_seconds,
                regions,
                about,
            });
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(ChanceEvents {
            happened: vec![0; found.len()],
            kinds: found,
            stream: None,
            last: 0.0,
        })
    }

    /// The kinds that happen by chance, in the events document's order.
    pub fn kinds(&self) -> &[ChanceKind] {
        &self.kinds
    }

    /// Whether no kind happens by chance.
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    /// Gives the set the stream its draws come from: one from the world's
    /// [`Entropy::new_stream`](crate::entropy::Entropy::new_stream).
    pub fn draw_from(&mut self, stream: NpcStream) {
        self.stream = Some(stream);
    }

    /// How many events of a kind have happened by chance.
    pub fn happened(&self, kind: EventKindId) -> u64 {
        self.kinds
            .iter()
            .zip(&self.happened)
            .find(|(held, _)| held.kind == kind)
            .map_or(0, |(_, &count)| count)
    }

    /// How many events have happened by chance, of every kind.
    pub fn total(&self) -> u64 {
        self.happened.iter().sum()
    }
}

/// The chance that an event whose mean gap is `every_seconds` happens at least once in `dt`
/// seconds of game time. Nothing for no time or for time run backwards.
pub fn chance_within(dt: f64, every_seconds: f64) -> f64 {
    if dt > 0.0 && every_seconds > 0.0 {
        1.0 - exp(-dt / every_seconds)
    } else {
        0.0
    }
}

/// Draws the step's chance events and sends each as a [`Happened`] message.
///
/// In a world on a map (the census has the ground) each says where it happened (decided Nov
/// 15, `DECISIONS.md`, "where a chance event happens"): where its subject stands, if it stands
/// anywhere, and then in the named place it stands in, or the drawn one if it stands in open
/// country; otherwise at the middle of the drawn place's open ground. The draws are the same
/// either way.
///
/// It needs [`GameTime`], [`Entropy`], [`ChanceEvents`] and [`Census`], and the set its stream.
/// Time that stands still or reads earlier draws nothing; chance carries on from what the clock
/// now reads.
pub fn chance_events(
    (time, census): (Res<GameTime>, Res<Census>),
    entropy: Res<Entropy>,
    mut chance: ResMut<ChanceEvents>,
    mut happened: MessageWriter<Happened>,
) {
    let chance = &mut *chance;
    let dt = time.seconds - chance.last;
    // A clock that isn't a number leaves chance where it was.
    if time.seconds.is_finite() {
        chance.last = time.seconds;
    }
    let Some(stream) = &mut chance.stream else {
        return;
    };
    if dt.is_nan() || dt <= 0.0 {
        return;
    }
    let mut rng = entropy.rng(stream);
    for (kind, count) in chance.kinds.iter().zip(&mut chance.happened) {
        // One draw a kind a step whether it happens or not, so one kind's luck never moves
        // another's.
        let roll = rng.unit_f64();
        if kind.regions.is_empty() || roll >= chance_within(dt, kind.every_seconds) {
            continue;
        }
        let drawn = kind.regions[rng.below(kind.regions.len() as u32) as usize];
        // On a map: where its subject stands, or the middle of the drawn place.
        // On several maps (map build 5): the subject's own map, or the first map that has the
        // drawn place.
        let (region, spot) = if census.grounds().is_empty() {
            (drawn, None)
        } else {
            let subject = kind.about.and_then(|about| {
                census
                    .all()
                    .iter()
                    .find(|present| present.number == Some(about))
                    .and_then(|present| census.standing_of(present.entity))
            });
            match subject {
                Some(standing) => (
                    census
                        .ground_of(standing.map())
                        .and_then(|ground| ground.place_at(standing.at()))
                        .unwrap_or(drawn),
                    Some((standing.map(), standing.at())),
                ),
                None => (
                    drawn,
                    census
                        .grounds()
                        .iter()
                        .enumerate()
                        .find_map(|(map, ground)| {
                            ground.middle_of(drawn).map(|spot| (map as u8, spot))
                        }),
                ),
            }
        };
        let mut event = Happened::of_kind(kind.kind, region);
        if let Some((map, spot)) = spot {
            event = event.at_spot_on(map, spot);
        }
        if let Some(about) = kind.about {
            event = event.about(about);
        }
        happened.send(event);
        *count += 1;
    }
}
