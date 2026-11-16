//! The episodes part: an NPC's eight salient memories.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Living Minds episodes, step 12"), the rule the owner approved:
//! - **An episode** is what happened, where, who it was about, how it felt, how intense, and when.
//!   16 bytes; an NPC holds eight.
//! - **Intensity** is the event's salience, from the events document, faded since in closed form.
//! - **Admission:** the same event again renews its episode. Otherwise an episode takes a free
//!   slot, or displaces the faintest held if it is more intense. A neural salience net replaces
//!   this hand-written rule in a later phase.
//! - **Folding in:** a displaced episode leaves a residue in the feeling about its place and, if
//!   it was about someone, in fear of them or affection for them. The details fade, the feeling
//!   stays.
//!
//! The part's set is [`Part::Episodes`](crate::Part::Episodes). Details: `docs/spec/minds.md`.

use engine_core::json::Json;
use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::message::MessageReader;
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::Res;
use engine_ecs::signal::Asleep;

use crate::data::{DataError, Report, read_number, read_rate};
use crate::events::{EventKindId, EventKinds, Happened};
use crate::feelings::{GameTime, fade};
use crate::geography::{Geography, RegionId};
use crate::known::EntityNumber;
use crate::places::{PlaceFeelings, PlaceTime, Whereabouts};
use crate::relationships::{Regard, Relationships};
use crate::senses::Census;
use crate::senses::Percepts;
use crate::standing::Standing;
use crate::temperament::{self, Rate, Temperament};

/// How many episodes an NPC holds.
pub const SLOTS: usize = 8;

/// The episodes document: a game's own values for how memories fade and fold in. A resource.
///
/// ```json
/// { "half_life_seconds": 604800, "consolidation": 0.5 }
/// ```
///
/// The fade rate is given as `half_life_seconds` or as `rate_per_second`, never both. Both values
/// are required.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EpisodeSettings {
    /// The rate an episode's intensity fades at: the spec's λ, per second of game time.
    pub rate_per_second: f64,
    /// How much of a displaced episode folds into feeling. 0 to 1.
    pub consolidation: f32,
}

impl EpisodeSettings {
    /// Reads the `episodes` document, or returns every problem in it.
    pub fn parse(text: &str) -> Result<EpisodeSettings, Vec<DataError>> {
        let mut report = Report::new("episodes");
        let mut settings = EpisodeSettings {
            rate_per_second: 0.0,
            consolidation: 0.0,
        };
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys(
                "",
                &members,
                &["half_life_seconds", "rate_per_second", "consolidation"],
            );
            if let Some(rate) = read_rate(&mut report, "", &members) {
                settings.rate_per_second = rate;
            }
            let within = |share: f64| (0.0..=1.0).contains(&share);
            if let Some(share) = read_number(
                &mut report,
                &members,
                "consolidation",
                within,
                "a number from 0 to 1",
            ) {
                settings.consolidation = share as f32;
            }
        }
        report.finish(settings)
    }
}

/// One salient memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Episode {
    /// The kind of event, or nothing for a one-off.
    pub what: Option<EventKindId>,
    /// Where it happened.
    pub place: RegionId,
    /// Who or what it was about, if the game's data names it.
    pub who: Option<EntityNumber>,
    /// How it felt: the event's change to the place feeling, from −1, frightening, to 1.
    pub felt: f32,
    /// How intense it was at `when`, from 0 to 1. [`intensity_at`] gives it now.
    pub intensity: f32,
    /// The game time it was admitted or last renewed.
    pub when: f64,
}

/// An episode's intensity at game time `now`: what it was admitted at, faded since.
pub fn intensity_at(episode: &Episode, now: f64, rate_per_second: f64) -> f32 {
    fade(episode.intensity, rate_per_second, now - episode.when)
}

/// What became of an episode offered to [`Episodes::admit`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Admission {
    /// It took a free slot.
    TookASlot,
    /// The NPC already held this what, where and who, and that episode was renewed.
    Renewed,
    /// It displaced the faintest episode held, which is returned at the intensity it had come to.
    Displaced(Episode),
    /// It was no more intense than the faintest held.
    NotRemembered,
}

