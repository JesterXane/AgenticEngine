//! What an NPC is doing, and the systems that choose it and finish it.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Living Minds decisions, step 10"):
//! - **[`Intent`]** is the component a game reads: what the NPC is doing, with what, since when.
//! - **[`decide`]** chooses for every awake NPC that has nothing in hand. An NPC decides again only
//!   when it finishes, so how often it is ticked doesn't change how often it chooses.
//! - **The game carries an action out and reports** done or failed with [`Intent::report`].
//!   **[`act`]** then applies the affordance's effects on done, with the NPC's feelings settled to
//!   the present first. Idling always ends by the clock, and an action whose target is gone fails.
//! - **[`finish_on_time`]** is a ready-made timer: it reports an action done when its seconds are
//!   up, and moves a travelling NPC to the next region. The headless harness needs it, and a
//!   simple game can use it as it is.
//!
//! Everything here is re-exported from [`crate::decisions`].

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::message::{MessageReader, MessageWriter};
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::{Res, ResMut};
use engine_ecs::signal::Asleep;

use crate::affordances::{Affordance, AffordanceId, Affordances};
use crate::beliefs::Beliefs;
use crate::choice::{
    Candidate, Choice, Doer, Knowledge, chances, choose, idle, nearby_knowing, score_knowing,
};
use crate::data::FeelingsSchema;
use crate::decisions::DecisionSettings;
use crate::entropy::{Entropy, NpcStream};
use crate::episodes::{Episodes, Lived};
use crate::events::{EventKindId, Happened};
use crate::feelings::{Drives, GameTime, Moods, SettledAt, Traits, settle_to};
use crate::gatherings::{KnownGatherings, Planned};
use crate::geography::{Geography, RegionId};
use crate::habits::Habits;
use crate::homes::Home;
use crate::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use crate::pace::Pace;
use crate::places::{PlaceFeelings, Whereabouts};
use crate::relationships::{Regard, Relationships};
use crate::routes::{Surroundings, Traveller, journeys};
use crate::senses::{Activity, Census, Doings, Kind, Percept, Percepts, Shown};
use crate::sleep::Sleep;
use crate::standing::Standing;
use crate::temperament::{self, Rate, Temperament};
use crate::trace::ChoiceTrace;

/// What an NPC is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doing {
    /// Nothing in hand: [`decide`] will choose.
    Undecided,
    /// Nothing, until game time `until`.
    Idle { until: f64 },
    /// An affordance with the entity that offers it, since game time `since`.
    Acting {
        affordance: AffordanceId,
        target: Entity,
        since: f64,
    },
    /// Travelling to `to`, by way of `next`, the next region on the route. `seconds` is how long
    /// the walk to `next` takes.
    Going {
        to: RegionId,
        next: RegionId,
        since: f64,
        seconds: f64,
    },
}

impl Doing {
    /// The game time what is in hand began, for an act or a journey's leg.
    pub fn since(&self) -> Option<f64> {
        match self {
            Doing::Acting { since, .. } | Doing::Going { since, .. } => Some(*since),
            Doing::Undecided | Doing::Idle { .. } => None,
        }
    }

    /// Whether a choice is what this is doing: the same act on the same one, or a journey to
    /// the same place.
    fn is(&self, choice: Choice) -> bool {
        match (self, choice) {
            (
                Doing::Acting {
                    affordance, target, ..
                },
                Choice::Do {
                    affordance: chosen,
                    target: on,
                },
            ) => *affordance == chosen && *target == on,
            (Doing::Going { to, .. }, Choice::Go { to: chosen, .. }) => *to == chosen,
            _ => false,
        }
    }
}

/// How an action ended, as the game reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It was carried out. An affordance's effects then apply; a traveller has arrived at `next`,
    /// and the game has moved it there.
    Done,
    /// It couldn't be carried out. Nothing applies.
    Failed,
}

/// What an NPC is doing, and how it ended once the game has said. A component.
///
/// This is the spec's commitment, within its 64 bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Intent {
    doing: Doing,
    outcome: Option<Outcome>,
    /// Whether an act that holds the one it is done to is being done to this NPC, as [`hold`]
    /// last found it.
    held: bool,
    /// The game time it last weighed what it is doing, if it has since it began (breaking off;
    /// [`BreakingOff`](crate::decisions::BreakingOff)).
    weighed_at: f64,
    /// How many times it has weighed what it was doing, and how many of those it broke off.
    weighings: u32,
    broken_off: u32,
    /// Where a journey whose stage is done is still bound for: [`decide`] starts the next stage
    /// toward it, choosing nothing (decided Nov 17, "Keep to the destination").
    bound_for: Option<RegionId>,
}

impl Component for Intent {}

/// What a mind was last turned away from, and when (decided Nov 18, "Turn away a while"): the
/// act with the thing, or the trip, whose walk failed. [`act`] notes it, and [`decide`] leaves it
/// out of the mind's choices for the decisions document's `turn_away_seconds`. A component; a
/// mind without one is never turned away.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TurnedAway {
    /// The last four it was turned away from, the newest first, each with the game time.
    from: [Option<(Choice, f64)>; 4],
}

impl Component for TurnedAway {}

impl TurnedAway {
    /// What it was turned away from, the newest first, each with the game time it was: the last
    /// four (mine), so it doesn't go back and forth between two places both full.
    pub fn from(&self) -> impl Iterator<Item = (Choice, f64)> + '_ {
        self.from.iter().flatten().copied()
    }

    /// Notes that it was turned away from `choice` at game time `at`.
    fn note(&mut self, choice: Choice, at: f64) {
        self.from.rotate_right(1);
        self.from[0] = Some((choice, at));
    }

    /// Whether `choice` is no choice at game time `now`, turned away from in the last `seconds`.
    fn refused(&self, choice: Choice, now: f64, seconds: f64) -> bool {
        self.from()
            .any(|(from, at)| from == choice && now - at < seconds)
    }
}

impl Default for Intent {
    /// Nothing in hand.
    fn default() -> Self {
        Intent {
            doing: Doing::Undecided,
            outcome: None,
            held: false,
            weighed_at: f64::NEG_INFINITY,
            weighings: 0,
            broken_off: 0,
            bound_for: None,
        }
    }
}

impl Intent {
    /// An intent already in hand: for an NPC that starts in the middle of something.
    pub fn new(doing: Doing) -> Intent {
        Intent {
            doing,
            outcome: None,
            held: false,
            weighed_at: f64::NEG_INFINITY,
            weighings: 0,
            broken_off: 0,
            bound_for: None,
        }
    }

    /// Whether someone is doing to this NPC an act that holds it, as [`hold`] last found: it
    /// does not set off, and a walk it is on is stopped, until the act is done.
    pub fn held(&self) -> bool {
        self.held
    }

    /// How many times it has weighed what it was doing part-way, since it was made.
    pub fn weighings(&self) -> u32 {
        self.weighings
    }

    /// How many of those it broke off.
    pub fn broken_off(&self) -> u32 {
        self.broken_off
    }

    /// What the NPC is doing.
    pub fn doing(&self) -> Doing {
        self.doing
    }

