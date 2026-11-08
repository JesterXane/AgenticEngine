//! The village: 48 villagers in four lineages, with a social web and a lender, on a fixed timeline
//! (`DECISIONS.md`, "ECS Phase 2 showcase, Family tree"). Everything runs through Phase 2's ECS:
//! - `ChildOf` holds the lineages, and despawning a head takes its descendants;
//! - `Friends` (symmetric) is the web, and despawning either side cuts the pair;
//! - `Owes` refuses to let a lender be despawned while anyone owes them;
//! - a reactive query on `InSquare` rings each arrival and departure through observers;
//! - at dusk everyone sleeps, and a dawn bell, sent as delayed signals, wakes each family in turn.

use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::observer::{Enters, Leaves, Trigger};
use engine_ecs::query::{Has, Query, With};
use engine_ecs::relation::{ChildOf, Cleanup, Relation, RelationError};
use engine_ecs::schedule::{Phase, Phases, Res, ResMut};
use engine_ecs::signal::Signal;
use engine_ecs::world::{World, WorldConfig};
use std::collections::HashMap;

/// The fixed step's rate.
pub const STEP_HZ: u32 = 60;
/// How many lineages, and each one's surname.
pub const FAMILIES: u8 = 4;
pub const SURNAMES: [&str; 4] = ["Ashdown", "Brightwater", "Coldridge", "Dunmore"];
/// Each lineage's people: its head, the head's three children, then eight grandchildren, three to the
/// first child, three to the second and two to the third.
pub const FIRST_NAMES: [[&str; 12]; 4] = [
    [
        "Alder", "Ada", "Abel", "Anya", "Arlo", "Ava", "Axel", "Aria", "Ames", "Alma", "Asa",
        "Ayla",
    ],
    [
        "Bram", "Bea", "Bo", "Bryn", "Ben", "Bess", "Blair", "Bodi", "Bree", "Brook", "Byrd", "Bex",
    ],
    [
        "Cora", "Cal", "Cyd", "Cleo", "Cam", "Cass", "Cy", "Coby", "Cara", "Clem", "Coll", "Cid",
    ],
    [
        "Dell", "Dax", "Dee", "Dina", "Dov", "Dru", "Dot", "Dale", "Dean", "Dara", "Dian", "Dex",
    ],
];

/// The timeline, in steps: what happens as each one begins.
pub const DESPAWN_STEP: u64 = 400;
pub const REFUSE_STEP: u64 = 460;
pub const DUSK_STEP: u64 = 600;
/// The families the dawn bell wakes, in turn, and how long after dusk each one's bell rings.
pub const BELL_FAMILIES: [u8; 3] = [1, 2, 3];
pub const BELL_SECONDS: [f64; 3] = [2.0, 3.0, 4.0];
/// Where the timeline ends; the village holds still after it.
pub const END_STEP: u64 = 900;
/// The six stills: a name, and the step each is taken at.
pub const STAGES: [(&str, u64); 6] = [
    ("1-tree-and-web", 60),
    ("2-day-square", 260),
    ("3-lineage-gone", 420),
    ("4-despawn-refused", 480),
    ("5-night", 690),
    ("6-dawn-bell", 800),
];

/// The lineage whose head is despawned, and the lender, as (family, place in its list).
pub const DESPAWNED_FAMILY: u8 = 0;
pub const LENDER: (u8, usize) = (1, 0);
/// Who owes the lender, as (family, place in its list): two of the despawned lineage, and three others.
const DEBTORS: [(u8, usize); 5] = [(0, 5), (0, 6), (1, 1), (2, 5), (3, 4)];
/// How many friendships the seed makes.
const FRIENDSHIPS: usize = 30;
const SEED: u64 = 0x0FA3_11E5;

/// The square: a circle at the map's middle.
pub const SQUARE_RADIUS: f32 = 115.0;
/// Each family's homes cluster around one corner of the map.
pub const HOME_CORNERS: [(f32, f32); 4] = [
    (-230.0, -150.0),
    (230.0, -150.0),
    (-230.0, 150.0),
    (230.0, 150.0),
];
/// The least distance between two walkers' spots in the square.
pub const SPOT_GAP: f32 = 20.0;
/// How far a walker goes in a step.
const SPEED: f32 = 2.4;
/// How long a ring shows around a walker after they arrive or leave, in steps: half a second.
pub const RING_STEPS: u32 = 30;

/// The step the dawn bell's `turn`th family wakes by: the signal arrives as that step begins.
pub fn bell_step(turn: usize) -> u64 {
    DUSK_STEP + (BELL_SECONDS[turn] * f64::from(STEP_HZ)).round() as u64 + 1
}

