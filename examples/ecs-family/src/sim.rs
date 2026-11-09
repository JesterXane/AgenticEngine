//! The village: 48 villagers in four lineages, with a social web and a lender, on a fixed timeline
//! (`DECISIONS.md`, "ECS Phase 2 showcase, Family tree"). Everything runs through Phase 2's ECS:
//! - `ChildOf` holds the lineages, and despawning a head takes its descendants;
//! - `Friends` (symmetric) is the web, and despawning either side cuts the pair;
//! - `Owes` refuses to let a lender be despawned while anyone owes them;
//! - a reactive query on `InSquare` rings each arrival and departure through observers;
//! - at dusk everyone sleeps, and a dawn bell, sent as delayed signals, wakes each family in turn;
//! - each villager is an instance of their family's `IsA` prefab and reads its crest through it, so
//!   repainting a prefab recolours the family;
//! - `Home`'s hooks count homes taken and freed; the log arrives as messages; departures are counted
//!   from removal tracking; `Changed` and `Added` count this step's moves and arrivals;
//! - surnames are read through `Up<ChildOf, &Surname>`, the tree is visited parents first by a
//!   cascade, and a text query with a variable counts debtors whose lender is in the square
//!   (`DECISIONS.md`, "ECS Phase 2 demo, how the village shows them").

use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Hooks, Instance, Storage, Track};
use engine_ecs::dsl::DslQuery;
use engine_ecs::entity::Entity;
use engine_ecs::message::{MessageReader, Removed};
use engine_ecs::observer::{Enters, Leaves, Trigger};
use engine_ecs::query::{Added, Changed, Has, Query, QueryState, With};
use engine_ecs::relation::{ChildOf, Cleanup, Prefab, Relation, RelationError, Up};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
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
/// The step a family's prefab is repainted as it begins, which family, and its new crest.
pub const REPAINT_STEP: u64 = 500;
pub const REPAINT_FAMILY: u8 = 2;
/// A darker warm tan: apart from white text and backing, every other crest, and the web's, the
/// debts' and the cuts' colours (`DECISIONS.md`, "ECS Family tree, review of the extended village").
pub const REPAINT_CREST: [f32; 3] = [0.75, 0.55, 0.3];
/// Each family's crest, the colour its prefab holds, in linear light.
pub const CRESTS: [[f32; 3]; 4] = [
    [1.0, 0.45, 0.2],
    [0.25, 0.65, 1.0],
    [0.35, 0.85, 0.4],
    [0.85, 0.45, 0.95],
];
/// The families the dawn bell wakes, in turn, and how long after dusk each one's bell rings.
pub const BELL_FAMILIES: [u8; 3] = [1, 2, 3];
pub const BELL_SECONDS: [f64; 3] = [2.0, 3.0, 4.0];
/// Where the timeline ends; the village holds still after it.
pub const END_STEP: u64 = 900;
/// The seven stills: a name, and the step each is taken at.
pub const STAGES: [(&str, u64); 7] = [
    ("1-tree-and-web", 60),
    ("2-day-square", 260),
    ("3-lineage-gone", 420),
    ("4-despawn-refused", 480),
    ("5-repaint", 520),
    ("6-night", 690),
    ("7-dawn-bell", 800),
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
/// Tracked per row, so `Changed<Position>` passes only the walkers that moved.
impl Component for Position {
    const TRACK: Track = Track::Entity;
}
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

/// A family's colour. Only its prefab holds one; each villager reads it through `IsA`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crest(pub [f32; 3]);
impl Component for Crest {
    const INSTANCE: Instance = Instance::Inherit;
}
impl StateHash for Crest {
    fn hash_state(&self, hasher: &mut StateHasher) {
        for channel in self.0 {
            channel.hash_state(hasher);
        }
    }
}

/// A lineage's surname. Only its head holds it; everyone else reads it through `Up<ChildOf, ..>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surname(pub &'static str);
impl Component for Surname {}
impl StateHash for Surname {
    fn hash_state(&self, hasher: &mut StateHasher) {
        hasher.write_bytes(self.0.as_bytes());
    }
}

/// A villager's home. Its hooks count the homes taken and freed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Home {
    pub x: f32,
    pub y: f32,
}
impl Component for Home {
    const HOOKS: Hooks = Hooks {
        on_add: Some(|world, _| {
            world.resource_mut::<Homes>().expect("set when made").taken += 1;
        }),
        on_remove: Some(|world, _| {
            world.resource_mut::<Homes>().expect("set when made").freed += 1;
        }),
        ..Hooks::NONE
    };
}