    /// How the action in hand ended, if the game has reported and [`act`] hasn't yet run.
    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }

    /// The game reports how the action in hand ended. Ignored unless the NPC is acting or going:
    /// there is nothing to report on while it idles or is undecided.
    pub fn report(&mut self, outcome: Outcome) {
        if matches!(self.doing, Doing::Acting { .. } | Doing::Going { .. }) {
            self.outcome = Some(outcome);
        }
    }

    pub(crate) fn start(&mut self, doing: Doing) {
        self.doing = doing;
        self.outcome = None;
        self.bound_for = None;
    }

    /// Puts off the start of what it is doing by `seconds`, so that time doesn't count toward
    /// it: while it walks up to the one an act is for (`walking::walk`).
    pub(crate) fn put_off(&mut self, seconds: f64) {
        match &mut self.doing {
            Doing::Acting { since, .. } | Doing::Going { since, .. } => *since += seconds,
            Doing::Undecided | Doing::Idle { .. } => {}
        }
    }
}

/// An NPC as [`decide`] reads it: its intent and stream, where it is and what it perceives, and
/// whichever parts it has that a score reads.
type Decider<'a> = (
    (
        &'a mut Intent,
        &'a mut NpcStream,
        &'a Whereabouts,
        &'a Percepts,
        Option<&'a mut ChoiceTrace>,
        // On a map: joining in counts those it sees.
        Option<&'a Standing>,
    ),
    (
        Option<&'a Drives>,
        // Changed only by envy, when the affordances document has it.
        Option<&'a mut Moods>,
        Option<&'a Traits>,
        Option<&'a Temperament>,
    ),
    (
        Option<&'a Relationships>,
        Option<&'a PlaceFeelings>,
        Option<&'a KnownEntities>,
        // What it remembers, for the affordances whose appeal reads memories of the other.
        Option<&'a Episodes>,
        // What it believes of the others, which it acts on in place of what they show.
        Option<&'a Beliefs>,
    ),
    // Where it sleeps, and its sleep (routines build 4); what it was last turned away from; its
    // habits (routines build 7).
    (
        Entity,
        Option<&'a Home>,
        Option<&'a Sleep>,
        Option<&'a TurnedAway>,
        Option<&'a Habits>,
        // The gatherings it knows of (routines build 8a).
        Option<&'a KnownGatherings>,
        // What its class lacks, and its kind (Nov 30, "The class says what it has").
        Option<&'a crate::kinds::Lacks>,
        Option<&'a Kind>,
    ),
);