/// No number, in the stored form.
const NOBODY: u32 = u32::MAX;
/// No kind, in the stored form.
const NO_KIND: u16 = u16::MAX;
/// The stored number that stands for an intensity of 1.
const FULL: f32 = 65_535.0;
/// The stored number that stands for a feeling of 1.
const FELT_ONE: f32 = 127.0;

/// An episode as it is stored: 16 bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slot {
    who: u32,
    /// Game seconds. An `f32` is exact to the second up to about 190 game days, and to about a
    /// minute at 30 game years, which is finer than an episode's fading needs.
    when: f32,
    what: u16,
    intensity: u16,
    place: u8,
    felt: i8,
    used: bool,
}

impl Slot {
    const EMPTY: Slot = Slot {
        who: NOBODY,
        when: 0.0,
        what: NO_KIND,
        intensity: 0,
        place: 0,
        felt: 0,
        used: false,
    };

    fn store(episode: &Episode) -> Slot {
        let unit = |value: f32| {
            if value.is_nan() {
                0.0
            } else {
                value.clamp(0.0, 1.0)
            }
        };
        let signed = if episode.felt.is_nan() {
            0.0
        } else {
            episode.felt.clamp(-1.0, 1.0)
        };
        Slot {
            who: episode.who.map_or(NOBODY, |who| who.0),
            when: episode.when as f32,
            what: episode.what.map_or(NO_KIND, |what| what.0),
            intensity: (unit(episode.intensity) * FULL).round() as u16,
            place: episode.place.0,
            felt: (signed * FELT_ONE).round() as i8,
            used: true,
        }
    }

    fn episode(&self) -> Episode {
        Episode {
            what: (self.what != NO_KIND).then_some(EventKindId(self.what)),
            place: RegionId(self.place),
            who: (self.who != NOBODY).then_some(EntityNumber(self.who)),
            felt: f32::from(self.felt) / FELT_ONE,
            intensity: f32::from(self.intensity) / FULL,
            when: f64::from(self.when),
        }
    }

    /// Whether this slot holds the same what, where and who as another.
    fn same_memory(&self, other: &Slot) -> bool {
        self.used && self.what == other.what && self.place == other.place && self.who == other.who
    }
}

/// An NPC's salient memories: up to [`SLOTS`] episodes. 136 bytes: the spec's 128, and 8 more
/// for two things of the NPC's own.
/// - **The fade rate it was last given,** so it can say how strong a memory is now without the
///   episodes document (`DECISIONS.md`, "Living Minds gossip, alarm outruns calm and witnesses
///   hold on").
/// - **Its pace,** a multiplier on that rate (`DECISIONS.md`, "Living Minds, each NPC's pace").
///
/// A component, in a sparse set.
#[derive(Clone, Debug, PartialEq)]
pub struct Episodes {
    slots: [Slot; SLOTS],
    /// The document's rate its episodes fade at, per second of game time: the one
    /// [`admit`](Episodes::admit) was last given, kept to an `f32`'s seven digits.
    rate_per_second: f32,
    /// The NPC's own multiplier on that rate: 1 is the document's rate.
    pace: f32,
}

impl Component for Episodes {
    const STORAGE: Storage = Storage::Sparse;
}

impl Default for Episodes {
    /// No memories.
    fn default() -> Self {
        Episodes {
            slots: [Slot::EMPTY; SLOTS],
            rate_per_second: 0.0,
            pace: 1.0,
        }
    }
}

