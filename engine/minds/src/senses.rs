//! Perception: what an NPC senses now.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Living Minds host contract, step 9"):
//! - **No `WorldHost` trait.** The contract between a game and Living Minds is components,
//!   resources and messages: the game writes [`Whereabouts`], [`Kind`], [`WorldNumber`] and
//!   [`Player`] on what can be perceived, and Living Minds fills each NPC's [`Percepts`].
//! - **By region, for now.** An NPC perceives what shares its region. Sight and hearing proper
//!   come once, from track G's perception module (M13), when it is built.
//! - **Sixteen at most:** the player first, then those the NPC regards most strongly, then the
//!   rest in a fixed order.
//! - **Perceiving teaches:** what an NPC perceives, and the region it is in, become known to it.
//!
//! Perception isn't one of the parts a game picks: it feeds them. Its systems go in
//! [`SENSES_SET`]. Details: `docs/spec/minds.md`.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::{Res, ResMut};
use engine_ecs::signal::Asleep;

use crate::affordances::AffordanceId;
use crate::beliefs::BeliefRates;
use crate::data::{KindId, MAX_DRIVES, MAX_MOODS};
use crate::feelings::{Drives, Moods};
use crate::geography::RegionId;
use crate::gossip::ChattedAt;
use crate::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use crate::places::Whereabouts;
use crate::relationships::Relationships;
use crate::standing::{DoorOf, Ground, Link, Standing};
use engine_core::math::sqrt;
use engine_map::Side;

/// The set the perception and event systems go in, for `in_set`, `after` and `before`.
pub const SENSES_SET: &str = "minds.senses";

/// The most percepts an NPC keeps: the spec's encoder attends over this many.
pub const MAX_PERCEPTS: usize = 16;

/// The kind of thing an entity is: a kind from the world document. A component the game sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind(pub KindId);

impl Component for Kind {}

/// Marks an entity as a player. A tag the game sets; NPCs notice a player before anyone else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Player;

impl Component for Player {}

/// One thing an NPC perceives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Percept {
    /// The entity perceived.
    pub entity: Entity,
    /// Its number, if the game's data names it.
    pub number: Option<EntityNumber>,
    /// Its kind, if it has one.
    pub kind: Option<KindId>,
    /// Whether it is a player.
    pub player: bool,
}

/// No number, in the stored form.
const NO_NUMBER: u32 = u32::MAX;
/// No kind, in the stored form.
const NO_KIND: u16 = u16::MAX;

/// What an NPC perceives now: up to [`MAX_PERCEPTS`] things, the ones that matter most first.
/// 232 bytes.
///
/// A component. [`perceive`] refills it each time it runs for the NPC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Percepts {
    entities: [u64; MAX_PERCEPTS],
    numbers: [u32; MAX_PERCEPTS],
    kinds: [u16; MAX_PERCEPTS],
    /// Bit `i` is set if percept `i` is a player.
    players: u16,
    len: u8,
}

impl Component for Percepts {}

impl Default for Percepts {
    /// Perceiving nothing.
    fn default() -> Self {
        Percepts {
            entities: [0; MAX_PERCEPTS],
            numbers: [NO_NUMBER; MAX_PERCEPTS],
            kinds: [NO_KIND; MAX_PERCEPTS],
            players: 0,
            len: 0,
        }
    }
}

impl Percepts {
    /// How many things are perceived.
    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    /// Whether nothing is perceived.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// One percept, by its rank.
    pub fn get(&self, rank: usize) -> Option<Percept> {
        (rank < self.len()).then(|| Percept {
            entity: Entity::from_bits(self.entities[rank]),
            number: (self.numbers[rank] != NO_NUMBER).then_some(EntityNumber(self.numbers[rank])),
            kind: (self.kinds[rank] != NO_KIND).then_some(KindId(self.kinds[rank])),
            player: self.players & (1 << rank) != 0,
        })
    }