/// Chooses what every awake NPC with nothing in hand does next: the reference mind.
///
/// A game adds it to a step phase, in the decisions set, after [`act`] and after whatever takes
/// the census, fills [`Percepts`] and settles feelings:
/// `decide.in_set(Part::Decisions.set_name()).after("act")`. It may be given tick rates. It needs
/// the [`GameTime`], [`DecisionSettings`], [`Affordances`], [`Geography`], [`EntityNumbers`],
/// [`Entropy`] and [`Census`] resources. An NPC needs [`Intent`], [`NpcStream`],
/// [`Whereabouts`] and [`Percepts`]. The parts a score reads are each optional; without
/// [`KnownEntities`] an NPC has nowhere to go.
///
/// Sleep (routines build 4) is offered here alone, by the affordances' [`SleepRules`](crate::sleep::SleepRules): to a mind
/// with a [`Sleep`] past its mark, at its own house where its [`Home`] has one, or by itself at
/// the place it sleeps out; where that is elsewhere, the way there. A mind asleep chooses
/// nothing, and doesn't weigh its sleep.
#[expect(
    clippy::too_many_arguments,
    reason = "a system's parameters say what it touches, and the ECS allows eight"
)]
pub fn decide(
    time: Res<GameTime>,
    settings: Res<DecisionSettings>,
    affordances: Res<Affordances>,
    geography: Res<Geography>,
    numbers: Res<EntityNumbers>,
    entropy: Res<Entropy>,
    census: Res<Census>,
    mut npcs: Query<Decider<'_>>,
) {
    let now = time.seconds;
    if now.is_nan() {
        return;
    }
    // The entity that stands for each number, so regard for a named NPC can count toward hope.
    let entity_of = |number: EntityNumber| census.entity_of(number);
    let surroundings = Surroundings {
        geography: &geography,
        numbers: &numbers,
        affordances: &affordances,
        time: geography.at(now),
    };
    // What each mind shows, by entity, for the affordances whose appeal reads the one they are
    // done to. Left empty, and never searched, when none does.
    let mut showing: Vec<(Entity, Shown)> = if affordances.reads_others() {
        census.showing().to_vec()
    } else {
        Vec::new()
    };
    showing.sort_unstable_by_key(|(entity, _)| *entity);
    let reads_memories = affordances.reads_memories();
    let reads_doings = affordances.reads_doings();
    let belief_rates = census.belief_rates();
    let sight = |entity: Entity| {
        showing
            .binary_search_by_key(&entity, |(shower, _)| *shower)
            .ok()
            .map(|at| showing[at].1)
    };
    // On a map, every thing with a number, by its number: what a mind knows of in its own region
    // is a choice even out of sight ("It knows where things are", decided Nov 18). A mind, which
    // has a chat clock, is no thing. Left empty in a world with no map.
    let mut things: Vec<(EntityNumber, Entity)> = if census.grounds().is_empty() {
        Vec::new()
    } else {
        census
            .all()
            .iter()
            .filter(|present| !present.gossips && !present.player)
            .filter_map(|present| present.number.map(|number| (number, present.entity)))
            .collect()
    };
    things.sort_unstable_by_key(|(number, _)| *number);
    let thing_of = |number: EntityNumber| {
        things
            .binary_search_by_key(&number, |(held, _)| *held)
            .ok()
            .map(|at| things[at].1)
    };
    // Sleep: the act, the sun, and where each thing stands, for the houses.
    let sleep_act = affordances.sleep_act();
    let sleep_rules = *affordances.sleep_rules();
    // Habits (routines build 7): the part of the day, and how hard a habit pulls.
    let habit_rules = affordances.habit_rules();
    let part = crate::habits::part_at(&affordances, now);
    let counted = |act: AffordanceId| affordances.get(act).map_or(act, |done| done.counted_as);
    let mut regions: Vec<(Entity, RegionId)> = match (sleep_act, sleep_rules.settings) {
        (Some(_), Some(_)) => census
            .all()
            .iter()
            .map(|present| (present.entity, present.region))
            .collect(),
        _ => Vec::new(),
    };
    regions.sort_unstable_by_key(|(entity, _)| *entity);
    let region_of = |entity: Entity| {
        regions
            .binary_search_by_key(&entity, |(thing, _)| *thing)
            .ok()
            .map(|at| regions[at].1)
    };

    npcs.for_each(
        |((intent, stream, whereabouts, percepts, trace, standing), feelings, others, bed)| {
            let (me, home, sleep, turned_away, habits, known_gatherings, lacks, kind) = bed;
            let kind = kind.map(|kind| kind.0);
            let open = |act: &crate::affordances::Affordance, target: Option<Entity>| {
                act.open_to(kind, lacks)
                    && (act.takes == 0
                        || target
                            .and_then(|target| census.stock(target, now))
                            .is_some_and(|left| left + 1.0e-6 >= act.takes as f32))
            };
            // The pull of its habit of an act with a thing (at a place, for an act done by
            // itself) in this part of the day.
            let habit_pull = |act: AffordanceId, with: Entity, place: Option<RegionId>| -> f32 {
                match (habits, habit_rules.as_ref(), part) {
                    (Some(habits), Some(rules), Some(part)) => {
                        habits.pull(counted(act), with, part, place, rules)
                    }
                    _ => 0.0,
                }
            };
            // Asleep, it chooses nothing until it wakes.
            if sleep.is_some_and(Sleep::asleep) {
                return;
            }
            // Weighing what it is doing part-way: every so often after it began or was last
            // weighed, unless it is held or has an outcome to hear.
            let weighing = match (settings.breaking_off, intent.doing.since()) {
                _ if intent.doing == Doing::Undecided => false,
                (Some(breaking), Some(since)) if !intent.held && intent.outcome.is_none() => {
                    let last = intent.weighed_at.max(since);
                    if now - last < breaking.every_seconds - 1.0e-9 {
                        return;
                    }
                    true
                }
                _ => return,
            };
            let (drives, mut moods, traits, temperament) = feelings;
            let (relationships, places, known, episodes, beliefs) = others;
            // On its way somewhere, a stage done short of it: it goes on by the next stage of
            // the cheapest way there, choosing nothing (decided Nov 17, "Keep to the
            // destination"), where the decisions document says so. Not while held; with no way
            // there, it chooses afresh.
            if let Some(to) = intent.bound_for.take()
                && settings.keep_to_destination
                && !weighing
                && !intent.held
            {
                let here = whereabouts.0;
                if to != here
                    && let Some(way) = crate::routes::route(
                        &geography,
                        places,
                        surroundings.time,
                        settings.fear_detour,
                        here,
                        to,
                    )
                {
                    let choice = Choice::Go { to, next: way.next };
                    intent.start(begun(choice, now, here, &geography, &settings));
                    return;
                }
            }
            // How it takes someone in sight to be: as it believes, if it holds beliefs and has
            // one of them, and otherwise as they show. First impressions linger.
            let seen_as = |percept: &Percept| -> Option<Shown> {
                let shows = sight(percept.entity);
                let Some((beliefs, number)) = beliefs.zip(percept.number) else {
                    return shows;
                };
                match shows {
                    Some(shows) => beliefs
                        .of_seen(number, &shows, now, &belief_rates)
                        .or(Some(shows)),
                    None => None,
                }
            };
            // Looking round before choosing: cheer is lost to the one seen most better off. Not
            // again each time it weighs what it is doing.
            if let (false, Some(envy), Some(moods)) =
                (weighing, affordances.envy(), moods.as_deref_mut())
            {
                let gap = percepts
                    .iter()
                    .filter_map(|percept| seen_as(&percept))
                    .map(|shown| envy.gap(drives, Some(&*moods), &shown))
                    .fold(0.0, f32::max);
                if gap > 0.0 {
                    moods.add(envy.mood, -envy.cost * gap);
                }
            }
            let moods = moods.as_deref();
            // The document's settings as this NPC's trait has them.
            let settings = settings.tempered(temperament);
            let doer = Doer {
                drives,
                moods,
                traits,
                relationships,
            };
            let here = whereabouts.0;
            let mut candidates = vec![idle(&settings)];
            // What it remembers, each memory at its strength now, if any appeal reads memories.
            let recalled = match episodes {
                Some(episodes) if reads_memories => episodes.as_of(now),
                _ => Vec::new(),
            };
            let anyone: Vec<_> = recalled
                .iter()
                .filter_map(|held| held.what.map(|what| (what, held.intensity)))
                .collect();
            // The share of the others here doing each act being done, if any can be joined, and
            // of those on their way out; on a map, of those it sees.
            let (shares, leaving): (Vec<(AffordanceId, f32)>, f32) = if standing.is_some() {
                let (shares, leaving) = census.shares_seen(percepts);
                (if reads_doings { shares } else { Vec::new() }, leaving)
            } else {
                let shares = match census.doings(here) {
                    Some(doings) if reads_doings => doings
                        .acts
                        .iter()
                        .map(|&(act, _)| (act, census.share_doing(here, act)))
                        .collect(),
                    _ => Vec::new(),
                };
                (shares, census.share_leaving(here))
            };
            let know = |percept: &Percept| Knowledge {
                door_open: census.door_open(percept.entity),
                // What it is doing, for an act done only while they do another (routines
                // build 8b).
                target_stock: census.stock(percept.entity, now),
                target_doing: match census.activity(percept.entity) {
                    Some(crate::senses::Activity::Doing(act)) => Some(act),
                    _ => None,
                },
                shares: shares.clone(),
                anyone: anyone.clone(),
                shown: seen_as(percept),
                memories: match percept.number {
                    Some(number) => recalled
                        .iter()
                        .filter(|held| held.who == Some(number))
                        .filter_map(|held| held.what.map(|what| (what, held.intensity)))
                        .collect(),
                    None => Vec::new(),
                },
            };
            candidates.extend(nearby_knowing(
                percepts,
                &affordances,
                &doer,
                &settings,
                &know,
            ));
            // On a map, the things it knows of in the place it is in, out of sight too: it walks
            // up to them, opening doors on the way (decided Nov 18, "It knows where things
            // are"). A thing doesn't move, so it stands in the place its start gives it.
            if let (Some(known), false) = (known, things.is_empty()) {
                for number in known.iter() {
                    if numbers.home(number) != Some(here) {
                        continue;
                    }
                    let (Some(thing), Some(kind)) = (thing_of(number), numbers.kind_id(number))
                    else {
                        continue;
                    };
                    if percepts.iter().any(|percept| percept.entity == thing) {
                        continue;
                    }
                    let percept = Percept {
                        entity: thing,
                        number: Some(number),
                        kind: Some(kind),
                        player: false,
                    };
                    let mut knowing = None;
                    for (id, affordance) in affordances.offered_by(kind) {
                        let knowing = knowing.get_or_insert_with(|| know(&percept));
                        if !affordance.possible(knowing) {
                            continue;
                        }
                        candidates.push(Candidate {
                            choice: Choice::Do {
                                affordance: id,
                                target: thing,
                            },
                            score: score_knowing(
                                affordance,
                                &doer,
                                Some(thing),
                                knowing,
                                &settings,
                            ),
                        });
                    }
                }
            }
            // Sleep, past its mark: at its bed, or the way there.
            if let (Some(act), Some(rules), Some(sleep)) = (sleep_act, sleep_rules.settings, sleep)
            {
                // Its marks follow the sun as its lean has it (routines build 5).
                let sun = sleep_rules.sun(now - sleep.lean_seconds());
                let sleepiness = rules.sleepiness(sleep.pressure_at(now, &rules), sun);
                let pull = affordances
                    .get(act)
                    .and_then(|act| act.sleep)
                    .unwrap_or(0.0);
                // Its house, where it has one; with none, itself at the place it sleeps out.
                let bed = match home.and_then(|home| home.0) {
                    Some(house) => region_of(house).map(|region| (house, region)),
                    None => sleep.out_at().map(|region| (me, region)),
                };
                if sleepiness > 0.0
                    && let Some((target, region)) = bed
                {
                    let score = pull * sleepiness;
                    if region == here {
                        candidates.push(Candidate {
                            choice: Choice::Do {
                                affordance: act,
                                target,
                            },
                            score,
                        });
                    } else if !intent.held
                        && let Some(way) = crate::routes::route(
                            &geography,
                            places,
                            surroundings.time,
                            settings.fear_detour,
                            here,
                            region,
                        )
                    {
                        // On a map, a bed it can't walk to is no trip, and the walk adds to
                        // the cost.
                        let walked = match standing {
                            Some(standing) if census.ground_of(standing.map()).is_some() => {
                                census.walk_to(standing, region)
                            }
                            _ => Some(0.0),
                        };
                        if let Some(walked) = walked {
                            candidates.push(Candidate {
                                choice: Choice::Go {
                                    to: region,
                                    next: way.next,
                                },
                                score: score
                                    + habit_pull(act, target, (target == me).then_some(region))
                                    - settings.travel * way.cost
                                    - settings.travel_per_tile * walked,
                            });
                        }
                    }
                }
            }
            // What is done while a gathering of its kind runs here, such as keeping a stall at
            // a market (routines build 8b): to itself, scored as any act is, and more for the
            // host.
            for (id, act) in affordances.during_acts() {
                let Some(during) = act.during.as_ref() else {
                    continue;
                };
                let Some(running) = census.running_gatherings().iter().find(|running| {
                    running.region == here && Some(running.kind) == during.kind
                }) else {
                    continue;
                };
                let knowing = Knowledge {
                    anyone: anyone.clone(),
                    shares: shares.clone(),
                    ..Knowledge::default()
                };
                let host = if running.host == Some(me) {
                    during.host
                } else {
                    0.0
                };
                candidates.push(Candidate {
                    choice: Choice::Do {
                        affordance: id,
                        target: me,
                    },
                    score: score_knowing(act, &doer, None, &knowing, &settings) + host,
                });
            }
            // Planning a gathering, while one may be planned (routines build 8a, "An act it
            // chooses"): to itself, scored as any act is.
            if census.planning_open() && !lacks.is_some_and(|lacks| lacks.planning) {
                for (id, plan) in affordances.plan_acts() {
                    let knowing = Knowledge {
                        anyone: anyone.clone(),
                        shares: shares.clone(),
                        ..Knowledge::default()
                    };
                    candidates.push(Candidate {
                        choice: Choice::Do {
                            affordance: id,
                            target: me,
                        },
                        score: score_knowing(plan, &doer, None, &knowing, &settings),
                    });
                }
            }
            // Someone held by an act being done to it does not set off.
            if let Some(known) = known.filter(|_| !intent.held) {
                // What it believes of someone it would travel to, if it holds beliefs.
                let believed = |number: EntityNumber| {
                    beliefs.and_then(|beliefs| beliefs.of(number, now, &belief_rates))
                };
                // On a map, how far it would walk to each place from where it stands.
                let ground = standing.and_then(|standing| census.ground_of(standing.map()));
                // Through the doors between maps where the place is on another (map build 5).
                let walks = |region: RegionId| {
                    standing.and_then(|standing| census.walk_to(standing, region))
                };
                let traveller = Traveller {
                    here,
                    known,
                    places,
                    believed: beliefs.is_some().then_some(&believed),
                    walks: (ground.is_some() && standing.is_some())
                        .then_some(&walks as &dyn Fn(RegionId) -> Option<f32>),
                    habit: Some(&|act: AffordanceId, with: Entity| habit_pull(act, with, None)),
                    open: Some(&open as &dyn Fn(&crate::affordances::Affordance, Option<Entity>) -> bool),
                };
                let mut ways = journeys(&traveller, &doer, &surroundings, &entity_of, &settings);
                // Setting off is joined as an act is: every way out of here gains the pull of
                // the others on their way out, past this NPC's own point.
                if let Some(joining) = settings.joining_leaving {
                    let pull = joining.pull_at(leaving, traits);
                    if pull != 0.0 {
                        for way in &mut ways {
                            way.score += pull;
                        }
                    }
                }
                candidates.extend(ways);
            }
            // A gathering it knows of, running (routines build 8a, "A pull while it runs"):
            // there, all that keeps it there gains the pull; elsewhere, the way there.
            if let Some(known_gatherings) = known_gatherings {
                for running in census.running_gatherings() {
                    let Some(knowing) = known_gatherings.get(running.id) else {
                        continue;
                    };
                    let affection = match (running.host, relationships) {
                        (Some(host), Some(relationships)) => relationships
                            .toward(host)
                            .map_or(0.0, |regard| regard.affection),
                        _ => 0.0,
                    };
                    let memories: f32 = match (running.remember, episodes) {
                        (Some(kind), Some(episodes)) => episodes
                            .as_of(now)
                            .iter()
                            .filter(|held| held.what == Some(kind))
                            .map(|held| held.intensity)
                            .sum(),
                        _ => 0.0,
                    };
                    let pull = running
                        .pull
                        .of(moods, traits, affection, knowing.invited, memories);
                    if pull <= 0.0 {
                        continue;
                    }
                    // A parade is watched as it passes: it pulls only from its place or the next
                    // one over ("Watch where they are, or one hop", routines build 8d), and once
                    // seen, only from its place ("Drawn once, then only where they are"); a
                    // marcher keeps its pull wherever it goes ("Marchers keep the pull").
                    if running.roams
                        && !known_gatherings.marched(running.id)
                        && running.region != here
                        && (known_gatherings.been(running.id)
                            || !geography.links(here).iter().any(|link| link.to == running.region))
                    {
                        continue;
                    }
                    if running.region == here {
                        for candidate in &mut candidates {
                            if matches!(candidate.choice, Choice::Idle | Choice::Do { .. }) {
                                candidate.score += pull;
                            }
                        }
                        continue;
                    }
                    if let Some(trip) = candidates.iter_mut().find(
                        |candidate| matches!(candidate.choice, Choice::Go { to, .. } if to == running.region),
                    ) {
                        trip.score += pull;
                        continue;
                    }
                    if intent.held {
                        continue;
                    }
                    let Some(way) = crate::routes::route(
                        &geography,
                        places,
                        surroundings.time,
                        settings.fear_detour,
                        here,
                        running.region,
                    ) else {
                        continue;
                    };
                    let walked = match standing {
                        Some(standing) if census.ground_of(standing.map()).is_some() => {
                            census.walk_to(standing, running.region)
                        }
                        _ => Some(0.0),
                    };
                    if let Some(walked) = walked {
                        candidates.push(Candidate {
                            choice: Choice::Go {
                                to: running.region,
                                next: way.next,
                            },
                            score: pull
                                - settings.travel * way.cost
                                - settings.travel_per_tile * walked,
                        });
                    }
                }
            }
            // Each act with a thing at hand gains its habit's pull in this part of the day
            // (routines build 7); one done by itself, as sleeping out is, its habit at this place.
            for candidate in &mut candidates {
                if let Choice::Do { affordance, target } = candidate.choice {
                    candidate.score +=
                        habit_pull(affordance, target, (target == me).then_some(here));
                }
            }
            // An act its kind may not do is no choice (Nov 30, "The class says what it has").
            if lacks.is_some() || kind.is_some() {
                candidates.retain(|candidate| match candidate.choice {
                    Choice::Do { affordance, .. } => affordances
                        .get(affordance)
                        .is_none_or(|act| act.open_to(kind, lacks)),
                    _ => true,
                });
            }
            // What it was turned away from a moment ago is no choice for a while (decided Nov
            // 18, "Turn away a while").
            if let Some(turned_away) = turned_away
                && settings.turn_away_seconds > 0.0
            {
                candidates.retain(|candidate| {
                    !turned_away.refused(candidate.choice, now, settings.turn_away_seconds)
                });
            }
            // Weighing: the pull to carry on goes to what it is doing, and it keeps at it unless
            // something else is chosen. If what it is doing is no longer on offer, it keeps at it.
            if weighing {
                intent.weighed_at = now;
                intent.weighings = intent.weighings.saturating_add(1);
                let restlessness = temperament::of(temperament, Rate::Restlessness).max(1.0e-3);
                let carry_on = settings
                    .breaking_off
                    .map_or(0.0, |breaking| breaking.carry_on);
                let doing = intent.doing;
                match candidates
                    .iter_mut()
                    .find(|candidate| doing.is(candidate.choice))
                {
                    Some(current) => {
                        // Divided by the square root of restlessness, and kept to the ceiling
                        // (decided Nov 15, "the pull to carry on" and "the steadiest").
                        let pull =
                            carry_on / engine_core::math::sqrt(f64::from(restlessness)) as f32;
                        let ceiling = settings
                            .breaking_off
                            .and_then(|breaking| breaking.at_most)
                            .unwrap_or(f32::INFINITY);
                        current.score += pull.min(ceiling);
                    }
                    None => return,
                }
                let choice = choose(
                    &candidates,
                    &affordances,
                    &settings,
                    &mut entropy.rng(stream),
                );
                if let Some(trace) = trace {
                    let chances = chances(&candidates, &affordances, &settings);
                    trace.record(now, choice, &candidates, &chances);
                }
                if doing.is(choice) {
                    return;
                }
                intent.broken_off = intent.broken_off.saturating_add(1);
                let (weighed_at, weighings, broken_off) =
                    (intent.weighed_at, intent.weighings, intent.broken_off);
                intent.start(begun(choice, now, here, &geography, &settings));
                intent.weighed_at = weighed_at;
                intent.weighings = weighings;
                intent.broken_off = broken_off;
                return;
            }
            let choice = choose(
                &candidates,
                &affordances,
                &settings,
                &mut entropy.rng(stream),
            );
            // After the draw, and with no draw of its own, so a trace never changes a choice.
            if let Some(trace) = trace {
                let chances = chances(&candidates, &affordances, &settings);
                trace.record(now, choice, &candidates, &chances);
            }
            intent.start(begun(choice, now, here, &geography, &settings));
        },
    );
}