/// A villager's name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Name(pub &'static str);
impl Component for Name {}
impl StateHash for Name {
    fn hash_state(&self, hasher: &mut StateHasher) {
        hasher.write_bytes(self.0.as_bytes());
    }
}

/// A villager's lineage and generation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Member {
    pub family: u8,
    pub generation: u8,
}
impl Component for Member {}
impl StateHash for Member {
    fn hash_state(&self, hasher: &mut StateHasher) {
        hasher.write_bytes(&[self.family, self.generation]);
    }
}

/// Where a villager is on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}
impl Component for Position {}
impl StateHash for Position {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.x.hash_state(hasher);
        self.y.hash_state(hasher);
    }
}

/// A villager's day: home, when to leave for a spot in the square, and when to come back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub home: (f32, f32),
    pub spot: (f32, f32),
    pub leave: u64,
    pub back: u64,
}
impl Component for Plan {}

/// Being in the square, added and removed often, so sparse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InSquare;
impl Component for InSquare {
    const STORAGE: Storage = Storage::Sparse;
}

/// Friends, both ways; despawning either side cuts the pair.
pub struct Friends;
impl Relation for Friends {
    type Data = ();
    const SYMMETRIC: bool = true;
    fn reverse(_: &()) {}
}

/// A debtor owes a lender, who can't be despawned while anyone does.
pub struct Owes;
impl Relation for Owes {
    type Data = ();
    const CLEANUP: Cleanup = Cleanup::Refuse;
}

/// The dawn bell, for one family's turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bell {
    pub family: u8,
}

/// An arrival or departure at the square, shown as a ring around the walker for a while.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    /// Whose: the ring follows them, or stays where they were if they were despawned.
    pub entity: Entity,
    pub x: f32,
    pub y: f32,
    pub arrival: bool,
    pub age: u32,
}

/// What the village counts, as the reactive query and the bell fire.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub arrivals: u64,
    pub departures: u64,
    pub wakes: u64,
    /// How many rows the walk system reached in the last step: sleepers are skipped.
    pub walked_last_step: u64,
    pub rings: Vec<Ring>,
    /// The families the bell has woken, in order.
    pub woken: Vec<u8>,
}
impl StateHash for Tally {
    fn hash_state(&self, hasher: &mut StateHasher) {
        for count in [
            self.arrivals,
            self.departures,
            self.wakes,
            self.walked_last_step,
        ] {
            count.hash_state(hasher);
        }
        hasher.write_bytes(&self.woken);
    }
}

/// The step the systems run in, set before each.
#[derive(Clone, Copy, Debug, Default)]
struct Clock(u64);

fn walk(mut walkers: Query<(&mut Position, &Plan)>, clock: Res<Clock>, mut tally: ResMut<Tally>) {
    let mut reached = 0;
    walkers.for_each(|(at, plan)| {
        reached += 1;
        let out = (plan.leave..plan.back).contains(&clock.0);
        let (gx, gy) = if out { plan.spot } else { plan.home };
        let (dx, dy) = (gx - at.x, gy - at.y);
        let far = (dx * dx + dy * dy).sqrt();
        if far <= SPEED {
            (at.x, at.y) = (gx, gy);
        } else {
            at.x += dx / far * SPEED;
            at.y += dy / far * SPEED;
        }
    });
    tally.walked_last_step = reached;
}

/// Marks who's in the square, which moves them in and out of the reactive query's match.
fn mark_square(mut commands: Commands, mut people: Query<(Entity, &Position, Has<InSquare>)>) {
    people.for_each(|(entity, at, inside)| {
        let now = at.x * at.x + at.y * at.y <= SQUARE_RADIUS * SQUARE_RADIUS;
        if now && !inside {
            commands.insert(entity, InSquare);
        } else if !now && inside {
            commands.remove::<InSquare>(entity);
        }
    });
}

fn age_rings(mut tally: ResMut<Tally>) {
    for ring in &mut tally.rings {
        ring.age += 1;
    }
    tally.rings.retain(|ring| ring.age < RING_STEPS);
}

type InTheSquare = With<InSquare>;

fn arrived(trigger: Trigger<Enters<InTheSquare>>, at: Query<&Position>, mut tally: ResMut<Tally>) {
    tally.arrivals += 1;
    if let Some(p) = trigger.entity().and_then(|e| at.get(e)) {
        tally.rings.push(Ring {
            entity: trigger.entity().expect("a reactive event has its entity"),
            x: p.x,
            y: p.y,
            arrival: true,
            age: 0,
        });
    }
}