/// What `Home`'s hooks counted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Homes {
    pub taken: u64,
    pub freed: u64,
}
impl StateHash for Homes {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.taken.hash_state(hasher);
        self.freed.hash_state(hasher);
    }
}

/// One line of the log, sent as a message and kept by the log system.
#[derive(Clone, Debug, PartialEq)]
pub struct LogLine(pub String);

/// The log, as the log system has read it.
#[derive(Clone, Debug, Default)]
struct LogBook(Vec<String>);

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
    /// Counted from removal tracking of `InSquare`, which lists the despawned too.
    pub departures: u64,
    /// The walkers `Changed<Position>` passed this step, and the villagers `Added<InSquare>` did.
    pub moved_last_step: u64,
    pub arrived_last_step: u64,
    /// Every arrival `Added<InSquare>` has passed, which should match the reactive query's.
    pub added_arrivals: u64,
    /// What `Added<InSquare>` passed in each of the last `RING_STEPS` steps, newest last: as long as a
    /// green ring shows.
    pub arrived_window: Vec<u64>,
    pub wakes: u64,
    /// How many rows the walk system reached in the last step: sleepers are skipped.
    pub walked_last_step: u64,
    pub rings: Vec<Ring>,
    /// The families the bell has woken, in order.
    pub woken: Vec<u8>,
}
impl Tally {
    /// Arrivals `Added<InSquare>` passed in the last `RING_STEPS` steps.
    pub fn arrived_recently(&self) -> u64 {
        self.arrived_window.iter().sum()
    }
}

impl StateHash for Tally {
    fn hash_state(&self, hasher: &mut StateHasher) {
        for count in [
            self.arrivals,
            self.departures,
            self.wakes,
            self.walked_last_step,
            self.moved_last_step,
            self.arrived_last_step,
            self.added_arrivals,
        ] {
            count.hash_state(hasher);
        }
        hasher.write_bytes(&self.woken);
    }
}

/// The step the systems run in, set before each.
#[derive(Clone, Copy, Debug, Default)]
struct Clock(u64);

/// Where each walker who moves this step gets to, so the walk writes only them.
#[derive(Clone, Debug, Default)]
struct Moves(Vec<(Entity, f32, f32)>);

/// Reads every awake walker and plans the moves: sleepers are skipped.
fn plan_walk(
    mut walkers: Query<(Entity, &Position, &Plan)>,
    clock: Res<Clock>,
    mut moves: ResMut<Moves>,
    mut tally: ResMut<Tally>,
) {
    moves.0.clear();
    let mut reached = 0;
    walkers.for_each(|(entity, at, plan)| {
        reached += 1;
        let out = (plan.leave..plan.back).contains(&clock.0);
        let (gx, gy) = if out { plan.spot } else { plan.home };
        let (dx, dy) = (gx - at.x, gy - at.y);
        let far = (dx * dx + dy * dy).sqrt();
        let next = if far <= SPEED {
            (gx, gy)
        } else {
            (at.x + dx / far * SPEED, at.y + dy / far * SPEED)
        };
        if next != (at.x, at.y) {
            moves.0.push((entity, next.0, next.1));
        }
    });
    tally.walked_last_step = reached;
}

/// Writes only the walkers who move, so `Changed<Position>` passes just them.
fn walk(mut positions: Query<&mut Position>, moves: Res<Moves>) {
    for (entity, x, y) in &moves.0 {
        if let Some(at) = positions.get_mut(*entity) {
            (at.x, at.y) = (*x, *y);
        }
    }
}

/// Counts this step's moves and arrivals by change filters, and departures by removal tracking.
fn count_changes(
    mut moved: Query<Entity, Changed<Position>>,
    mut arrived: Query<Entity, Added<InSquare>>,
    mut gone: Removed<InSquare>,
    mut tally: ResMut<Tally>,
) {
    let mut count = 0;
    moved.for_each(|_| count += 1);
    tally.moved_last_step = count;
    let mut count = 0;
    arrived.for_each(|_| count += 1);
    tally.arrived_last_step = count;
    tally.added_arrivals += count;
    tally.arrived_window.push(count);
    if tally.arrived_window.len() > RING_STEPS as usize {
        tally.arrived_window.remove(0);
    }
    tally.departures += gone.read().count() as u64;
}