    /// Every percept, the ones that matter most first.
    pub fn iter(&self) -> impl Iterator<Item = Percept> + '_ {
        (0..self.len()).filter_map(|rank| self.get(rank))
    }

    /// Whether an entity is among the percepts.
    pub fn contains(&self, entity: Entity) -> bool {
        self.entities[..self.len()].contains(&entity.to_bits())
    }

    /// Percepts holding the first [`MAX_PERCEPTS`] of `percepts`, in the order given.
    pub fn from_percepts(percepts: impl IntoIterator<Item = Percept>) -> Percepts {
        let mut kept = Percepts::default();
        for percept in percepts {
            kept.push(percept);
        }
        kept
    }

    fn clear(&mut self) {
        *self = Percepts::default();
    }

    fn push(&mut self, percept: Percept) {
        let rank = self.len();
        if rank == MAX_PERCEPTS {
            return;
        }
        self.entities[rank] = percept.entity.to_bits();
        self.numbers[rank] = percept.number.map_or(NO_NUMBER, |number| number.0);
        self.kinds[rank] = percept.kind.map_or(NO_KIND, |kind| kind.0);
        if percept.player {
            self.players |= 1 << rank;
        }
        self.len += 1;
    }
}

/// One entity in the census: where it is, and what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Present {
    /// The entity.
    pub entity: Entity,
    /// The region it is in.
    pub region: RegionId,
    /// Its number, if the game's data names it.
    pub number: Option<EntityNumber>,
    /// Its kind, if it has one.
    pub kind: Option<KindId>,
    /// Whether it is a player.
    pub player: bool,
    /// Whether it is asleep. A sleeper is still there to be seen and spoken to.
    pub asleep: bool,
    /// Whether it has the gossip part's chat clock, so it can be drawn as a chat partner.
    pub gossips: bool,
    /// Whether it is sleeping (routines build 4): then it is neither seen nor spoken to. This
    /// is a mind's own sleep, not the tiers' `Asleep`.
    pub sleeping: bool,
}

impl Present {
    /// Whether there is anything to perceive it as: a number, a kind or a player's mark.
    fn perceivable(&self) -> bool {
        self.number.is_some() || self.kind.is_some() || self.player
    }
}

/// Who is where: everything with a [`Whereabouts`], sleepers included, as of this step. A resource
/// that [`take_census`] refills.
///
/// It exists because of band rates. A system given tick rates visits only the chunks due that
/// step, so it can't find the NPCs of another band by visiting. It reads them here, and reaches
/// one by direct lookup, which rates don't block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Census {
    present: Vec<Present>,
    /// Those sleeping (routines build 4), in entity order.
    sleepers: Vec<Entity>,
    /// The doors counted, the map each is on, and whose each is (map build 5).
    doors: Vec<(Entity, u8, String)>,
    /// Where each of `present` stands, in a world on a map, in the same order.
    stands: Vec<Option<Standing>>,
    /// The maps' grounds, in a world built on maps, by each map's place among them: then a mind
    /// with a standing perceives what its eyes see on its map (the walkable village, map builds
    /// 3 and 5).
    grounds: Vec<Ground>,
    /// The doors between the maps (map build 5).
    links: Vec<Link>,
    /// What each mind counted shows of itself, in the order counted.
    showing: Vec<(Entity, Shown)>,
    /// What the minds awake in each region are doing, for the regions that have any.
    doings: Vec<Doings>,
    /// What each awake mind is doing, by entity: what a mind on a map counts of those it sees.
    activities: Vec<(Entity, Activity)>,
    /// How beliefs change with time, as the game's feelings document has it. Nothing fades and
    /// nothing is put right until [`believe`](crate::beliefs::believe) has run.
    belief_rates: BeliefRates,
    /// Each thing that holds a stock, with its stock, in entity order (Nov 30, "A stock that
    /// regrows").
    stocks: Vec<(Entity, crate::stocks::Stock)>,
    /// Whether a villager may plan a gathering now (routines build 8a, "One a game-week"), as
    /// [`keep_gatherings`](crate::gatherings::keep_gatherings) last found.
    planning_open: bool,
    /// The gatherings running, as `keep_gatherings` last found (routines build 8a).
    running_gatherings: Vec<crate::gatherings::Running>,
}

/// What the minds awake in one region are doing (decided Nov 14, `DECISIONS.md`, "organic
/// events, build 7"): what a villager there can see of the others when it chooses.
/// [`show_doings`](crate::decisions::show_doings) counts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doings {
    /// The region.
    pub region: RegionId,
    /// How many minds are awake there: everything awake there that has an intent.
    pub minds: u32,
    /// How many of them are on their way out of the region.
    pub leaving: u32,
    /// How many are doing each act, by the affordance the act is counted as, in id order. An
    /// act nobody is doing isn't listed.
    pub acts: Vec<(AffordanceId, u32)>,
}