/// Leaving fires before the change, so a despawned villager's place can still be read.
fn left(trigger: Trigger<Leaves<InTheSquare>>, at: Query<&Position>, mut tally: ResMut<Tally>) {
    tally.departures += 1;
    if let Some(p) = trigger.entity().and_then(|e| at.get(e)) {
        tally.rings.push(Ring {
            entity: trigger.entity().expect("a reactive event has its entity"),
            x: p.x,
            y: p.y,
            arrival: false,
            age: 0,
        });
    }
}

fn bell(trigger: Trigger<Signal<Bell>>, mut tally: ResMut<Tally>) {
    tally.wakes += 1;
    let family = trigger.event().payload.family;
    if !tally.woken.contains(&family) {
        tally.woken.push(family);
    }
}

/// One villager as a view sees them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Villager {
    pub name: &'static str,
    pub family: u8,
    pub generation: u8,
    /// Their place in their family's list, which places them in the tree.
    pub place: usize,
    pub alive: bool,
    pub asleep: bool,
    pub in_square: bool,
    pub at: (f32, f32),
    pub home: (f32, f32),
}

/// One villager as made: who they are, and their handle.
#[derive(Clone, Copy, Debug)]
struct Person {
    entity: Entity,
    name: &'static str,
    family: u8,
    generation: u8,
    place: usize,
    home: (f32, f32),
}

/// A family member's generation and parent's place, by their place in the list.
pub fn lineage_of(place: usize) -> (u8, Option<usize>) {
    match place {
        0 => (0, None),
        1..=3 => (1, Some(0)),
        4..=6 => (2, Some(1)),
        7..=9 => (2, Some(2)),
        _ => (2, Some(3)),
    }
}

/// The village's world, its phases, and what the timeline has done.
pub struct Village {
    world: World,
    phases: Phases,
    people: Vec<Person>,
    index: HashMap<Entity, usize>,
    ghosts: Vec<usize>,
    cut: Vec<(usize, usize)>,
    cleared: Vec<(usize, usize)>,
    refusal: Option<String>,
    log: Vec<String>,
}

impl std::fmt::Debug for Village {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Village").finish_non_exhaustive()
    }
}

impl Default for Village {
    fn default() -> Village {
        Village::new()
    }
}

impl Village {
    pub fn new() -> Village {
        let mut world = World::with_config(WorldConfig {
            deterministic: true,
            step_hz: STEP_HZ,
            profile: true,
            ..WorldConfig::default()
        })
        .expect("the village's settings are valid");
        world.register_hashed::<Name>();
        world.register_hashed::<Member>();
        world.register_hashed::<Position>();
        world.register_hashed_resource::<Tally>();
        world.insert_resource(Tally::default());
        world.insert_resource(Clock(0));
        world.observe(arrived);
        world.observe(left);
        world.observe(bell);

        let mut rng = Pcg32::new(SEED, 1);
        let mut people = Vec::new();
        let mut spots: Vec<(f32, f32)> = Vec::new();
        for family in 0..FAMILIES {
            let (cx, cy) = HOME_CORNERS[family as usize];
            for (place, name) in FIRST_NAMES[family as usize].iter().enumerate() {
                let (generation, parent) = lineage_of(place);
                let home = (
                    cx + ((place % 4) as f32 - 1.5) * 24.0,
                    cy + ((place / 4) as f32 - 1.0) * 24.0,
                );
                // A spot in the square at least SPOT_GAP from every other, so no walker hides another.
                let spot = loop {
                    let angle = rng.next_f32() * std::f32::consts::TAU;
                    let reach = rng.next_f32().sqrt() * (SQUARE_RADIUS - 18.0);
                    let spot = (
                        engine_core::math::cos(f64::from(angle)) as f32 * reach,
                        engine_core::math::sin(f64::from(angle)) as f32 * reach,
                    );
                    let apart = |other: &(f32, f32)| {
                        let (dx, dy) = (spot.0 - other.0, spot.1 - other.1);
                        dx * dx + dy * dy >= SPOT_GAP * SPOT_GAP
                    };
                    if spots.iter().all(apart) {
                        break spot;
                    }
                };
                spots.push(spot);
                let plan = Plan {
                    home,
                    spot,
                    leave: 60 + u64::from(rng.below(140)),
                    back: 330 + u64::from(rng.below(110)),
                };
                let entity = world.spawn((
                    Name(name),
                    Member { family, generation },
                    Position {
                        x: home.0,
                        y: home.1,
                    },
                    plan,
                ));
                if let Some(parent) = parent {
                    let parent = people[people.len() - place + parent];
                    let Person { entity: up, .. } = parent;
                    world.relate::<ChildOf>(entity, up, ());
                }
                people.push(Person {
                    entity,
                    name,
                    family,
                    generation,
                    place,
                    home,
                });
            }
        }
        let at = |(family, place): (u8, usize)| family as usize * 12 + place;
        let mut made = 0;
        while made < FRIENDSHIPS {
            let (a, b) = (rng.below(48) as usize, rng.below(48) as usize);
            let (a, b) = (people[a].entity, people[b].entity);
            if a != b
                && !world.has_pair::<Friends>(a, b)
                && world.parent(a) != Some(b)
                && world.parent(b) != Some(a)
            {
                world.relate::<Friends>(a, b, ());
                made += 1;
            }
        }
        let lender = people[at(LENDER)].entity;
        for debtor in DEBTORS {
            world.relate::<Owes>(people[at(debtor)].entity, lender, ());
        }

        let mut phases = Phases::new();
        phases.add(Phase::Physics, walk);
        phases.add(Phase::PostPhysics, mark_square);
        phases.add(Phase::PostPhysics, age_rings);
        phases
            .build(&mut world)
            .expect("the village's schedule is valid");
        let index = people
            .iter()
            .enumerate()
            .map(|(i, p)| (p.entity, i))
            .collect();
        Village {
            world,
            phases,
            people,
            index,
            ghosts: Vec::new(),
            cut: Vec::new(),
            cleared: Vec::new(),
            refusal: None,
            log: vec!["step 0: four lineages, 30 friendships, 5 debts to Bram".to_owned()],
        }
    }