impl Episodes {
    /// How many episodes are held.
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.used).count()
    }

    /// Whether none is held.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every episode held, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = Episode> + '_ {
        self.slots
            .iter()
            .filter(|slot| slot.used)
            .map(Slot::episode)
    }

    /// The rate these episodes fade at, per second of game time: the rate
    /// [`admit`](Episodes::admit) was last given, times the NPC's pace.
    fn rate(&self) -> f64 {
        f64::from(self.rate_per_second) * f64::from(self.pace)
    }

    /// The NPC's own multiplier on the rate its memories fade at. 1 unless it was set.
    pub fn pace(&self) -> f32 {
        self.pace
    }

    /// Changes the multiplier on the rate these memories fade at: 1 is the document's rate, 0.5
    /// half as fast, 0 never. Below 0 is taken as 0, and what isn't a finite number as 1.
    ///
    /// Each episode is first brought up to game time `now` at the old pace: its intensity becomes
    /// what it has faded to and its time `now`. So what has faded stays faded, and only the time
    /// after fades at the new pace. A game calls [`set_pace`](crate::pace::set_pace), which does
    /// this for an NPC's every part.
    pub fn set_pace(&mut self, pace: f32, now: f64) {
        let rate = self.rate();
        for slot in self.slots.iter_mut().filter(|slot| slot.used) {
            let held = slot.episode();
            if now > held.when {
                *slot = Slot::store(&Episode {
                    intensity: intensity_at(&held, now, rate),
                    when: now,
                    ..held
                });
            }
        }
        self.pace = crate::pace::multiplier(pace);
    }

    /// Every episode held, in slot order, each at the intensity it has faded to by game time
    /// `now`, at the rate [`admit`](Episodes::admit) was last given and the NPC's pace.
    pub fn as_of(&self, now: f64) -> Vec<Episode> {
        let rate = self.rate();
        self.iter()
            .map(|episode| Episode {
                intensity: intensity_at(&episode, now, rate),
                ..episode
            })
            .collect()
    }

    /// How strong the NPC's fright of a place is at game time `now`, from 0 to 1: the intensity
    /// of its strongest frightening episode there (one that felt below 0), faded at the rate
    /// [`admit`](Episodes::admit) was last given and the NPC's pace. 0 with none.
    pub fn strongest_fright_at(&self, place: RegionId, now: f64) -> f32 {
        let rate = self.rate();
        self.iter()
            .filter(|episode| episode.place == place && episode.felt < 0.0)
            .map(|episode| intensity_at(&episode, now, rate))
            .fold(0.0, f32::max)
    }

    /// Forgets every episode of one kind about one named entity. Returns whether there was any.
    pub fn forget_about(&mut self, who: EntityNumber, what: EventKindId) -> bool {
        let mut forgot = false;
        for slot in &mut self.slots {
            if slot.used && slot.who == who.0 && slot.what == what.0 {
                *slot = Slot::EMPTY;
                forgot = true;
            }
        }
        forgot
    }

    /// Offers an episode at game time `now`:
    /// 1. If one with the same what, where and who is held, it is renewed: its intensity becomes
    ///    the higher of what it has faded to and the new one's, and its time `now`.
    /// 2. Else it takes a free slot, if there is one.
    /// 3. Else, if it is more intense than the faintest held, it displaces that one, which comes
    ///    back at the intensity it had faded to. Among equally faint, the earliest slot goes.
    ///
    /// `rate_per_second` is the episodes document's rate. What is held fades at it times the
    /// NPC's pace, and the component remembers it.
    pub fn admit(&mut self, episode: Episode, now: f64, rate_per_second: f64) -> Admission {
        self.rate_per_second = rate_per_second as f32;
        // The rate as it was given, so a steady NPC's memories are admitted exactly as before.
        let rate_per_second = rate_per_second * f64::from(self.pace);
        let new = Slot::store(&episode);
        if let Some(held) = self.slots.iter_mut().find(|slot| slot.same_memory(&new)) {
            let faded = intensity_at(&held.episode(), now, rate_per_second);
            let renewed = Episode {
                intensity: faded.max(episode.intensity),
                when: now,
                ..episode
            };
            *held = Slot::store(&renewed);
            return Admission::Renewed;
        }
        if let Some(free) = self.slots.iter_mut().find(|slot| !slot.used) {
            *free = new;
            return Admission::TookASlot;
        }
        let now_at = |slot: &Slot| intensity_at(&slot.episode(), now, rate_per_second);
        let mut faintest = 0;
        for place in 1..SLOTS {
            if now_at(&self.slots[place]) < now_at(&self.slots[faintest]) {
                faintest = place;
            }
        }
        let faded = now_at(&self.slots[faintest]);
        if new.episode().intensity <= faded {
            return Admission::NotRemembered;
        }
        let evicted = Episode {
            intensity: faded,
            ..self.slots[faintest].episode()
        };
        self.slots[faintest] = new;
        Admission::Displaced(evicted)
    }
}