/// Sets a mind off toward `to` by its cheapest way, as a trip it chose there would begin (routines
/// build 8d: a marcher moving on with its parade, "An act during it, following the host").
/// Returns whether there was a way.
pub(crate) fn set_off(
    intent: &mut Intent,
    to: RegionId,
    now: f64,
    here: RegionId,
    geography: &Geography,
    settings: &DecisionSettings,
    places: Option<&PlaceFeelings>,
) -> bool {
    let Some(way) = crate::routes::route(
        geography,
        places,
        geography.at(now),
        settings.fear_detour,
        here,
        to,
    ) else {
        return false;
    };
    intent.start(begun(
        Choice::Go { to, next: way.next },
        now,
        here,
        geography,
        settings,
    ));
    true
}

/// What a choice made at `now` in region `here` begins.
fn begun(
    choice: Choice,
    now: f64,
    here: RegionId,
    geography: &Geography,
    settings: &DecisionSettings,
) -> Doing {
    match choice {
        Choice::Idle => Doing::Idle {
            until: now + settings.idle_seconds,
        },
        Choice::Do { affordance, target } => Doing::Acting {
            affordance,
            target,
            since: now,
        },
        Choice::Go { to, next } => {
            let cost = geography
                .links(here)
                .iter()
                .find(|link| link.to == next)
                .map_or(0.0, |link| f64::from(link.cost));
            Doing::Going {
                to,
                next,
                since: now,
                seconds: cost * settings.seconds_per_cost,
            }
        }
    }
}