/// What an awake mind is doing, as another sees it for joining in: an act, by what the act is
/// counted as; on its way somewhere; or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Still,
    Leaving,
    Doing(AffordanceId),
}

/// A count as a share of the others, to one of `minds` that isn't among those counted.
fn share_of_others(count: u32, minds: u32) -> f32 {
    if minds < 2 {
        0.0
    } else {
        count as f32 / (minds - 1) as f32
    }
}

/// What anyone in the same region can tell of a mind (decided Nov 13, `DECISIONS.md`, "organic
/// events between NPCs: the approach"): its moods and how well its needs are met. Traits and
/// regard are not shown.
///
/// It is the mind's state as last settled, so a mind that has not been ticked for a while shows
/// what it felt then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// How strongly it feels each mood, in the feelings document's order.
    pub moods: [f32; MAX_MOODS],
    /// How satisfied each drive is: 1 is fully met.
    pub drives: [f32; MAX_DRIVES],
}

impl Shown {
    /// Calm, and in want of nothing: what a part a mind lacks shows as.
    pub const NOTHING: Shown = Shown {
        moods: [0.0; MAX_MOODS],
        drives: [1.0; MAX_DRIVES],
    };
}

impl Census {
    /// A census for a world on a map: minds with a standing perceive by their eyes on this
    /// ground.
    pub fn with_ground(ground: Ground) -> Census {
        Census::with_grounds(vec![ground])
    }

    /// A census for a world on several maps (map build 5), their grounds in the order of the
    /// maps' places among them.
    pub fn with_grounds(grounds: Vec<Ground>) -> Census {
        Census {
            grounds,
            ..Census::default()
        }
    }

    /// A census for a world on several maps with doors between them (map build 5).
    pub fn with_maps(grounds: Vec<Ground>, links: Vec<Link>) -> Census {
        Census {
            grounds,
            links,
            ..Census::default()
        }
    }

    /// The doors between the maps.
    pub fn links(&self) -> &[Link] {
        &self.links
    }

    /// The doors to go through from map `map` to a place, by their places among the links:
    /// none if the place is on that map; one straight onto a map that has it; or, from an
    /// inside, out and in at another (map build 5; two doors at most, mine). Nothing if no way
    /// leads there.
    pub fn route(&self, map: u8, place: RegionId) -> Option<Vec<usize>> {
        let has = |on: u8| {
            self.ground_of(on)
                .is_some_and(|ground| ground.has_place(place))
        };
        if has(map) {
            return Some(Vec::new());
        }
        let links = &self.links;
        if let Some(straight) = links.iter().position(|link| {
            (link.outside.0 == map && has(link.inside.0))
                || (link.inside.0 == map && has(link.outside.0))
        }) {
            return Some(vec![straight]);
        }
        let out = links.iter().position(|link| link.inside.0 == map)?;
        let outside = links[out].outside.0;
        let into = links
            .iter()
            .position(|link| link.outside.0 == outside && has(link.inside.0))?;
        Some(vec![out, into])
    }

    /// The door between two maps, if one joins them: its place among the links.
    fn link_between(&self, a: u8, b: u8) -> Option<&Link> {
        self.links.iter().find(|link| {
            (link.outside.0, link.inside.0) == (a, b) || (link.outside.0, link.inside.0) == (b, a)
        })
    }

    /// Whether a link's door is open: the building's door on the map outside.
    fn link_open(&self, link: &Link) -> bool {
        self.ground_of(link.outside.0)
            .and_then(|ground| ground.door_open(&link.building))
            == Some(true)
    }

