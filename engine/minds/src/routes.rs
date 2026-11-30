//! Travel: routes between regions, and the journeys an NPC may choose.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Living Minds decisions, step 10"), the rule the owner approved:
//! - **Candidates** are every region the NPC knows of, other than its own, that links lead to.
//!   This is where candidates for distant targets come from: from what the NPC knows.
//! - **A route** is the cheapest way by links, where entering a region costs the link's cost ×
//!   (1 + `fear_detour` × the NPC's fear of it). So routes bend around a feared place.
//! - **Hope** is the best score the NPC would get there now, among the affordances offered by
//!   named entities it knows of whose home is that region, and 0 if it knows of nothing there.
//! - **A journey's score** is hope + `place` × the feeling about the destination − `travel` × the
//!   route's cost.
//!
//! Routes are found with the engine's own path-finding, `engine_behavior::path::astar`.

use engine_behavior::path::{Graph, astar};
use engine_ecs::entity::Entity;

use crate::affordances::{AffordanceId, Affordances};
use crate::choice::{Candidate, Choice, Doer, score_seeing};
use crate::decisions::DecisionSettings;
use crate::geography::{Geography, RegionId};
use crate::known::{EntityNumber, EntityNumbers, KnownEntities};
use crate::places::{PlaceFeelings, PlaceTime};
use crate::senses::Shown;

/// A* works in whole numbers, so a route's cost is counted in thousandths.
const COST_UNITS: f64 = 1000.0;

/// A way from one region to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Route {
    /// The destination.
    pub to: RegionId,
    /// The next region on the way: the destination itself, if it is one link away.
    pub next: RegionId,
    /// The route's cost, with fear of the regions entered counted in.
    pub cost: f32,
}

/// How afraid of a region an NPC is: how far below 0 its feeling is, from 0 to 1.
fn fear_of(places: Option<&PlaceFeelings>, region: RegionId, time: PlaceTime) -> f32 {
    places.map_or(0.0, |places| (-places.feeling(region, time)).max(0.0))
}

/// The region graph as one NPC sees it: each link's cost, scaled by its fear of the region the
/// link enters.
struct FearedGraph<'a> {
    geography: &'a Geography,
    /// For each region, what entering it multiplies a link's cost by.
    entering: Vec<f64>,
}

impl Graph for FearedGraph<'_> {
    fn node_count(&self) -> u32 {
        self.geography.regions().len() as u32
    }

    fn neighbors(&self, node: u32, out: &mut Vec<(u32, u32)>) {
        for link in self.geography.links(RegionId(node as u8)) {
            let cost = f64::from(link.cost) * self.entering[usize::from(link.to.0)] * COST_UNITS;
            let units = cost.round().clamp(1.0, f64::from(u32::MAX)) as u32;
            out.push((u32::from(link.to.0), units));
        }
    }

    /// No estimate, which makes the search Dijkstra's. A region graph has no coordinates to
    /// estimate from.
    fn heuristic(&self, _from: u32, _to: u32) -> u32 {
        0
    }
}

/// The cheapest route from `from` to `to` for an NPC with these place feelings, or nothing if no
/// links lead there. Staying put isn't a route.
pub fn route(
    geography: &Geography,
    places: Option<&PlaceFeelings>,
    time: PlaceTime,
    fear_detour: f32,
    from: RegionId,
    to: RegionId,
) -> Option<Route> {
    if from == to {
        return None;
    }
    let graph = FearedGraph {
        geography,
        entering: (0..geography.regions().len())
            .map(|index| {
                let fear = fear_of(places, RegionId(index as u8), time);
                1.0 + f64::from(fear_detour) * f64::from(fear)
            })
            .collect(),
    };
    let found = astar(
        &graph,
        u32::from(from.0),
        u32::from(to.0),
        graph.node_count() + 1,
    )
    .ok()?;
    let next = *found.nodes.get(1)?;
    Some(Route {
        to,
        next: RegionId(next as u8),
        cost: (found.cost as f64 / COST_UNITS) as f32,
    })
}

/// The game's data a journey is weighed against, and the time.
pub struct Surroundings<'a> {
    /// The regions and their links.
    pub geography: &'a Geography,
    /// The game's entity numbers, which say where a named entity's home is.
    pub numbers: &'a EntityNumbers,
    /// What each kind of entity offers.
    pub affordances: &'a Affordances,
    /// The game time, with the rate place feelings fade at.
    pub time: PlaceTime,
}