/// Folds a displaced episode into feeling. `evicted.intensity` is the intensity it had come to,
/// as [`Admission::Displaced`] gives it, and the strength is that × `consolidation`.
///
/// - The feeling about its place moves by strength × how it felt.
/// - If it was about someone an entity stands for (`who`): a frightening episode adds strength ×
///   its fright to fear of them, and a comforting one strength × its comfort to affection for
///   them. This may open a relationship slot, and so may evict the weakest relationship.
pub fn fold(
    evicted: &Episode,
    settings: &EpisodeSettings,
    places: Option<&mut PlaceFeelings>,
    at: PlaceTime,
    relationships: Option<&mut Relationships>,
    who: Option<Entity>,
) {
    let strength = evicted.intensity * settings.consolidation;
    if strength <= 0.0 || evicted.felt == 0.0 {
        return;
    }
    if let Some(places) = places {
        places.feel(evicted.place, strength * evicted.felt, at);
    }
    if let (Some(relationships), Some(who)) = (relationships, who) {
        let change = if evicted.felt < 0.0 {
            Regard {
                fear: strength * -evicted.felt,
                ..Regard::default()
            }
        } else {
            Regard {
                affection: strength * evicted.felt,
                ..Regard::default()
            }
        };
        relationships.adjust(who, change);
    }
}

/// Something one NPC lived through and is to remember, as nobody else there does: its side of an
/// act between two (decided Nov 14, `DECISIONS.md`, "organic events, build 3").
/// [`land_acts`](crate::decisions::land_acts) sends it and [`remember`] lays the memory down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lived {
    /// Who remembers it.
    pub by: Entity,
    /// What it is remembered as: an event kind, whose salience is the memory's strength and
    /// whose place feeling how it felt.
    pub what: EventKindId,
    /// Where it happened.
    pub place: RegionId,
    /// Whom it was with.
    pub who: Option<EntityNumber>,
    /// How much of the kind's salience the memory has: 1 for something lived through, less for
    /// a tale heard (decided Nov 14, `DECISIONS.md`, "organic events, build 8").
    pub share: f32,
}

/// An NPC as an event can be remembered by it. Naming `Asleep` is what lets an event that wakes
/// reach a sleeper.
type Rememberer<'a> = (
    Entity,
    &'a Whereabouts,
    &'a mut Episodes,
    Option<&'a mut PlaceFeelings>,
    Option<&'a mut Relationships>,
    Option<&'a Temperament>,
    // Whether it sleeps, and on a map where it stands and what it perceives.
    (Has<Asleep>, Option<&'a Standing>, Option<&'a Percepts>),
);

/// Offers every [`Happened`] event that has a salience to the episodes of every NPC in its region
/// that is awake (on a map, an act between two to the awake minds that see it:
/// [`Happened::reaches`]), and of the sleepers too if the event wakes. A displaced episode is
/// folded in.
///
/// A game adds it to a step phase, in the episodes set, after `witness` and **without tick
/// rates**: `remember.in_set(Part::Episodes.set_name()).after("witness")`. It needs the
/// [`GameTime`], [`EventKinds`], [`Geography`], [`EpisodeSettings`] and [`Census`] resources. An
/// NPC needs [`Whereabouts`] and [`Episodes`]; folding in uses [`PlaceFeelings`] and
/// [`Relationships`] if it has them.
pub fn remember(
    time: Res<GameTime>,
    kinds: Res<EventKinds>,
    geography: Res<Geography>,
    settings: Res<EpisodeSettings>,
    census: Res<Census>,
    mut happened: MessageReader<Happened>,
    mut npcs: Query<Rememberer<'_>>,
) {
    let now = time.seconds;
    // Each memorable event, as the episode it would make, whether it wakes, and whom it passes
    // by.
    let events: Vec<(Episode, bool, [Option<Entity>; 2], Happened)> = happened
        .read()
        .filter_map(|event| {
            let effects = event.effects(&kinds);
            (effects.salience > 0.0).then_some((
                Episode {
                    what: event.kind,
                    place: event.region,
                    who: event.about,
                    felt: effects.place_feeling,
                    intensity: effects.salience,
                    when: now,
                },
                effects.wakes,
                event.apart,
                *event,
            ))
        })
        .collect();
    offer(
        &events,
        &[],
        now,
        geography.at(now),
        &settings,
        &census,
        &mut npcs,
    );
}