    /// Whether `who` sees a spot on a map (map build 5): on its own map as its ground sees it;
    /// on the map a door joins to its own, only through that door, open, as far as its eyes
    /// reach (decided Nov 15, "how far one sees through an open one": as through any opening).
    /// The far map is laid against the doorway, its way out turned to the near map's way in;
    /// the line from `who` to the spot must pass through the doorway, with nothing in the way
    /// on either side (mine).
    pub fn sees(&self, who: &Standing, (map, at): (u8, (f32, f32))) -> bool {
        if map == who.map() {
            return self
                .ground_of(map)
                .is_some_and(|ground| ground.sees(who, at));
        }
        let Some(link) = self.link_between(who.map(), map) else {
            return false;
        };
        if !self.link_open(link) {
            return false;
        }
        let (Some(near), Some(far)) = (self.ground_of(who.map()), self.ground_of(map)) else {
            return false;
        };
        let door = Doorway::of(link, who.map());
        // The spot as the near map would have it.
        let seen = door.to_near(at);
        if !near.in_view(who, seen) {
            return false;
        }
        // Where the line crosses the threshold: within the doorway, and between them.
        let (vx, vy) = who.at();
        let (dx, dy) = door.near_out;
        let along =
            |p: (f32, f32)| (p.0 - door.near_threshold.0) * dx + (p.1 - door.near_threshold.1) * dy;
        let (from, to) = (along((vx, vy)), along(seen));
        if from * to >= 0.0 {
            return false;
        }
        let share = from / (from - to);
        let cross = (vx + (seen.0 - vx) * share, vy + (seen.1 - vy) * share);
        let aside =
            (cross.0 - door.near_threshold.0) * -dy + (cross.1 - door.near_threshold.1) * dx;
        if aside.abs() > 0.5 {
            return false;
        }
        near.clear_between(who.at(), cross) && far.clear_between(door.to_far(cross), at)
    }

    /// For a sound on another map than the hearer's, joined to it by a door (map build 5): how
    /// far it is through the door (from the sound to the cell inside the door on its map, a
    /// tile through, and from the cell outside it to the hearer), and whether the way is clear,
    /// the door open and nothing in the way on either side; nothing on the hearer's own map or
    /// one no door joins. A closed door is heard through as a wall (decided Nov 15).
    pub fn heard_through(
        &self,
        hearer: &Standing,
        (map, at): (u8, (f32, f32)),
    ) -> Option<(f32, bool)> {
        if map == hearer.map() {
            return None;
        }
        let link = self.link_between(hearer.map(), map)?;
        let door = Doorway::of(link, hearer.map());
        let (near, far) = (self.ground_of(hearer.map())?, self.ground_of(map)?);
        let length = |a: (f32, f32), b: (f32, f32)| {
            let (x, y) = (b.0 - a.0, b.1 - a.1);
            sqrt(f64::from(x * x + y * y)) as f32
        };
        let distance = length(at, door.far_cell) + 1.0 + length(door.near_cell, hearer.at());
        let clear = self.link_open(link)
            && far.clear_between(at, door.far_cell)
            && near.clear_between(door.near_cell, hearer.at());
        Some((distance, clear))
    }

    /// The middle of the cell by the door to map `to`, on map `from`: where one on `from` hears a
    /// sound through it come from.
    pub fn doorway(&self, from: u8, to: u8) -> Option<(f32, f32)> {
        Some(Doorway::of(self.link_between(from, to)?, from).near_cell)
    }

    /// How far one standing at `standing` walks to the nearest open cell of a place, in tiles,
    /// through the doors between maps its route takes (decided Nov 15, "what a trip costs on a
    /// map"); nothing where no way leads.
    pub fn walk_to(&self, standing: &Standing, place: RegionId) -> Option<f32> {
        let mut map = standing.map();
        let mut at = standing.at();
        let mut walked = 0.0;
        for index in self.route(map, place)? {
            let link = &self.links[index];
            let (near, far) = if link.outside.0 == map {
                (link.outside, link.inside)
            } else {
                (link.inside, link.outside)
            };
            walked += self.ground_of(map)?.walk_to_cell(at, near.1)?;
            map = far.0;
            at = (far.1.0 as f32 + 0.5, far.1.1 as f32 + 0.5);
        }
        Some(walked + self.ground_of(map)?.walk_to(at, place)?)
    }

    /// The first map's ground, in a world built on maps: the ground of a world on one map.
    pub fn ground(&self) -> Option<&Ground> {
        self.grounds.first()
    }

    /// The first map's ground, to change a door on it.
    pub fn ground_mut(&mut self) -> Option<&mut Ground> {
        self.grounds.first_mut()
    }

    /// Every map's ground, by the map's place among them.
    pub fn grounds(&self) -> &[Ground] {
        &self.grounds
    }

    /// The ground of the map of this place among them.
    pub fn ground_of(&self, map: u8) -> Option<&Ground> {
        self.grounds.get(usize::from(map))
    }