    /// Runs one fixed step, after what the timeline does as it begins.
    pub fn step(&mut self) {
        let at = self.world.step();
        if at >= END_STEP {
            return;
        }
        match at {
            DESPAWN_STEP => self.despawn_lineage(),
            REFUSE_STEP => self.refuse_lender(),
            DUSK_STEP => self.dusk(),
            _ => {}
        }
        *self.world.resource_mut::<Clock>().expect("set when made") = Clock(at);
        self.phases.run_step(&mut self.world);
    }

    /// Despawns the first lineage's head: `ChildOf` takes the descendants, and `Friends` and `Owes`
    /// lose their pairs.
    fn despawn_lineage(&mut self) {
        let head = self.people[DESPAWNED_FAMILY as usize * 12];
        let mut going = vec![self.index[&head.entity]];
        let mut at = 0;
        while at < going.len() {
            let children = self.world.children(self.people[going[at]].entity);
            going.extend(children.iter().map(|c| self.index[c]));
            at += 1;
        }
        self.cut = self
            .friendships()
            .into_iter()
            .filter(|(a, b)| going.contains(a) || going.contains(b))
            .collect();
        self.cleared = self
            .debts()
            .into_iter()
            .filter(|(from, _)| going.contains(from))
            .collect();
        self.world.despawn(head.entity);
        self.log.push(format!(
            "step {DESPAWN_STEP}: despawned {} {}. ChildOf took {} descendants; Friends cut {} \
             friendships; {} debts went with their debtors",
            head.name,
            SURNAMES[head.family as usize],
            going.len() - 1,
            self.cut.len(),
            self.cleared.len()
        ));
        self.ghosts = going;
    }

    /// Tries to despawn the lender, whom `Owes` keeps.
    fn refuse_lender(&mut self) {
        let lender = self.people[self.lender()];
        let name_of = |e: &Entity| self.index.get(e).map_or("?", |i| self.people[*i].name);
        self.refusal = Some(match self.world.try_despawn(lender.entity) {
            Err(RelationError::Refused {
                relation, sources, ..
            }) => format!(
                "despawn {} refused: {relation} won't let him go while {} owe him",
                lender.name,
                sources.iter().map(name_of).collect::<Vec<_>>().join(", ")
            ),
            Err(other) => format!("despawn {} refused: {other}", lender.name),
            Ok(_) => format!("despawn {} went through", lender.name),
        });
        self.log.push(format!(
            "step {REFUSE_STEP}: {}",
            self.refusal.as_deref().unwrap_or_default()
        ));
    }