/// The NPC a journey is weighed for: where it is, and what it knows and feels about places.
pub struct Traveller<'a> {
    /// The region it is in.
    pub here: RegionId,
    /// What it has heard of. Only a region it knows of is somewhere it can decide to go.
    pub known: &'a KnownEntities,
    /// How it feels about places, if it has the place feelings part.
    pub places: Option<&'a PlaceFeelings>,
    /// How it believes someone it knows of to be, if it holds beliefs (decided Nov 14,
    /// `DECISIONS.md`, "organic events, build 9"): what an act done to them at the journey's
    /// end is hoped to be worth is read from this.
    pub believed: Option<&'a dyn Fn(EntityNumber) -> Option<Shown>>,
    /// On a map, how far it would walk to each place, in tiles, or nothing where no way leads
    /// (decided Nov 15, `DECISIONS.md`, "what a trip costs on a map").
    pub walks: Option<&'a dyn Fn(RegionId) -> Option<f32>>,
    /// The pull of its habit of an act (as it is counted) with a thing in this part of the day,
    /// if it keeps habits (routines build 7, "It pulls trips too"): added to what a trip is
    /// hoped to be worth.
    pub habit: Option<&'a dyn Fn(AffordanceId, Entity) -> f32>,
    /// Whether an act is open to it, for a mind of a kind that lacks some things (Nov 30, "The
    /// class says what it has"): a trip is hoped for only by acts it may do. Nothing, every act.
    pub open: Option<&'a dyn Fn(&crate::affordances::Affordance, Option<Entity>) -> bool>,
}

/// The best score the NPC would get in `region` now, among the affordances offered by named
/// entities it knows of whose home is there. Never below 0.
fn hope(
    region: RegionId,
    traveller: &Traveller<'_>,
    doer: &Doer<'_>,
    surroundings: &Surroundings<'_>,
    entity_of: &dyn Fn(EntityNumber) -> Option<Entity>,
    settings: &DecisionSettings,
) -> f32 {
    let mut best = 0.0_f32;
    for number in traveller.known.iter() {
        if surroundings.numbers.home(number) != Some(region) {
            continue;
        }
        let Some(kind) = surroundings.numbers.kind_id(number) else {
            continue;
        };
        let target = entity_of(number);
        let believed = traveller.believed.and_then(|believed| believed(number));
        for (_, affordance) in surroundings.affordances.offered_by(kind) {
            // An act that requires a memory of them is weighed only for someone in sight; sleep
            // is weighed by `decide` alone (routines build 4).
            if !affordance.requires.is_empty() || affordance.sleep.is_some() {
                continue;
            }
            if traveller.open.is_some_and(|open| !open(affordance, target)) {
                continue;
            }
            // Its habit of doing it with them, at this time of day.
            let habit = match (traveller.habit, target) {
                (Some(habit), Some(target)) => habit(affordance.counted_as, target),
                _ => 0.0,
            };
            best = best
                .max(score_seeing(affordance, doer, target, believed.as_ref(), settings) + habit);
        }
    }
    best
}

/// The journeys open to an NPC: one candidate for each region it knows of, other than its own,
/// that links lead to, in region order.
///
/// `entity_of` gives the entity that stands for a number, so the NPC's regard for a named NPC it
/// hopes to find can count. Where it gives nothing, the NPC hopes as of a stranger.
pub fn journeys(
    traveller: &Traveller<'_>,
    doer: &Doer<'_>,
    surroundings: &Surroundings<'_>,
    entity_of: &dyn Fn(EntityNumber) -> Option<Entity>,
    settings: &DecisionSettings,
) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for index in 0..surroundings.geography.regions().len() {
        let region = RegionId(index as u8);
        if region == traveller.here {
            continue;
        }
        let known = surroundings
            .numbers
            .of_region(region)
            .is_some_and(|number| traveller.known.knows(number));
        if !known {
            continue;
        }
        let Some(way) = route(
            surroundings.geography,
            traveller.places,
            surroundings.time,
            settings.fear_detour,
            traveller.here,
            region,
        ) else {
            continue;
        };
        // On a map, a place it can't walk to is no trip, and the walk adds to the cost.
        let walked = match traveller.walks {
            Some(walks) => match walks(region) {
                Some(tiles) => tiles,
                None => continue,
            },
            None => 0.0,
        };
        let feeling = traveller
            .places
            .map_or(0.0, |places| places.feeling(region, surroundings.time));
        let hoped = hope(region, traveller, doer, surroundings, entity_of, settings);
        candidates.push(Candidate {
            choice: Choice::Go {
                to: region,
                next: way.next,
            },
            score: hoped + settings.place * feeling
                - settings.travel * way.cost
                - settings.travel_per_tile * walked,
        });
    }
    candidates
}