    /// The ground of the map of this place among them, to change a door on it.
    pub fn ground_of_mut(&mut self, map: u8) -> Option<&mut Ground> {
        self.grounds.get_mut(usize::from(map))
    }

    /// The building whose door an entity counted is, if it is a door.
    pub fn door_of(&self, entity: Entity) -> Option<&str> {
        self.door(entity).map(|(_, name)| name)
    }

    /// The map a door counted is on, and its building's name, if the entity is a door.
    pub fn door(&self, entity: Entity) -> Option<(u8, &str)> {
        self.doors
            .iter()
            .find(|(door, ..)| *door == entity)
            .map(|(_, map, name)| (*map, name.as_str()))
    }

    /// Whether the door an entity counted is, is open; nothing if it is no door.
    pub fn door_open(&self, entity: Entity) -> Option<bool> {
        let (map, name) = self.door(entity)?;
        self.ground_of(map)?.door_open(name)
    }

    /// Where something counted stands, if it stands anywhere.
    pub fn standing_of(&self, entity: Entity) -> Option<Standing> {
        self.present
            .iter()
            .zip(&self.stands)
            .find(|(present, _)| present.entity == entity)
            .and_then(|(_, stands)| *stands)
    }

    /// Everything counted, in the order the ECS visits it, which is the fixed order.
    pub fn all(&self) -> &[Present] {
        &self.present
    }

    /// Whether a cell on a map is a doorway: the cell by a door between maps, on either side.
    /// A doorway is never blocked (decided Nov 18, "Never blocked"): nobody standing on one is
    /// in anyone's way.
    pub fn in_doorway(&self, map: u8, cell: (u32, u32)) -> bool {
        self.links
            .iter()
            .any(|link| link.outside == (map, cell) || link.inside == (map, cell))
    }

    /// Whether a mind is sleeping (routines build 4), as the census last counted it.
    pub fn sleeping(&self, entity: Entity) -> bool {
        self.sleepers.binary_search(&entity).is_ok()
    }

    /// What is in a region.
    pub fn in_region(&self, region: RegionId) -> impl Iterator<Item = &Present> {
        self.present
            .iter()
            .filter(move |present| present.region == region)
    }

    /// What an entity shows of itself: its moods and how well its needs are met. Nothing for
    /// one with neither moods nor drives, or that isn't counted.
    pub fn shown(&self, entity: Entity) -> Option<&Shown> {
        self.showing
            .iter()
            .find(|(shower, _)| *shower == entity)
            .map(|(_, shown)| shown)
    }

    /// What the minds awake in a region are doing. Nothing for a region with none, and nothing
    /// anywhere unless the game runs `show_doings` and something can be joined.
    pub fn doings(&self, region: RegionId) -> Option<&Doings> {
        self.doings.iter().find(|doings| doings.region == region)
    }

    /// The share of the others awake in a region who are doing an act, as it looks to a mind
    /// there that is choosing, and so doing none: those doing it out of the minds less one.
    /// Nothing where it would be alone.
    pub fn share_doing(&self, region: RegionId, act: AffordanceId) -> f32 {
        self.doings(region).map_or(0.0, |doings| {
            let count = doings
                .acts
                .iter()
                .find(|(counted, _)| *counted == act)
                .map_or(0, |(_, count)| *count);
            share_of_others(count, doings.minds)
        })
    }

    /// The share of the others awake in a region who are on their way out, in the same way.
    pub fn share_leaving(&self, region: RegionId) -> f32 {
        self.doings(region)
            .map_or(0.0, |doings| share_of_others(doings.leaving, doings.minds))
    }

    /// How beliefs change with time: what a mind's beliefs are read with.
    pub fn belief_rates(&self) -> BeliefRates {
        self.belief_rates
    }

    /// What a thing holds of its stock at game time `now`, if it holds one (Nov 30).
    pub fn stock(&self, entity: Entity, now: f64) -> Option<f32> {
        self.stocks
            .iter()
            .find(|(held, _)| *held == entity)
            .map(|(_, stock)| stock.left(now))
    }

    /// Whether a villager may plan a gathering now (routines build 8a): what `decide` offers
    /// planning by.
    pub fn planning_open(&self) -> bool {
        self.planning_open
    }

    /// Sets whether a villager may plan a gathering now.
    pub(crate) fn set_planning_open(&mut self, open: bool) {
        self.planning_open = open;
    }