/// Counts what the minds awake in each region are doing, into the [`Census`]: how many there
/// are, how many are on their way out, and how many are doing each act (decided Nov 14,
/// `DECISIONS.md`, "organic events, build 7"). [`decide`] reads it for the acts that can be
/// joined and for leaving.
///
/// A game adds it to a step phase, in the decisions set, just before [`decide`], and **without
/// tick rates**: it has to see every mind every step. It needs the [`Census`], [`Affordances`]
/// and [`DecisionSettings`] resources. Sleepers aren't counted. Where no act can be joined and
/// leaving can't either, it counts nothing.
pub fn show_doings(
    mut census: ResMut<Census>,
    affordances: Res<Affordances>,
    settings: Res<DecisionSettings>,
    mut minds: Query<(Entity, &Whereabouts, &Intent)>,
) {
    let mut doings: Vec<Doings> = Vec::new();
    let mut activities: Vec<(Entity, Activity)> = Vec::new();
    if affordances.reads_doings() || settings.joining_leaving.is_some() {
        // Where each region's count is in `doings`, by the region's id.
        let mut places: Vec<Option<usize>> = Vec::new();
        let sleeping = |entity: Entity| census.sleeping(entity);
        minds.for_each(|(entity, whereabouts, intent)| {
            // A sleeper is not seen doing anything (routines build 4).
            if sleeping(entity) {
                return;
            }
            activities.push((
                entity,
                match intent.doing {
                    Doing::Going { .. } => Activity::Leaving,
                    Doing::Acting { affordance, .. } => Activity::Doing(
                        affordances
                            .get(affordance)
                            .map_or(affordance, |done| done.counted_as),
                    ),
                    Doing::Undecided | Doing::Idle { .. } => Activity::Still,
                },
            ));
            let region = usize::from(whereabouts.0.0);
            if places.len() <= region {
                places.resize(region + 1, None);
            }
            let place = *places[region].get_or_insert_with(|| {
                doings.push(Doings {
                    region: whereabouts.0,
                    minds: 0,
                    leaving: 0,
                    acts: Vec::new(),
                });
                doings.len() - 1
            });
            let here = &mut doings[place];
            here.minds += 1;
            match intent.doing {
                Doing::Going { .. } => here.leaving += 1,
                Doing::Acting { affordance, .. } => {
                    let act = affordances
                        .get(affordance)
                        .map_or(affordance, |done| done.counted_as);
                    match here.acts.iter_mut().find(|(counted, _)| *counted == act) {
                        Some((_, count)) => *count += 1,
                        None => here.acts.push((act, 1)),
                    }
                }
                Doing::Undecided | Doing::Idle { .. } => {}
            }
        });
        for here in &mut doings {
            here.acts.sort_unstable_by_key(|(act, _)| *act);
        }
    }
    census.set_doings(doings);
    census.set_activities(activities);
}

/// An act that reaches the one it was done to has finished: [`act`] sends this, and
/// [`land_acts`] lands the act on both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Acted {
    /// Who did it.
    pub doer: Entity,
    /// Whom it was done to.
    pub target: Entity,
    /// What was done.
    pub affordance: AffordanceId,
}