/// Lays down what single NPCs lived through: each side of an act between two, as
/// [`land_acts`](crate::decisions::land_acts) sent it (decided Nov 14, `DECISIONS.md`, "organic
/// events, build 3"). The memory goes to the one NPC named, wherever it is and asleep or not,
/// and from there is offered and folded in as [`remember`] does an event's.
///
/// A game adds it to a step phase, in the episodes set, after `land_acts` and before `decide`,
/// and **without tick rates**, so a doer remembers what it just did before it chooses again.
/// It needs the resources [`remember`] does.
pub fn remember_acts(
    time: Res<GameTime>,
    kinds: Res<EventKinds>,
    geography: Res<Geography>,
    settings: Res<EpisodeSettings>,
    census: Res<Census>,
    mut lived: MessageReader<Lived>,
    mut npcs: Query<Rememberer<'_>>,
) {
    let now = time.seconds;
    let lived: Vec<(Entity, Episode)> = lived
        .read()
        .filter_map(|lived| {
            let effects = kinds.get(lived.what)?.effects;
            let intensity = effects.salience * lived.share.clamp(0.0, 1.0);
            (intensity > 0.0).then_some((
                lived.by,
                Episode {
                    what: Some(lived.what),
                    place: lived.place,
                    who: lived.who,
                    felt: effects.place_feeling,
                    intensity,
                    when: now,
                },
            ))
        })
        .collect();
    offer(
        &[],
        &lived,
        now,
        geography.at(now),
        &settings,
        &census,
        &mut npcs,
    );
}

/// Offers events to everyone they reach, and what single NPCs lived to each of those, folding
/// in whatever is pushed out.
fn offer(
    events: &[(Episode, bool, [Option<Entity>; 2], Happened)],
    lived: &[(Entity, Episode)],
    now: f64,
    at: PlaceTime,
    settings: &EpisodeSettings,
    census: &Census,
    npcs: &mut Query<Rememberer<'_>>,
) {
    if (events.is_empty() && lived.is_empty()) || now.is_nan() {
        return;
    }
    npcs.for_each(
        |(
            npc,
            whereabouts,
            episodes,
            mut places,
            mut relationships,
            temperament,
            (asleep, standing, percepts),
        )| {
            // How much of a pushed-out memory settles into feeling, for this NPC.
            let residue = temperament::of(temperament, Rate::Residue);
            let folding = EpisodeSettings {
                consolidation: (settings.consolidation * residue).min(1.0),
                ..*settings
            };
            let vividness = temperament::of(temperament, Rate::Vividness);
            // What happened in its region, to everyone there, and then what it alone lived.
            let seen = events
                .iter()
                .filter(|(_, wakes, apart, event)| {
                    event.reaches(
                        whereabouts.0,
                        standing,
                        asleep,
                        percepts,
                        standing.and_then(|standing| census.ground_of(standing.map())),
                    ) && (!asleep || *wakes)
                        && !apart.contains(&Some(npc))
                })
                .map(|&(episode, _, _, _)| episode);
            let own = lived
                .iter()
                .filter(|(by, _)| *by == npc)
                .map(|&(_, episode)| episode);
            for episode in seen.chain(own) {
                // The memory is of the event as it landed on this NPC: how it felt to it, and
                // as vivid as it makes memories.
                let episode = Episode {
                    felt: temperament::felt(temperament, episode.felt),
                    intensity: (episode.intensity * vividness).min(1.0),
                    ..episode
                };
                if episode.intensity <= 0.0 {
                    continue;
                }
                let admitted = episodes.admit(episode, now, settings.rate_per_second);
                if let Admission::Displaced(evicted) = admitted {
                    let who = evicted.who.and_then(|who| census.entity_of(who));
                    fold(
                        &evicted,
                        &folding,
                        places.as_deref_mut(),
                        at,
                        relationships.as_deref_mut(),
                        who,
                    );
                }
            }
        },
    );
}