    /// The gatherings running (routines build 8a): what `decide` pulls minds toward.
    pub fn running_gatherings(&self) -> &[crate::gatherings::Running] {
        &self.running_gatherings
    }

    /// Sets the gatherings running.
    pub(crate) fn set_running_gatherings(&mut self, running: Vec<crate::gatherings::Running>) {
        self.running_gatherings = running;
    }

    /// Sets how beliefs change with time.
    pub(crate) fn set_belief_rates(&mut self, rates: BeliefRates) {
        self.belief_rates = rates;
    }

    /// Replaces what the minds in each region are doing.
    pub(crate) fn set_doings(&mut self, doings: Vec<Doings>) {
        self.doings = doings;
    }

    /// What an awake mind is doing, as [`show_doings`](crate::decisions::show_doings) last
    /// counted it. Nothing for a sleeper, something with no intent, or where nothing can be
    /// joined.
    pub fn activity(&self, entity: Entity) -> Option<Activity> {
        self.activities
            .binary_search_by_key(&entity, |(held, _)| *held)
            .ok()
            .map(|at| self.activities[at].1)
    }

    pub(crate) fn set_activities(&mut self, mut activities: Vec<(Entity, Activity)>) {
        activities.sort_unstable_by_key(|(entity, _)| *entity);
        self.activities = activities;
    }

    /// The shares of those a mind sees who are doing each act, and who are on their way out
    /// (the walkable village: on a map joining in counts those a mind can see). Those seen that
    /// aren't awake minds don't count. Nothing when it sees no awake mind.
    pub fn shares_seen(&self, seen: &Percepts) -> (Vec<(AffordanceId, f32)>, f32) {
        let mut minds = 0_u32;
        let mut leaving = 0_u32;
        let mut acts: Vec<(AffordanceId, u32)> = Vec::new();
        for percept in seen.iter() {
            let Some(activity) = self.activity(percept.entity) else {
                continue;
            };
            minds += 1;
            match activity {
                Activity::Still => {}
                Activity::Leaving => leaving += 1,
                Activity::Doing(act) => match acts.iter_mut().find(|(held, _)| *held == act) {
                    Some((_, count)) => *count += 1,
                    None => acts.push((act, 1)),
                },
            }
        }
        if minds == 0 {
            return (Vec::new(), 0.0);
        }
        acts.sort_unstable_by_key(|(act, _)| *act);
        let share = |count: u32| count as f32 / minds as f32;
        (
            acts.into_iter()
                .map(|(act, count)| (act, share(count)))
                .collect(),
            share(leaving),
        )
    }

    /// Every mind counted that shows something, with what it shows, in the order counted.
    pub fn showing(&self) -> &[(Entity, Shown)] {
        &self.showing
    }

    /// The entity that stands for a number, if one does.
    pub fn entity_of(&self, number: EntityNumber) -> Option<Entity> {
        self.present
            .iter()
            .find(|present| present.number == Some(number))
            .map(|present| present.entity)
    }
}

/// Everything in the world with a region. Naming `Asleep` is what reaches sleepers.
type Counted<'a> = (
    Entity,
    &'a Whereabouts,
    Option<&'a WorldNumber>,
    Option<&'a Kind>,
    Has<Player>,
    Has<Asleep>,
    Has<ChattedAt>,
    (
        Option<&'a Standing>,
        Option<&'a DoorOf>,
        Option<&'a crate::sleep::Sleep>,
        Option<&'a crate::stocks::Stock>,
    ),
);

/// Refills the [`Census`] with everything that has a [`Whereabouts`].
///
/// A game adds it to a step phase as `take_census.in_set(SENSES_SET)`, before the systems that
/// read the census, and **without tick rates**: it has to see every chunk every step.
pub fn take_census(mut census: ResMut<Census>, mut things: Query<Counted<'_>>) {
    census.present.clear();
    census.stands.clear();
    census.doors.clear();
    census.sleepers.clear();
    census.stocks.clear();
    things.for_each(
        |(
            entity,
            whereabouts,
            number,
            kind,
            player,
            asleep,
            gossips,
            (standing, door, sleep, stock),
        )| {
            if let Some(stock) = stock {
                census.stocks.push((entity, *stock));
            }
            let sleeping = sleep.is_some_and(crate::sleep::Sleep::asleep);
            if sleeping {
                census.sleepers.push(entity);
            }
            census.stands.push(standing.copied());
            if let Some(door) = door {
                let map = standing.map_or(0, Standing::map);
                census.doors.push((entity, map, door.0.clone()));
            }
            census.present.push(Present {
                entity,
                region: whereabouts.0,
                number: number.map(|number| number.0),
                kind: kind.map(|kind| kind.0),
                player,
                asleep,
                gossips,
                sleeping,
            });
        },
    );
    census.sleepers.sort_unstable();
}