/// An NPC as [`act`] changes it.
type Actor<'a> = (
    Entity,
    &'a mut Intent,
    Option<&'a mut SettledAt>,
    Option<&'a mut Drives>,
    Option<&'a mut Moods>,
    // The pace its feelings fade at, its temperament, and where it stands; and what it was last
    // turned away from, noted when a walk fails.
    (
        Option<&'a Pace>,
        Option<&'a Temperament>,
        Option<&'a Standing>,
        Option<&'a mut TurnedAway>,
        // Its habits, which note each act done (routines build 6), and where it is, for an act
        // done by itself (routines build 7).
        Option<&'a mut Habits>,
        Option<&'a Whereabouts>,
    ),
);

/// Ends what is finished: idling whose time is up, an action the game has reported on, and an
/// action whose target is gone. On done, an affordance's effects are applied, with the NPC's
/// drives and moods settled to the present first. The NPC is then left undecided for [`decide`].
///
/// A game adds it to a step phase, in the decisions set, before [`decide`]. It needs the
/// [`GameTime`], [`Affordances`] and [`FeelingsSchema`] resources. Because it writes drives and
/// moods, a schedule that also holds `settle_feelings` needs an order between the two.
///
/// An act that reaches the one it is done to ([`Affordance::reaches_other`]) is not applied
/// here: it is sent on as [`Acted`] for [`land_acts`], which can tell whether the two are still
/// together. Without `land_acts` in the schedule such an act changes nobody.
pub fn act(
    time: Res<GameTime>,
    affordances: Res<Affordances>,
    schema: Res<FeelingsSchema>,
    alive: Query<(Entity, Has<Asleep>)>,
    mut acted: MessageWriter<Acted>,
    mut planned: MessageWriter<Planned>,
    (mut npcs, mut took): (Query<Actor<'_>>, MessageWriter<crate::stocks::Took>),
) {
    let now = time.seconds;
    if now.is_nan() {
        return;
    }
    // Habits (routines build 6): the part of the day an act done now is noted in.
    let habit_rules = schema.habits();
    let part = crate::habits::part_at(&affordances, now);
    npcs.for_each(
        |(
            entity,
            intent,
            settled,
            drives,
            moods,
            (pace, temperament, standing, mut turned, mut habits, whereabouts),
        )| {
            match intent.doing {
                Doing::Undecided => {}
                Doing::Idle { until } => {
                    if now >= until {
                        intent.start(Doing::Undecided);
                    }
                }
                Doing::Acting {
                    affordance, target, ..
                } => {
                    if alive.get(target).is_none() {
                        intent.start(Doing::Undecided);
                        return;
                    }
                    match intent.outcome {
                        None => {}
                        Some(Outcome::Failed) => {
                            // Turned away: noted, so it is no choice for a while.
                            if let Some(turned) = turned.as_deref_mut() {
                                turned.note(Choice::Do { affordance, target }, now);
                            }
                            intent.start(Doing::Undecided);
                        }
                        Some(Outcome::Done) => {
                            // Done: a habit noted, the act as it is counted, with what, now;
                            // a door opened or shut is no habit ("No habits of doors").
                            if let (Some(habits), Some(rules), Some(part), Some(done)) = (
                                habits.as_deref_mut(),
                                habit_rules.as_ref(),
                                part,
                                affordances
                                    .get(affordance)
                                    .filter(|done| done.door.is_none()),
                            ) {
                                // Done by itself, as sleeping out is: at the place it is.
                                let place = whereabouts
                                    .filter(|_| target == entity)
                                    .map(|whereabouts| whereabouts.0);
                                habits.did_at(done.counted_as, target, part, place, rules);
                            }
                            // Taken from the target's stock (Nov 30, "A stock that regrows").
                            if let Some(done) = affordances.get(affordance)
                                && done.takes > 0
                            {
                                took.send(crate::stocks::Took {
                                    target,
                                    units: done.takes,
                                });
                            }
                            // A gathering planned, for `plan_gatherings` to set (routines
                            // build 8a).
                            if affordances
                                .get(affordance)
                                .is_some_and(|done| done.gathering.is_some())
                            {
                                planned.send(Planned {
                                    host: entity,
                                    affordance,
                                });
                            }
                            if affordances
                                .get(affordance)
                                .is_some_and(Affordance::reaches_other)
                            {
                                acted.send(Acted {
                                    doer: entity,
                                    target,
                                    affordance,
                                });
                                intent.start(Doing::Undecided);
                                return;
                            }
                            let (mut drives, mut moods) = (drives, moods);
                            if let Some(settled) = settled {
                                settle_to(
                                    now,
                                    &schema,
                                    pace.copied().unwrap_or_default(),
                                    settled,
                                    drives.as_deref_mut(),
                                    moods.as_deref_mut(),
                                );
                            }
                            if let Some(affordance) = affordances.get(affordance) {
                                let satisfaction = temperament::of(temperament, Rate::Satisfaction);
                                affordance.apply_to(
                                    drives.as_deref_mut(),
                                    moods,
                                    satisfaction,
                                    temperament::of(temperament, Rate::ActionMood),
                                );
                                // What it gives only to one standing indoors (map build 8).
                                if standing.is_some_and(Standing::indoors) {
                                    affordance.apply_indoors(drives, satisfaction);
                                }
                            }
                            intent.start(Doing::Undecided);
                        }
                    }
                }
                Doing::Going { to, next, .. } => {
                    if let Some(outcome) = intent.outcome {
                        if outcome == Outcome::Failed
                            && let Some(turned) = turned.as_deref_mut()
                        {
                            turned.note(Choice::Go { to, next }, now);
                        }
                        intent.start(Doing::Undecided);
                        // A stage done short of the destination: still bound there.
                        if outcome == Outcome::Done && next != to {
                            intent.bound_for = Some(to);
                        }
                    }
                }
            }
        },
    );
}

/// An act between two landed, for those who were there to see: [`land_acts`] sends this and
/// [`onlook`] lands it on them (decided Nov 14, `DECISIONS.md`, "organic events, build 4").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// Who did it.
    pub by: Entity,
    /// Whom it was done to.
    pub to: Entity,
    /// Where.
    pub region: RegionId,
    /// The event kind a witness takes its mood, place feeling and memory from, if any.
    pub what: Option<EventKindId>,
    /// The doer's world number, which a witness's memory names.
    pub about: Option<EntityNumber>,
    /// A second event kind, whose memory names the one it was done to, if any.
    pub what_to: Option<EventKindId>,
    /// The world number of the one it was done to.
    pub about_to: Option<EntityNumber>,
    /// The change to a witness's regard for the doer, with what is excused already taken off.
    pub regard: Regard,
    /// How much more a witness takes it for being fond of the one it was done to.
    pub sides: f32,
    /// Where on the map the doer stood, in a world on a map: where it is seen and heard from: the
    /// map, by its place among the world's maps, and the spot.
    pub at: Option<(u8, (f32, f32))>,
}

/// An NPC as an act lands on it. Naming `Asleep` reaches sleepers.
type Landed<'a> = (
    Entity,
    Option<&'a mut SettledAt>,
    Option<&'a mut Drives>,
    Option<&'a mut Moods>,
    // The pace its feelings fade at, and its temperament.
    (Option<&'a Pace>, Option<&'a Temperament>),
    Option<&'a mut Relationships>,
    Option<&'a mut Episodes>,
    Has<Asleep>,
);