/// Keeps each log line sent as a message.
fn write_log(mut lines: MessageReader<LogLine>, mut book: ResMut<LogBook>) {
    book.0.extend(lines.read().map(|line| line.0.clone()));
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
    pub entity: Entity,
    pub name: &'static str,
    /// The crest read through their prefab, or for the despawned, their prefab's.
    pub crest: [f32; 3],
    /// Read through `Up<ChildOf, &Surname>` while they live.
    pub surname: Option<&'static str>,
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
    prefabs: [Entity; 4],
    ghosts: Vec<usize>,
    cut: Vec<(usize, usize)>,
    cleared: Vec<(usize, usize)>,
    refusal: Option<String>,
    /// Each villager's surname, as `Up` read it last, and each family's, kept once its lineage is gone.
    surnames: Vec<Option<&'static str>>,
    family_surnames: [Option<&'static str>; 4],
    up: QueryState<(Entity, Up<ChildOf, &'static Surname>)>,
    /// Living villagers, parents first, as the cascade visits them.
    order: Vec<usize>,
    cascade: QueryState<Entity, With<Member>>,
    /// `Name, (Owes, $l), $l: InSquare`, and what it counted last.
    debtors: DslQuery,
    debtors_count: u64,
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
        world.register_hashed::<Crest>();
        world.register_hashed::<Surname>();
        world.register_hashed_resource::<Tally>();
        world.register_hashed_resource::<Homes>();
        world
            .register::<InSquare>()
            .expect("the square's marker can be stored");
        world.insert_resource(Tally::default());
        world.insert_resource(Homes::default());
        world.insert_resource(LogBook::default());
        world.insert_resource(Moves::default());
        world.insert_resource(Clock(0));
        world.observe(arrived);
        world.observe(left);
        world.observe(bell);

        let prefabs: [Entity; 4] =
            std::array::from_fn(|family| world.spawn((Crest(CRESTS[family]), Prefab)));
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
                let entity = world
                    .instantiate(prefabs[family as usize])
                    .expect("the prefab is live");
                world.insert(entity, Name(name));
                world.insert(entity, Member { family, generation });
                world.insert(
                    entity,
                    Position {
                        x: home.0,
                        y: home.1,
                    },
                );
                world.insert(entity, plan);
                world.insert(
                    entity,
                    Home {
                        x: home.0,
                        y: home.1,
                    },
                );
                if parent.is_none() {
                    world.insert(entity, Surname(SURNAMES[family as usize]));
                }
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
        phases.add(Phase::Input, write_log);
        phases.add(Phase::PrePhysics, plan_walk);
        phases.add(Phase::Physics, walk);
        // Rings age before the square's marks make new ones, so a ring lasts the RING_STEPS steps the
        // arrivals counter covers; the counts read the marks once they've applied.
        phases.add(Phase::PostPhysics, age_rings.named("age_rings"));
        phases.add(
            Phase::PostPhysics,
            mark_square.named("mark_square").after("age_rings"),
        );
        phases.add(Phase::PostPhysics, count_changes.after("mark_square"));
        phases
            .build(&mut world)
            .expect("the village's schedule is valid");
        world.send_message(LogLine(
            "step 0: four lineages, 30 friendships, 5 debts to Bram".to_owned(),
        ));
        let up = QueryState::new(&mut world);
        let cascade = QueryState::new(&mut world);
        let debtors = DslQuery::parse(&world, "Name, (Owes, $l), $l: InSquare")
            .expect("the debtors' query is valid");
        let index = people
            .iter()
            .enumerate()
            .map(|(i, p)| (p.entity, i))
            .collect();
        let mut village = Village {
            world,
            phases,
            people,
            index,
            prefabs,
            ghosts: Vec::new(),
            cut: Vec::new(),
            cleared: Vec::new(),
            refusal: None,
            surnames: Vec::new(),
            family_surnames: [None; 4],
            up,
            order: Vec::new(),
            cascade,
            debtors,
            debtors_count: 0,
        };
        village.refresh();
        village
    }

    /// Reads what the views show through queries: surnames through `Up`, the tree's order through the
    /// cascade, and the debtors' count through the text query.
    fn refresh(&mut self) {
        let index = &self.index;
        let mut surnames = vec![None; self.people.len()];
        self.up.for_each(&mut self.world, |(entity, surname)| {
            if let Some(i) = index.get(&entity) {
                surnames[*i] = Some(surname.0);
            }
        });
        for (person, surname) in self.people.iter().zip(&surnames) {
            if surname.is_some() {
                self.family_surnames[person.family as usize] = *surname;
            }
        }
        self.surnames = surnames;
        let mut order = Vec::new();
        self.cascade
            .for_each_cascade::<ChildOf>(&mut self.world, |entity| order.push(index[&entity]));
        self.order = order;
        self.debtors_count = self.debtors.count(&self.world) as u64;
    }

    fn note(&mut self, line: String) {
        self.world.send_message(LogLine(line));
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
            REPAINT_STEP => self.repaint(),
            DUSK_STEP => self.dusk(),
            _ => {}
        }
        *self.world.resource_mut::<Clock>().expect("set when made") = Clock(at);
        self.phases.run_step(&mut self.world);
        self.refresh();
    }

    /// Repaints a family's prefab: every member reads the new crest through `IsA` at once.
    fn repaint(&mut self) {
        let prefab = self.prefabs[REPAINT_FAMILY as usize];
        if let Some(crest) = self.world.get_mut::<Crest>(prefab) {
            crest.0 = REPAINT_CREST;
        }
        let members = self
            .people
            .iter()
            .filter(|p| p.family == REPAINT_FAMILY && self.world.contains(p.entity))
            .count();
        self.note(format!(
            "step {REPAINT_STEP}: {}'s prefab gets a new crest; all {members} read it through IsA",
            SURNAMES[REPAINT_FAMILY as usize]
        ));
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
        let line = format!(
            "step {DESPAWN_STEP}: despawned {} {}. ChildOf took {} descendants; Friends cut {} \
             friendships; {} debts went with their debtors",
            head.name,
            SURNAMES[head.family as usize],
            going.len() - 1,
            self.cut.len(),
            self.cleared.len()
        );
        self.note(line);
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
        let line = format!(
            "step {REFUSE_STEP}: {}",
            self.refusal.as_deref().unwrap_or_default()
        );
        self.note(line);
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
        self.note(format!(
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
            .zip(&self.surnames)
            .map(|(p, surname)| {
                let at = self
                    .world
                    .get::<Position>(p.entity)
                    .map_or((0.0, 0.0), |p| (p.x, p.y));
                let crest = self
                    .world
                    .get::<Crest>(p.entity)
                    .or_else(|| self.world.get::<Crest>(self.prefabs[p.family as usize]))
                    .map_or([0.5; 3], |c| c.0);
                Villager {
                    entity: p.entity,
                    name: p.name,
                    crest,
                    surname: *surname,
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

    /// What the timeline has done, in order, as the log system read it from messages.
    pub fn log(&self) -> &[String] {
        &self.world.resource::<LogBook>().expect("set when made").0
    }

    /// A family's prefab.
    pub fn prefab(&self, family: u8) -> Entity {
        self.prefabs[family as usize]
    }

    /// Whether an entity holds its own crest, rather than reading its prefab's: writing reaches only
    /// an owned value.
    pub fn owns_crest(&mut self, entity: Entity) -> bool {
        self.world.get_mut::<Crest>(entity).is_some()
    }

    /// Homes taken and freed, as `Home`'s hooks counted them.
    pub fn homes(&self) -> (u64, u64) {
        let homes = self.world.resource::<Homes>().expect("set when made");
        (homes.taken, homes.freed)
    }

    /// A family's surname as `Up` last read it, kept after its lineage is gone.
    pub fn surname_of(&self, family: u8) -> Option<&'static str> {
        self.family_surnames[family as usize]
    }

    /// Living villagers by place, parents first, as `for_each_cascade::<ChildOf>` visited them.
    pub fn cascade_order(&self) -> &[usize] {
        &self.order
    }

    /// What `Name, (Owes, $l), $l: InSquare` counted after the last step.
    pub fn debtors_query_count(&self) -> u64 {
        self.debtors_count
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