/// Everything placed in the world that has moods or drives. Naming `Asleep` reaches sleepers.
type Shower<'a> = (
    Entity,
    &'a Whereabouts,
    Option<&'a Moods>,
    Option<&'a Drives>,
    Has<Asleep>,
);

/// Fills the [`Census`] with what each mind shows of itself: its moods and how well its needs
/// are met, as last settled. [`decide`](crate::decisions::decide) reads it for the affordances
/// whose appeal reads the one they are done to.
///
/// A game that wants villagers to see each other's state adds it to a step phase as
/// `show_minds.in_set(SENSES_SET).after("take_census")`, after whatever settles feelings and
/// before the systems that read the census, and **without tick rates**. Without it nobody shows
/// anything, and such appeals pull nothing.
pub fn show_minds(mut census: ResMut<Census>, mut minds: Query<Shower<'_>>) {
    let census = &mut *census;
    census.showing.clear();
    minds.for_each(|(entity, _, moods, drives, _)| {
        if moods.is_some() || drives.is_some() {
            census.showing.push((
                entity,
                Shown {
                    moods: moods.map_or(Shown::NOTHING.moods, |moods| *moods.values()),
                    drives: drives.map_or(Shown::NOTHING.drives, |drives| *drives.values()),
                },
            ));
        }
    });
}

/// An NPC that perceives.
type Perceiver<'a> = (
    Entity,
    &'a Whereabouts,
    &'a mut Percepts,
    Option<&'a Relationships>,
    Option<&'a mut KnownEntities>,
    Option<&'a Standing>,
);

/// Fills every awake NPC's [`Percepts`] with what shares its region, and makes what it perceives,
/// and the region itself, known to it.
///
/// In a world on a map (the census has a [`Ground`]), an NPC with a [`Standing`] perceives
/// instead what its eyes see, whatever region it is in: what stands within its eyes' cone and
/// reach or close by, with nothing that can't be seen through between (decided Nov 15,
/// `DECISIONS.md`, "map build 3, where a mind stands"). What has no standing is not seen by it.
/// An NPC with no standing still perceives its region.
///
/// A game adds it to a step phase as `perceive.in_set(SENSES_SET).after("take_census")`. It may
/// be given tick rates. It needs the [`Census`] and [`EntityNumbers`] resources. To be perceived,
/// an entity needs [`Whereabouts`] and at least one of [`WorldNumber`], [`Kind`] and [`Player`].
/// To perceive, an NPC needs [`Whereabouts`] and [`Percepts`]; [`Relationships`] and
/// [`KnownEntities`] are used if it has them.
pub fn perceive(census: Res<Census>, numbers: Res<EntityNumbers>, mut npcs: Query<Perceiver<'_>>) {
    let mut ranked: Vec<(bool, f32, Percept)> = Vec::new();
    npcs.for_each(
        |(npc, whereabouts, percepts, relationships, known, standing)| {
            let region = whereabouts.0;
            ranked.clear();
            // Asleep, it sees nothing (routines build 4).
            if census.sleeping(npc) {
                percepts.clear();
                return;
            }
            // By the eyes on its map, by the region otherwise. Nothing on another map is seen.
            let eyes =
                standing.and_then(|standing| census.ground_of(standing.map()).zip(Some(standing)));
            ranked.extend(
                census
                    .present
                    .iter()
                    .zip(&census.stands)
                    .filter(|(present, stands)| match eyes {
                        // On another map, through a door between them (map build 5).
                        Some((ground, standing)) => stands.is_some_and(|stands| {
                            if stands.map() == standing.map() {
                                ground.sees(standing, stands.at())
                            } else {
                                census.sees(standing, (stands.map(), stands.at()))
                            }
                        }),
                        None => present.region == region,
                    })
                    .map(|(present, _)| present)
                    // A sleeper is not seen (routines build 4).
                    .filter(|present| {
                        present.entity != npc && present.perceivable() && !present.sleeping
                    })
                    .map(|present| {
                        let regard = relationships
                            .and_then(|relationships| relationships.toward(present.entity))
                            .map_or(0.0, |regard| regard.trust + regard.affection + regard.fear);
                        let percept = Percept {
                            entity: present.entity,
                            number: present.number,
                            kind: present.kind,
                            player: present.player,
                        };
                        (present.player, regard, percept)
                    }),
            );
            // The player first, then by regard. A stable sort keeps the fixed order among equals.
            ranked.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));

            percepts.clear();
            for &(_, _, percept) in ranked.iter().take(MAX_PERCEPTS) {
                percepts.push(percept);
            }
            if let Some(known) = known {
                if let Some(number) = numbers.of_region(region) {
                    known.learn(number);
                }
                for percept in percepts.iter() {
                    if let Some(number) = percept.number {
                        known.learn(number);
                    }
                }
            }
        },
    );
}