    /// Everyone sleeps, and the bell is sent to ring for each family in turn.
    fn dusk(&mut self) {
        for person in &self.people {
            if self.world.sleep(person.entity)
                && let Some(turn) = BELL_FAMILIES.iter().position(|f| *f == person.family)
            {
                let bell = Bell {
                    family: person.family,
                };
                self.world
                    .signal_after(person.entity, bell, BELL_SECONDS[turn]);
            }
        }
        self.log.push(format!(
            "step {DUSK_STEP}: dusk. Everyone sleeps; the bell is sent to wake {}",
            BELL_FAMILIES
                .iter()
                .zip(BELL_SECONDS)
                .enumerate()
                .map(|(turn, (f, s))| format!(
                    "{} as step {} begins ({s:.0} s, {} steps, after the dusk step)",
                    SURNAMES[*f as usize],
                    bell_step(turn),
                    (s * f64::from(STEP_HZ)).round()
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn step_number(&self) -> u64 {
        self.world.step()
    }

    /// The world's hash, with every villager's pairs folded in, since relations aren't components.
    pub fn hash(&self) -> u64 {
        let mut hasher = StateHasher::new();
        self.world.state_hash().hash_state(&mut hasher);
        for (child, parent) in self.lineage() {
            (child as u64, parent as u64).hash_state(&mut hasher);
        }
        for (a, b) in self.friendships() {
            (a as u64, b as u64).hash_state(&mut hasher);
        }
        for (a, b) in self.debts() {
            (a as u64, b as u64).hash_state(&mut hasher);
        }
        for person in &self.people {
            self.world.is_asleep(person.entity).hash_state(&mut hasher);
        }
        hasher.finish()
    }

    /// Every villager, alive or not, in the order made.
    pub fn villagers(&self) -> Vec<Villager> {
        self.people
            .iter()
            .map(|p| {
                let at = self
                    .world
                    .get::<Position>(p.entity)
                    .map_or((0.0, 0.0), |p| (p.x, p.y));
                Villager {
                    name: p.name,
                    family: p.family,
                    generation: p.generation,
                    place: p.place,
                    alive: self.world.contains(p.entity),
                    asleep: self.world.is_asleep(p.entity),
                    in_square: self.world.get::<InSquare>(p.entity).is_some(),
                    at,
                    home: p.home,
                }
            })
            .collect()
    }

    /// Each living child and its parent, by place in [`Village::villagers`].
    pub fn lineage(&self) -> Vec<(usize, usize)> {
        self.people
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i, self.index[&self.world.parent(p.entity)?])))
            .collect()
    }

    /// Each friendship once, lower place first.
    pub fn friendships(&self) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for (i, p) in self.people.iter().enumerate() {
            for (other, _) in self.world.targets::<Friends>(p.entity) {
                let j = self.index[&other];
                if i < j {
                    found.push((i, j));
                }
            }
        }
        found
    }

    /// Each debt, debtor then lender.
    pub fn debts(&self) -> Vec<(usize, usize)> {
        self.people
            .iter()
            .enumerate()
            .flat_map(|(i, p)| {
                self.world
                    .targets::<Owes>(p.entity)
                    .map(move |(lender, _)| (i, lender))
                    .collect::<Vec<_>>()
            })
            .map(|(i, lender)| (i, self.index[&lender]))
            .collect()
    }

    /// The lender's place.
    pub fn lender(&self) -> usize {
        LENDER.0 as usize * 12 + LENDER.1
    }

    /// Who the lineage's despawn took, by place.
    pub fn ghosts(&self) -> &[usize] {
        &self.ghosts
    }

    /// The friendships the despawn cut.
    pub fn cut_friendships(&self) -> &[(usize, usize)] {
        &self.cut
    }

    /// The debts that went with their debtors.
    pub fn cleared_debts(&self) -> &[(usize, usize)] {
        &self.cleared
    }

    /// What the refused despawn said, once it's been tried.
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    pub fn tally(&self) -> Tally {
        self.world
            .resource::<Tally>()
            .expect("set when made")
            .clone()
    }

    /// The rings showing now, by villager: their place, where the ring was made, whether it's an
    /// arrival, and how many steps old it is.
    pub fn rings(&self) -> Vec<(usize, (f32, f32), bool, u32)> {
        self.tally()
            .rings
            .iter()
            .filter_map(|r| Some((*self.index.get(&r.entity)?, (r.x, r.y), r.arrival, r.age)))
            .collect()
    }

    /// What the timeline has done, in order.
    pub fn log(&self) -> &[String] {
        &self.log
    }

    /// The time of day, by step.
    pub fn time_of_day(&self) -> &'static str {
        match self.step_number() {
            s if s < DUSK_STEP => "day",
            s if s < bell_step(0) - 1 => "night",
            _ => "dawn",
        }
    }
}