/// Lands every act that finished and reaches the one it was done to (decided Nov 14,
/// `DECISIONS.md`, "organic events, build 2"), **only if the two are still together**: in the same region, or on a map (both standing
/// somewhere, and the census has the ground) the doer within a step of the other, whatever place
/// each is in (decided Nov 15, `DECISIONS.md`, "map builds 3 and 4"):
///
/// - the doer takes the affordance's own effects, and its regard for the other changes by
///   `regard.mine`;
/// - the other takes `to_them`, and its regard for the doer changes by `regard.theirs`.
///
/// Each is settled to the present first, and its temperament scales what it takes as it scales
/// its own actions. If either has gone elsewhere, or has no place, the act comes to nothing.
///
/// What each remembers of it (`remember`) is sent on as [`Lived`] for
/// [`remember`](crate::episodes::remember) to lay down, naming the other by its number; and the
/// memories it clears (`eases`) are forgotten by both, of each other.
///
/// A game adds it to a step phase, in the decisions set, after [`act`] and before [`decide`],
/// and **without tick rates**: it has to reach whoever an act was done to. It needs the
/// [`GameTime`], [`Affordances`] and [`FeelingsSchema`] resources.
#[expect(
    clippy::too_many_arguments,
    reason = "a system's parameters say what it touches, and the ECS allows eight"
)]
pub fn land_acts(
    (time, mut census): (Res<GameTime>, ResMut<Census>),
    affordances: Res<Affordances>,
    schema: Res<FeelingsSchema>,
    mut acted: MessageReader<Acted>,
    mut lived: MessageWriter<Lived>,
    mut seen: MessageWriter<Seen>,
    places: Query<(
        Entity,
        &Whereabouts,
        Option<&WorldNumber>,
        Option<&Standing>,
    )>,
    mut npcs: Query<Landed<'_>>,
) {
    // Still together: on a map, the doer within a step of the other (as `walk` brought it);
    // otherwise in the same region.
    let together = |doer: &Whereabouts,
                    target: &Whereabouts,
                    doer_stands: Option<&Standing>,
                    target_stands: Option<&Standing>| {
        match (doer_stands, target_stands) {
            (Some(mine), Some(theirs)) if !census.grounds().is_empty() => {
                mine.map() == theirs.map()
                    && census.ground_of(mine.map()).is_some_and(|ground| {
                        ground.within_reach(mine.at(), ground.footprint(theirs.at()))
                    })
            }
            _ => doer.0 == target.0,
        }
    };
    let now = time.seconds;
    // Each act whose two are still together, with where, and each one's number if it has one.
    let landing: Vec<(Acted, RegionId, [Option<EntityNumber>; 2])> = acted
        .read()
        .filter_map(|act| match (places.get(act.doer), places.get(act.target)) {
            (
                Some((_, doer, doer_number, doer_stands)),
                Some((_, target, target_number, target_stands)),
            ) if together(doer, target, doer_stands, target_stands) => Some((
                *act,
                doer.0,
                [
                    doer_number.map(|number| number.0),
                    target_number.map(|number| number.0),
                ],
            )),
            _ => None,
        })
        .collect();
    if landing.is_empty() || now.is_nan() {
        return;
    }
    // An act on a door opens or closes it (map build 5).
    for (act, ..) in &landing {
        let Some(opens) = affordances.get(act.affordance).and_then(|done| done.door) else {
            continue;
        };
        if let Some((map, name)) = census
            .door(act.target)
            .map(|(map, name)| (map, name.to_owned()))
            && let Some(ground) = census.ground_of_mut(map)
        {
            ground.set_door_open(&name, opens);
        }
    }
    // What each of the two is to remember of it.
    for (act, place, [doer_number, target_number]) in &landing {
        let Some(affordance) = affordances.get(act.affordance) else {
            continue;
        };
        let sides = [
            (&affordance.remember_mine, act.doer, *target_number),
            (&affordance.remember_theirs, act.target, *doer_number),
        ];
        for (named, by, who) in sides {
            if let Some(what) = named.as_ref().and_then(|named| named.kind) {
                lived.send(Lived {
                    by,
                    what,
                    place: *place,
                    who,
                    share: 1.0,
                });
            }
        }
    }
    npcs.for_each(
        |(entity, settled, drives, moods, (pace, temperament), relationships, episodes, _)| {
            let (mut settled, mut drives, mut moods, mut relationships, mut episodes) =
                (settled, drives, moods, relationships, episodes);
            for (act, place, [doer_number, target_number]) in &landing {
                let (is_doer, is_target) = (act.doer == entity, act.target == entity);
                if !is_doer && !is_target {
                    continue;
                }
                let Some(affordance) = affordances.get(act.affordance) else {
                    continue;
                };
                if let Some(settled) = settled.as_deref_mut() {
                    settle_to(
                        now,
                        &schema,
                        pace.copied().unwrap_or_default(),
                        settled,
                        drives.as_deref_mut(),
                        moods.as_deref_mut(),
                    );
                }
                let satisfaction = temperament::of(temperament, Rate::Satisfaction);
                let action_mood = temperament::of(temperament, Rate::ActionMood);
                // Each forgets what the act clears of the other.
                let other = if is_doer { target_number } else { doer_number };
                if let (Some(episodes), Some(other)) = (episodes.as_deref_mut(), other) {
                    for eased in &affordance.eases {
                        if let Some(kind) = eased.kind {
                            episodes.forget_about(*other, kind);
                        }
                    }
                }
                // How it is seen, by the doer as it was when it did it: what is visibly wrong
                // with it excuses it to those looking on.
                if let (true, Some(sight)) = (is_doer, &affordance.seen) {
                    let excused = sight.excused(drives.as_deref(), moods.as_deref());
                    let kept = 1.0 - excused;
                    seen.send(Seen {
                        by: act.doer,
                        to: act.target,
                        region: *place,
                        what: sight.kind.as_ref().and_then(|named| named.kind),
                        about: *doer_number,
                        what_to: sight.kind_to.as_ref().and_then(|named| named.kind),
                        about_to: *target_number,
                        regard: Regard {
                            trust: sight.regard.trust * kept,
                            affection: sight.regard.affection * kept,
                            fear: sight.regard.fear * kept,
                        },
                        sides: sight.sides,
                        at: places.get(act.doer).and_then(|(_, _, _, stands)| {
                            stands.map(|stands| (stands.map(), stands.at()))
                        }),
                    });
                }
                if is_doer {
                    affordance.apply_to(
                        drives.as_deref_mut(),
                        moods.as_deref_mut(),
                        satisfaction,
                        action_mood,
                    );
                    // What it gives only to one standing indoors (map build 8): a door shut from
                    // inside.
                    if places
                        .get(act.doer)
                        .is_some_and(|(_, _, _, stands)| stands.is_some_and(Standing::indoors))
                    {
                        affordance.apply_indoors(drives.as_deref_mut(), satisfaction);
                    }
                    if affordance.regard_mine != Regard::default()
                        && let Some(relationships) = relationships.as_deref_mut()
                    {
                        relationships.adjust(act.target, affordance.regard_mine);
                    }
                }
                if is_target {
                    affordance.apply_to_them(
                        drives.as_deref_mut(),
                        moods.as_deref_mut(),
                        satisfaction,
                        action_mood,
                    );
                    if affordance.regard_theirs != Regard::default()
                        && let Some(relationships) = relationships.as_deref_mut()
                    {
                        relationships.adjust(act.doer, affordance.regard_theirs);
                    }
                }
            }
        },
    );
}