/// A door between maps as one side of it sees it: the near map is the looker's.
struct Doorway {
    /// The middle of the cell by the door on each map.
    near_cell: (f32, f32),
    far_cell: (f32, f32),
    /// The middle of the threshold, on the near map, and the way out of the near cell across it.
    near_threshold: (f32, f32),
    near_out: (f32, f32),
    /// The same on the far map.
    far_threshold: (f32, f32),
    far_out: (f32, f32),
}

/// A side as the way out across it.
fn way(side: Side) -> (f32, f32) {
    match side {
        Side::North => (0.0, -1.0),
        Side::East => (1.0, 0.0),
        Side::South => (0.0, 1.0),
        Side::West => (-1.0, 0.0),
    }
}

impl Doorway {
    /// The door of `link` as seen from map `near`.
    fn of(link: &Link, near: u8) -> Doorway {
        let middle = |cell: (u32, u32)| (cell.0 as f32 + 0.5, cell.1 as f32 + 0.5);
        // On the map outside, the cell outside the door is crossed into going out of the
        // building; on the inside's map, the entrance is crossed out of.
        let out_a = way(link.sides.0);
        let out_b = way(link.sides.1);
        let cell_a = middle(link.outside.1);
        let cell_b = middle(link.inside.1);
        // Going in from outside crosses against the building's way out; the threshold is half a
        // cell from each cell, towards the other.
        let a = (
            cell_a,
            (cell_a.0 - out_a.0 * 0.5, cell_a.1 - out_a.1 * 0.5),
            (-out_a.0, -out_a.1),
        );
        let b = (
            cell_b,
            (cell_b.0 + out_b.0 * 0.5, cell_b.1 + out_b.1 * 0.5),
            out_b,
        );
        let (n, f) = if link.outside.0 == near {
            (a, b)
        } else {
            (b, a)
        };
        Doorway {
            near_cell: n.0,
            near_threshold: n.1,
            near_out: n.2,
            far_cell: f.0,
            far_threshold: f.1,
            far_out: f.2,
        }
    }

    /// A spot on the far map as the near map would have it: the far map laid against the
    /// doorway, its way across turned to carry on the near map's.
    fn to_near(&self, at: (f32, f32)) -> (f32, f32) {
        // Crossing from near to far goes along near_out, and on the far map along -far_out.
        let from = (-self.far_out.0, -self.far_out.1);
        let to = self.near_out;
        let (c, s) = (from.0 * to.0 + from.1 * to.1, from.0 * to.1 - from.1 * to.0);
        let (x, y) = (at.0 - self.far_threshold.0, at.1 - self.far_threshold.1);
        (
            self.near_threshold.0 + c * x - s * y,
            self.near_threshold.1 + s * x + c * y,
        )
    }

    /// A spot on the near map as the far map would have it.
    fn to_far(&self, at: (f32, f32)) -> (f32, f32) {
        let from = self.near_out;
        let to = (-self.far_out.0, -self.far_out.1);
        let (c, s) = (from.0 * to.0 + from.1 * to.1, from.0 * to.1 - from.1 * to.0);
        let (x, y) = (at.0 - self.near_threshold.0, at.1 - self.near_threshold.1);
        (
            self.far_threshold.0 + c * x - s * y,
            self.far_threshold.1 + s * x + c * y,
        )
    }
}