/// A mind as it looks on: where it is, its regard, whether it sleeps, and on a map where it stands
/// and what it perceives.
type Onlooker<'a> = (
    Entity,
    &'a Whereabouts,
    Option<&'a mut Relationships>,
    Has<Asleep>,
    (
        Option<&'a Standing>,
        Option<&'a Percepts>,
        // Sleeping, it sees nothing (routines build 4).
        Option<&'a Sleep>,
    ),
);

/// Lands what [`land_acts`] sent on everyone awake in the place who was not one of the two
/// (decided Nov 14, `DECISIONS.md`, "organic events, build 4"); on a map, on the awake minds
/// that perceive either of the two, wherever they are (decided Nov 15, a mind knows only what its
/// eyes see):
///
/// - a witness's regard for the doer changes by the act's `seen.regard`, less what was excused,
///   times 1 + `sides` × the witness's affection for the one it was done to: taking sides;
/// - the act's `seen.as` kind is sent as a [`Happened`] event about the doer that passes the two
///   by, so `witness` and `remember` give each witness its mood, its feeling about the place and
///   its memory on the next step.
///
/// A game adds it to a step phase, in the decisions set, after [`land_acts`], and **without
/// tick rates**. Without it nobody sees an act.
pub fn onlook(
    mut seen: MessageReader<Seen>,
    mut happened: MessageWriter<Happened>,
    mut npcs: Query<Onlooker<'_>>,
) {
    let seen: Vec<Seen> = seen.read().copied().collect();
    if seen.is_empty() {
        return;
    }
    for sight in &seen {
        if let Some(kind) = sight.what {
            let mut event = Happened::of_kind(kind, sight.region).apart_from(sight.by, sight.to);
            if let Some((map, spot)) = sight.at {
                event = event.at_spot_on(map, spot);
            }
            if let Some(about) = sight.about {
                event = event.about(about);
            }
            happened.send(event);
        }
        // And who it was done to, as a memory of its own.
        if let Some(kind) = sight.what_to {
            let mut event = Happened::of_kind(kind, sight.region).apart_from(sight.by, sight.to);
            if let Some((map, spot)) = sight.at {
                event = event.at_spot_on(map, spot);
            }
            if let Some(about) = sight.about_to {
                event = event.about(about);
            }
            happened.send(event);
        }
    }
    npcs.for_each(
        |(entity, whereabouts, relationships, asleep, (standing, percepts, sleep))| {
            let Some(relationships) = relationships else {
                return;
            };
            if sleep.is_some_and(Sleep::asleep) {
                return;
            }
            for sight in &seen {
                // Seen by it: on a map, it perceives either of the two; otherwise it is there.
                let saw = match (standing, percepts) {
                    (Some(_), Some(percepts)) => percepts
                        .iter()
                        .any(|percept| percept.entity == sight.by || percept.entity == sight.to),
                    _ => whereabouts.0 == sight.region,
                };
                if asleep
                    || !saw
                    || entity == sight.by
                    || entity == sight.to
                    || sight.regard == Regard::default()
                {
                    continue;
                }
                let fondness = relationships
                    .toward(sight.to)
                    .map_or(0.0, |regard| regard.affection);
                let weight = 1.0 + sight.sides * fondness;
                relationships.adjust(
                    sight.by,
                    Regard {
                        trust: sight.regard.trust * weight,
                        affection: sight.regard.affection * weight,
                        fear: sight.regard.fear * weight,
                    },
                );
            }
        },
    );
}

/// The game time [`hold`] last ran at. A resource it keeps; a world starts with the default,
/// and where no act holds anyone it stays the default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Holding {
    at: Option<f64>,
}

/// Holds whoever an act is being done to, for the acts that say so (`holds` in the affordances
/// document; decided Nov 15, `DECISIONS.md`, "acts on someone leaving": "the other stays to
/// hear it"). Every step it marks the minds that are the target of such an act in progress
/// ([`Intent::held`]): [`decide`] offers a marked mind no journey, and a marked mind that is
/// already walking has its walk put off by the time that has passed, so it stands where it is
/// until the act is done and then walks on. A mind is held for as long as any such act is
/// being done to it, by however many others.
///
/// A game adds it to a step phase, in the decisions set, before [`finish_on_time`] and
/// **without tick rates**: it has to see every mind every step. It needs the [`GameTime`],
/// [`Affordances`] and [`Holding`] resources. Sleepers neither hold nor are held. Where no act
/// holds anyone it does nothing.
pub fn hold(
    time: Res<GameTime>,
    affordances: Res<Affordances>,
    mut holding: ResMut<Holding>,
    mut minds: Query<(Entity, &mut Intent)>,
) {
    if !affordances.holds() {
        return;
    }
    let now = time.seconds;
    if !now.is_finite() {
        return;
    }
    let passed = holding.at.map_or(0.0, |at| (now - at).max(0.0));
    holding.at = Some(now);
    let mut held: Vec<Entity> = Vec::new();
    minds.for_each(|(_, intent)| {
        if let Doing::Acting {
            affordance, target, ..
        } = intent.doing
            && affordances.get(affordance).is_some_and(|act| act.holds)
        {
            held.push(target);
        }
    });
    held.sort_unstable();
    held.dedup();
    minds.for_each(|(entity, intent)| {
        let is = held.binary_search(&entity).is_ok();
        if intent.held != is {
            intent.held = is;
        }
        if is && let Doing::Going { since, .. } = &mut intent.doing {
            *since += passed;
        }
    });
}

/// A ready-made timer: reports an action done when its affordance's seconds are up, and, when a
/// traveller's walk is over, moves it to the next region and reports its arrival.
///
/// Optional. A game that carries actions out itself leaves it out and calls [`Intent::report`].
/// With it, add it before [`act`], and before whatever reads [`Whereabouts`]. It needs the
/// [`GameTime`] and [`Affordances`] resources.
pub fn finish_on_time(
    time: Res<GameTime>,
    affordances: Res<Affordances>,
    mut npcs: Query<(
        &mut Intent,
        Option<&mut Whereabouts>,
        Option<&crate::walking::Walking>,
    )>,
) {
    let now = time.seconds;
    if now.is_nan() {
        return;
    }
    npcs.for_each(|(intent, whereabouts, walking)| match intent.doing {
        Doing::Acting {
            affordance, since, ..
        } => {
            // A sleep ends when the sleeper wakes (`sleep::sleep`), not by the clock.
            let act = affordances.get(affordance);
            if act.is_some_and(|act| act.sleep.is_some()) {
                return;
            }
            let seconds = act.map_or(0.0, |act| act.seconds);
            if now >= since + seconds {
                intent.report(Outcome::Done);
            }
        }
        Doing::Going {
            next,
            since,
            seconds,
            ..
        } => {
            // A walker on a map gets there by walking (`walking::walk`), not on time.
            if walking.is_none() && now >= since + seconds && intent.outcome.is_none() {
                if let Some(whereabouts) = whereabouts {
                    whereabouts.0 = next;
                }
                intent.report(Outcome::Done);
            }
        }
        Doing::Undecided | Doing::Idle { .. } => {}
    });
}
