//! The market: 2,000 walkers from trait templates trading coins over 10,000 still goods, on a fixed
//! timeline (`DECISIONS.md`, "ECS Phase 3 showcase, Rewind, step 13"). Everything runs through Phase
//! 3's ECS:
//! - every component is derived `Reflect`; `Purse` is at version 2, with a migration from version 1;
//!   `Stride` skips a field, and `DrawCache` is opaque on purpose, for the lint;
//! - walkers and goods come from templates built from traits, loaded as JSON, and the traits' systems
//!   are named in code and added once when the phases build;
//! - a rewind ring takes a snapshot every step and keeps the last 5 seconds; the timeline scrubs it back
//!   3 seconds and forward again, diffs two of its snapshots, resumes from an earlier one into a
//!   different future, then saves and loads the world, migrates a version-1 save and runs the lint.
//!
//! The market's hash reads every walker by its `WalkerId`, not its handle, since a restore remaps
//! handles.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, QueryState};
use engine_ecs::reflect::{ReflectError, Value};
use engine_ecs::rewind::{Rewind, RewindConfig};
use engine_ecs::schedule::{Phase, Phases, Res, ResMut};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_platform::timing::Clock as _;

/// The fixed step's rate.
pub const STEP_HZ: u32 = 60;
/// Who walks the market: each template and how many, 2,000 in all.
pub const WALKERS: [(&str, u32); 3] = [("Villager", 1600), ("Merchant", 300), ("Guard", 100)];
/// The still goods spawned at once from the `Goods` template.
pub const GOODS: usize = 10_000;
/// How many walkers a burst from the `T` key spawns.
pub const BURST: usize = 200;
/// The market's half width and half height, in world units, its middle at the origin.
pub const HALF: (f32, f32) = (560.0, 385.0);
/// How near two walkers must come to bump, and so to trade.
pub const BUMP: f32 = 6.0;
/// How often a walker picks a new heading, in steps.
pub const TURN_EVERY: u64 = 90;

/// The timeline, in ticks: one a fixed step, whether the market steps, scrubs or holds.
pub const GOODS_TICK: u64 = 60;
/// Live play ends, and scrubbing back begins.
pub const LIVE_END: u64 = 600;
/// Scrubbing takes this many ticks each way, moving the head this many snapshots: 3 seconds.
pub const SCRUB_TICKS: u64 = 60;
pub const SCRUB_BACK: usize = 180;
pub const BACK_TICK: u64 = LIVE_END + SCRUB_TICKS;
pub const FORWARD_TICK: u64 = BACK_TICK + SCRUB_TICKS;
/// The diff is taken as scrubbing ends; play resumes from the earlier snapshot at this tick.
pub const RESUME_TICK: u64 = 740;
/// How many steps the resumed, different future plays.
pub const RESUMED_STEPS: u64 = 120;
pub const RESUMED_END: u64 = RESUME_TICK + 1 + RESUMED_STEPS;
/// The save, the version-1 migration and the lint run at this tick.
pub const SAVE_TICK: u64 = 870;
/// Where the timeline ends; after it the market plays on, and the keys work.
pub const END_TICK: u64 = 900;
/// The seven stills: a name, and the tick each is taken at.
pub const STAGES: [(&str, u64); 7] = [
    ("1-market-fills", 120),
    ("2-live", 600),
    ("3-scrubbed-back", 660),
    ("4-scrubbed-forward", 720),
    ("5-diff", 740),
    ("6-resumed", 861),
    ("7-save-migrate-lint", 880),
];
/// The walker whose JSON the live panel shows.
pub const SHOWN_WALKER: u32 = 7;

/// Each walker's own number, which outlives a restore's remapped handles.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkerId(pub u32);

/// Where something stands on the market floor.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct Pos {
    pub x: f32,
    pub y: f32,
}

/// How far a walker goes each step.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct Vel {
    pub x: f32,
    pub y: f32,
}

/// How fast a walker goes, and how often it bumped, which saves leave out.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct Stride {
    pub speed: f32,
    /// Bumps so far, for the walker's own use: skipped, so the lint lists it.
    #[reflect(skip)]
    pub bumps: u8,
}

/// A walker's coins, and how many it has spent. Version 1 had no `spent`.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
#[component(id = "market::Purse", version = 2, migrate(from = 1, with = purse_v1))]
pub struct Purse {
    pub coins: u32,
    pub spent: u32,
}

/// `Purse` as version 1 had it, only to write the version-1 save the migration reads.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
#[component(id = "market::Purse", version = 1)]
pub struct PurseV1 {
    pub coins: u32,
}

/// Version 1 to 2: `spent` starts at nothing.
fn purse_v1(mut value: Value) -> Result<Value, ReflectError> {
    value.add_field("spent", Value::UInt(0))?;
    Ok(value)
}

/// What a walker does.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Villager,
    Merchant,
    Guard,
}

/// A crate, a sack or a stall.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Goods {
    pub kind: u8,
}

/// What the view caches per entity: opaque on purpose, so the lint lists it apart.
#[derive(Component, Clone, Debug, Default, PartialEq)]
#[component(opaque)]
pub struct DrawCache(pub Vec<u32>);

/// The step count, as the systems read it.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock {
    pub step: u64,
}

/// Whether everyone heads for the middle: what the resumed future changes.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq)]
pub struct Festival {
    pub on: bool,
}

/// Every trade made.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq)]
pub struct Ledger {
    pub trades: u32,
}

/// The traits, as JSON data: what each gives and which named systems act on it.
pub const TRAITS: &str = r#"[
  {"trait": "Walks", "components": {"Pos": {"x": 0, "y": 0}, "Vel": {"x": 0, "y": 0}, "Stride": {"speed": 1.2}}, "systems": ["wander"]},
  {"trait": "Carries", "components": {"Purse": {"coins": 5, "spent": 0}}, "systems": ["trade"]},
  {"trait": "Belongs", "components": {"WalkerId": 0, "Role": "Villager"}},
  {"trait": "Stock", "components": {"Pos": {"x": 0, "y": 0}, "Goods": {"kind": 0}}}
]"#;

/// The templates, as JSON data: Merchant and Guard inherit from Villager and override fields.
pub const TEMPLATES: &str = r#"[
  {"template": "Villager", "traits": ["Belongs", "Walks", "Carries"]},
  {"template": "Merchant", "parent": "Villager", "overrides": {"Role": "Merchant", "Purse.coins": 40, "Stride.speed": 0.6}},
  {"template": "Guard", "parent": "Villager", "overrides": {"Role": "Guard", "Purse.coins": 0, "Stride.speed": 2.0}},
  {"template": "Goods", "traits": ["Stock"]}
]"#;

/// A number from a number, the same on every build: SplitMix64's finaliser.
pub fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A heading for a walker at a step, as a unit vector.
pub fn heading(id: u32, step: u64) -> (f32, f32) {
    let turn = (mix(u64::from(id) << 32 ^ step) % 6_283) as f64 / 1_000.0;
    (
        engine_core::math::cos(turn) as f32,
        engine_core::math::sin(turn) as f32,
    )
}

/// Where a walker starts.
fn start_at(id: u32) -> Pos {
    let h = mix(u64::from(id) ^ 0x5EED);
    let x = (h % 1_000) as f32 / 1_000.0 * 2.0 - 1.0;
    let y = ((h >> 20) % 1_000) as f32 / 1_000.0 * 2.0 - 1.0;
    Pos {
        x: x * (HALF.0 - 10.0),
        y: y * (HALF.1 - 10.0),
    }
}

fn tick_clock(mut clock: ResMut<Clock>) {
    clock.step += 1;
}

/// Each walker turns every so often, heads for the middle in the festival, and bounces off the walls.
pub fn wander(
    mut walkers: Query<(&WalkerId, &mut Pos, &mut Vel, &Stride)>,
    clock: Res<Clock>,
    festival: Res<Festival>,
) {
    let step = clock.step;
    let pull = festival.on;
    walkers.for_each(|(id, pos, vel, stride)| {
        if (step + u64::from(id.0) * 7).is_multiple_of(TURN_EVERY) {
            let (x, y) = heading(id.0, step);
            (vel.x, vel.y) = (x * stride.speed, y * stride.speed);
        }
        if pull {
            let length = (pos.x * pos.x + pos.y * pos.y).sqrt().max(1.0);
            vel.x = vel.x * 0.9 - pos.x / length * stride.speed * 0.1;
            vel.y = vel.y * 0.9 - pos.y / length * stride.speed * 0.1;
        }
        pos.x += vel.x;
        pos.y += vel.y;
        if pos.x.abs() > HALF.0 {
            pos.x = pos.x.clamp(-HALF.0, HALF.0);
            vel.x = -vel.x;
        }
        if pos.y.abs() > HALF.1 {
            pos.y = pos.y.clamp(-HALF.1, HALF.1);
            vel.y = -vel.y;
        }
    });
}

/// Walkers that bump trade: a villager with coins pays a merchant one. Pairs are taken in order of
/// their ids, so the result doesn't depend on the order rows are stored in.
pub fn trade(mut walkers: Traders<'_, '_>, mut ledger: ResMut<Ledger>) {
    trade_with(&mut walkers, &mut ledger);
}

/// The walkers a trade touches: each one's entity, and its id, place, role, purse and stride.
pub type Traders<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static WalkerId,
        &'static Pos,
        &'static Role,
        &'static mut Purse,
        &'static mut Stride,
    ),
>;

/// [`trade`]'s work, for a system built on it (`examples/ecs-hotreload`'s edit): returns each merchant
/// paid, once per payment.
pub fn trade_with(walkers: &mut Traders<'_, '_>, ledger: &mut Ledger) -> Vec<Entity> {
    let mut payees = Vec::new();
    let mut all: Vec<(u32, Entity, f32, f32, Role)> = Vec::new();
    walkers.for_each(|(entity, id, pos, role, _, _)| all.push((id.0, entity, pos.x, pos.y, *role)));
    all.sort_by_key(|w| w.0);
    // A grid of cells as wide as a bump, so each walker checks only its neighbours.
    let cell = |x: f32, y: f32| ((x / BUMP).floor() as i32, (y / BUMP).floor() as i32);
    let mut grid: std::collections::BTreeMap<(i32, i32), Vec<usize>> = Default::default();
    for (i, w) in all.iter().enumerate() {
        grid.entry(cell(w.2, w.3)).or_default().push(i);
    }
    let mut pairs = Vec::new();
    for (i, a) in all.iter().enumerate() {
        let (cx, cy) = cell(a.2, a.3);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for j in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                    let b = &all[*j];
                    let (ex, ey) = (a.2 - b.2, a.3 - b.3);
                    if *j > i && ex * ex + ey * ey < BUMP * BUMP {
                        pairs.push((i, *j));
                    }
                }
            }
        }
    }
    pairs.sort_unstable();
    for (i, j) in pairs {
        let (a, b) = (all[i], all[j]);
        for e in [a.1, b.1] {
            if let Some((_, _, _, _, _, stride)) = walkers.get_mut(e) {
                stride.bumps = stride.bumps.wrapping_add(1);
            }
        }
        let (payer, payee) = match (a.4, b.4) {
            (Role::Villager, Role::Merchant) => (a.1, b.1),
            (Role::Merchant, Role::Villager) => (b.1, a.1),
            _ => continue,
        };
        let paid = match walkers.get_mut(payer) {
            Some((_, _, _, _, purse, _)) if purse.coins > 0 => {
                purse.coins -= 1;
                purse.spent += 1;
                true
            }
            _ => false,
        };
        if paid {
            if let Some((_, _, _, _, purse, _)) = walkers.get_mut(payee) {
                purse.coins += 1;
            }
            ledger.trades += 1;
            payees.push(payee);
        }
    }
    payees
}

/// A walker as the view draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub id: u32,
    pub at: (f32, f32),
    pub role: Role,
    pub coins: u32,
}

/// A still good as the view draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Good {
    pub at: (f32, f32),
    pub kind: u8,
}

/// One bar of the timeline: a snapshot's rows held, and whether it's a base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub rows: usize,
    pub base: bool,
    pub step: u64,
}

/// What the save, migration and lint found, for the last panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub bytes: usize,
    pub save_ms: f64,
    pub load_ms: f64,
    pub hash_before: u64,
    pub hash_after: u64,
    pub migrated: String,
    pub lint: String,
}

/// What a resume dropped, and where it went back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resumed {
    pub from_step: u64,
    pub dropped: usize,
    /// The original timeline's hash at the step the resumed one ends on, which it differs from.
    pub original_end: Option<u64>,
}

/// The market, its rewind ring, and where its timeline is.
pub struct Market {
    world: World,
    phases: Phases,
    rewind: Rewind,
    tick: u64,
    /// Once a key is pressed, the timeline stops driving and the keys do.
    manual: bool,
    /// The world a scrub shows, and the snapshot it shows.
    shown: Option<(World, usize)>,
    walkers: Vec<Shown>,
    goods: Vec<Good>,
    /// Every live step's hash, to check a scrub against: (step, hash).
    recorded: Vec<(u64, u64)>,
    next_id: u32,
    diff: Option<String>,
    /// What [`Market::walker_json`] gives, kept from the last refresh.
    walker_json: Option<String>,
    resumed: Option<Resumed>,
    checked: Option<Checked>,
    saved: Option<Vec<u8>>,
    clock: engine_host::HostClock,
}

impl std::fmt::Debug for Market {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Market")
            .field("tick", &self.tick)
            .field("walkers", &self.walkers.len())
            .finish()
    }
}

impl Default for Market {
    fn default() -> Market {
        Market::new()
    }
}

/// A world that registers the market's types, empty, for the market or for a restore or load.
pub fn fresh_world() -> World {
    let mut world = World::new();
    world.register::<WalkerId>().unwrap();
    world.register::<Pos>().unwrap();
    world.register::<Vel>().unwrap();
    world.register::<Stride>().unwrap();
    world.register::<Purse>().unwrap();
    world.register::<Role>().unwrap();
    world.register::<Goods>().unwrap();
    world.register::<DrawCache>().unwrap();
    world.register_reflected_resource::<Clock>();
    world.register_reflected_resource::<Festival>();
    world.register_reflected_resource::<Ledger>();
    world
}

/// The market's systems: the clock, plus the traits' named ones.
fn phases() -> Phases {
    let mut phases = Phases::new();
    phases.add(Phase::Input, tick_clock);
    phases.name_system("wander", Phase::Physics, wander);
    phases.name_system("trade", Phase::PostPhysics, trade);
    phases
}

/// Loads the traits and templates, which saves and snapshots don't hold.
fn load_templates(world: &mut World) {
    world.load_traits_json(TRAITS).expect("the traits load");
    world
        .load_templates_json(TEMPLATES)
        .expect("the templates load");
}

impl Market {
    pub fn new() -> Market {
        let mut world = fresh_world();
        world.insert_resource(Clock::default());
        world.insert_resource(Festival::default());
        world.insert_resource(Ledger::default());
        load_templates(&mut world);
        let mut next_id = 0;
        for (template, count) in WALKERS {
            let first = next_id;
            world
                .spawn_template_with(template, count as usize, |i, row| {
                    let id = first + i as u32;
                    row.set(WalkerId(id));
                    row.set(start_at(id));
                })
                .expect("the walkers' templates are loaded");
            next_id += count;
        }
        let mut phases = phases();
        phases
            .build(&mut world)
            .expect("the market's systems build");
        let mut market = Market {
            world,
            phases,
            rewind: Rewind::new(RewindConfig::default(), STEP_HZ),
            tick: 0,
            manual: false,
            shown: None,
            walkers: Vec::new(),
            goods: Vec::new(),
            recorded: Vec::new(),
            next_id,
            diff: None,
            walker_json: None,
            resumed: None,
            checked: None,
            saved: None,
            clock: engine_host::HostClock::new(),
        };
        market.rewind.record(&market.world);
        market.refresh();
        market
    }

    /// The ticks run so far.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The live world's step.
    pub fn step_number(&self) -> u64 {
        self.world.step()
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn rewind(&self) -> &Rewind {
        &self.rewind
    }

    /// Whether the keys drive it now.
    pub fn is_manual(&self) -> bool {
        self.manual
    }

    /// Whether the timeline holds the world still this tick: after the diff and after the resumed
    /// steps, while nothing is scrubbed.
    pub fn is_holding(&self) -> bool {
        let t = self.tick;
        !self.manual
            && self.shown.is_none()
            && ((t > FORWARD_TICK && t <= RESUME_TICK) || (RESUMED_END..END_TICK).contains(&t))
    }

    /// The step of what's shown: the scrubbed snapshot's, or the live world's.
    pub fn shown_step(&self) -> u64 {
        match &self.shown {
            Some((world, _)) => world.step(),
            None => self.world.step(),
        }
    }

    /// The walkers shown: the live world's, or the scrubbed snapshot's.
    pub fn walkers(&self) -> &[Shown] {
        &self.walkers
    }

    pub fn goods(&self) -> &[Good] {
        &self.goods
    }

    /// The snapshot a scrub shows, if one does.
    pub fn head(&self) -> Option<usize> {
        self.shown.as_ref().map(|(_, index)| *index)
    }

    pub fn diff(&self) -> Option<&str> {
        self.diff.as_deref()
    }

    pub fn resumed(&self) -> Option<Resumed> {
        self.resumed
    }

    pub fn checked(&self) -> Option<&Checked> {
        self.checked.as_ref()
    }

    /// The ring as the timeline draws it, oldest first.
    pub fn bars(&self) -> Vec<Bar> {
        (0..self.rewind.len())
            .map(|i| {
                let snapshot = self.rewind.get(i).expect("in the ring");
                Bar {
                    rows: snapshot.row_count(),
                    base: snapshot.is_base(),
                    step: snapshot.step(),
                }
            })
            .collect()
    }

    /// A live step's hash as it was recorded.
    pub fn recorded_hash(&self, step: u64) -> Option<u64> {
        self.recorded
            .iter()
            .rev()
            .find(|(s, _)| *s == step)
            .map(|(_, h)| *h)
    }

    /// The hash of what's shown: every walker by id, with its place, heading, coins and role; the
    /// goods; the trades; and the step.
    pub fn hash(&self) -> u64 {
        let mut hasher = StateHasher::new();
        let step = match &self.shown {
            Some((world, _)) => world.step(),
            None => self.world.step(),
        };
        step.hash_state(&mut hasher);
        for w in &self.walkers {
            u64::from(w.id).hash_state(&mut hasher);
            u64::from(w.at.0.to_bits()).hash_state(&mut hasher);
            u64::from(w.at.1.to_bits()).hash_state(&mut hasher);
            u64::from(w.coins).hash_state(&mut hasher);
            (w.role as u64).hash_state(&mut hasher);
        }
        (self.goods.len() as u64).hash_state(&mut hasher);
        for g in &self.goods {
            u64::from(g.at.0.to_bits()).hash_state(&mut hasher);
            u64::from(g.at.1.to_bits()).hash_state(&mut hasher);
            u64::from(g.kind).hash_state(&mut hasher);
        }
        let ledger = match &self.shown {
            Some((world, _)) => world.resource::<Ledger>().copied(),
            None => self.world.resource::<Ledger>().copied(),
        };
        u64::from(ledger.map_or(0, |l| l.trades)).hash_state(&mut hasher);
        hasher.finish()
    }

    /// Reads what's shown out of its world: walkers by id, then goods in storage order.
    fn refresh(&mut self) {
        let world = match &mut self.shown {
            Some((world, _)) => world,
            None => &mut self.world,
        };
        let (walkers, goods) = read(world);
        self.walker_json = walker_json(world);
        self.walkers = walkers;
        self.goods = goods;
    }

    /// One live step, recorded in the ring.
    fn live_step(&mut self) {
        self.phases.run_step(&mut self.world);
        self.rewind.record(&self.world);
        self.refresh();
        let hash = self.hash();
        self.recorded.push((self.world.step(), hash));
        if self.recorded.len() > 2 * self.rewind.capacity() {
            self.recorded.drain(..self.rewind.capacity());
        }
    }

    /// The goods, all at once from one template: a grid over the floor. Public for a host that takes
    /// control before the timeline reaches them (`examples/ecs-agent`).
    pub fn spawn_goods(&mut self) {
        let columns = 125;
        let rows = GOODS / columns;
        self.world
            .spawn_template_with("Goods", GOODS, |i, row| {
                let (c, r) = (i % columns, i / columns);
                row.set(Pos {
                    x: (c as f32 + 0.5) / columns as f32 * 2.0 * HALF.0 - HALF.0,
                    y: (r as f32 + 0.5) / rows as f32 * 2.0 * HALF.1 - HALF.1,
                });
                row.set(Goods {
                    kind: (mix(i as u64) % 3) as u8,
                });
            })
            .expect("the goods' template is loaded");
    }

    /// Shows the snapshot at `index`, keeping the ring whole.
    fn scrub_to(&mut self, index: usize) {
        let index = index.min(self.rewind.len().saturating_sub(1));
        let mut world = fresh_world();
        self.rewind
            .view(index, &mut world)
            .expect("a snapshot in the ring restores");
        self.shown = Some((world, index));
        self.refresh();
    }

    /// Moves the scrub head by `by` snapshots, from the newest if nothing's scrubbed yet.
    pub fn scrub(&mut self, by: i64) {
        let newest = self.rewind.len().saturating_sub(1);
        let from = self.head().unwrap_or(newest) as i64;
        let to = (from + by).clamp(0, newest as i64) as usize;
        self.scrub_to(to);
    }

    /// Plays on from the snapshot the head shows, dropping the ones after it.
    pub fn resume_here(&mut self) {
        let Some(index) = self.head() else {
            return;
        };
        let dropped = self.rewind.len() - index - 1;
        let mut world = fresh_world();
        self.rewind
            .resume(index, &mut world)
            .expect("a snapshot in the ring restores");
        load_templates(&mut world);
        let mut phases = phases();
        phases
            .build(&mut world)
            .expect("the market's systems build");
        let from_step = world.step();
        self.world = world;
        self.phases = phases;
        self.shown = None;
        self.refresh();
        self.next_id = self.walkers.iter().map(|w| w.id + 1).max().unwrap_or(0);
        self.resumed = Some(Resumed {
            from_step,
            dropped,
            original_end: self.recorded_hash(from_step + RESUMED_STEPS),
        });
    }

    /// A burst of villagers from their template.
    pub fn spawn_burst(&mut self) {
        let first = self.next_id;
        self.world
            .spawn_template_with("Villager", BURST, |i, row| {
                let id = first + i as u32;
                row.set(WalkerId(id));
                row.set(start_at(id));
            })
            .expect("the villagers' template is loaded");
        self.next_id += BURST as u32;
        self.refresh();
    }

    /// Saves the live world, keeping the bytes for [`Market::load_saved`].
    pub fn save(&mut self) -> usize {
        let bytes = self
            .world
            .save()
            .expect("every pending signal is reflected");
        let len = bytes.len();
        self.saved = Some(bytes);
        len
    }

    /// Loads what [`Market::save`] kept into a fresh world and plays on from it. The ring starts again,
    /// since its snapshots belong to the world before.
    pub fn load_saved(&mut self) {
        let Some(bytes) = &self.saved else {
            return;
        };
        let mut world = fresh_world();
        world.load(bytes).expect("the market's own save loads");
        load_templates(&mut world);
        let mut phases = phases();
        phases
            .build(&mut world)
            .expect("the market's systems build");
        self.world = world;
        self.phases = phases;
        self.shown = None;
        self.rewind = Rewind::new(RewindConfig::default(), STEP_HZ);
        self.rewind.record(&self.world);
        self.refresh();
    }

    /// Saves and loads the live world, migrates a version-1 save and runs the lint.
    fn check_saves(&mut self) {
        let hash_before = self.hash();
        let began = self.clock.now_ns();
        let bytes = self
            .world
            .save()
            .expect("every pending signal is reflected");
        let saved = self.clock.now_ns();
        let mut loaded = fresh_world();
        loaded.load(&bytes).expect("the market's own save loads");
        let done = self.clock.now_ns();
        let (walkers, goods) = read(&mut loaded);
        let hash_after = {
            let shown = self.shown.replace((loaded, 0));
            let (kept_walkers, kept_goods) = (
                std::mem::replace(&mut self.walkers, walkers),
                std::mem::replace(&mut self.goods, goods),
            );
            let hash = self.hash();
            self.shown = shown;
            self.walkers = kept_walkers;
            self.goods = kept_goods;
            hash
        };
        self.checked = Some(Checked {
            bytes: bytes.len(),
            save_ms: (saved - began) as f64 / 1e6,
            load_ms: (done - saved) as f64 / 1e6,
            hash_before,
            hash_after,
            migrated: migrate_v1(),
            lint: self.world.reflection_lint().to_text(),
        });
    }

    /// Runs the timeline one tick, unless the keys drive it.
    pub fn advance(&mut self) {
        if self.manual {
            if self.shown.is_none() {
                self.live_step();
            }
            self.tick += 1;
            return;
        }
        let t = self.tick;
        if t >= END_TICK {
            self.live_step();
        } else if t < LIVE_END {
            if t == GOODS_TICK {
                self.spawn_goods();
            }
            self.live_step();
        } else if t < BACK_TICK {
            let step = (SCRUB_BACK as u64 / SCRUB_TICKS) as i64;
            self.scrub(-step);
        } else if t < FORWARD_TICK {
            let step = (SCRUB_BACK as u64 / SCRUB_TICKS) as i64;
            self.scrub(step);
        } else if t == FORWARD_TICK {
            let newest = self.rewind.len() - 1;
            self.diff = Some(
                self.rewind
                    .diff(newest - SCRUB_BACK, newest, &self.world)
                    .expect("both snapshots are in the ring"),
            );
        } else if t < RESUME_TICK {
        } else if t == RESUME_TICK {
            let newest = self.rewind.len() - 1;
            self.scrub_to(newest - SCRUB_BACK);
            self.resume_here();
            self.world
                .resource_mut::<Festival>()
                .expect("the festival flag is saved")
                .on = true;
        } else if t < RESUMED_END {
            self.live_step();
        } else if t == SAVE_TICK {
            self.check_saves();
        }
        self.tick += 1;
    }

    /// Hands the market to the keys: scrubbing, resuming, spawning, saving and loading.
    pub fn take_control(&mut self) {
        self.manual = true;
    }

    /// The live world and its phases, both to change, for a host that swaps the market's systems for a
    /// library's (`examples/ecs-hotreload`).
    pub fn world_and_phases_mut(&mut self) -> (&mut World, &mut Phases) {
        (&mut self.world, &mut self.phases)
    }

    /// Plays on from a restored world in place of the live one, as a warm restart does: the systems are
    /// built afresh for it, and the rewind ring starts again, since its snapshots belong to the world
    /// before.
    pub fn restart_into(&mut self, mut world: World) {
        load_templates(&mut world);
        let mut phases = phases();
        phases
            .build(&mut world)
            .expect("the market's systems build");
        self.world = world;
        self.phases = phases;
        self.shown = None;
        self.rewind = Rewind::new(RewindConfig::default(), STEP_HZ);
        self.rewind.record(&self.world);
        self.refresh();
    }

    /// The live world and its phases together, for a host that serves an agent between steps
    /// (`examples/ecs-agent`; `DECISIONS.md`, "ECS Phase 4 gate, task suite and showcase").
    pub fn world_and_phases(&mut self) -> (&mut World, &Phases) {
        (&mut self.world, &self.phases)
    }

    /// Reads the shown walkers and goods out of the world again, after something outside the
    /// timeline, such as an agent's edit, changed it.
    pub fn refresh_view(&mut self) {
        self.refresh();
    }

    /// The JSON of the walker the live panel shows, as `entity_json` writes it.
    pub fn walker_json(&self) -> Option<&str> {
        self.walker_json.as_deref()
    }
}

/// The JSON of the walker the live panel shows, read out of a world.
fn walker_json(world: &mut World) -> Option<String> {
    let mut state = QueryState::<(Entity, &'static WalkerId)>::new(world);
    let mut found = None;
    state.for_each(world, |(entity, id)| {
        if id.0 == SHOWN_WALKER {
            found = Some(entity);
        }
    });
    world.entity_json(found?)
}

/// The walkers by id, and the goods in storage order, read out of a world.
fn read(world: &mut World) -> (Vec<Shown>, Vec<Good>) {
    let mut walkers = Vec::new();
    let mut state = QueryState::<(
        &'static WalkerId,
        &'static Pos,
        &'static Role,
        &'static Purse,
    )>::new(world);
    state.for_each(world, |(id, pos, role, purse)| {
        walkers.push(Shown {
            id: id.0,
            at: (pos.x, pos.y),
            role: *role,
            coins: purse.coins,
        });
    });
    walkers.sort_by_key(|w| w.id);
    let mut goods = Vec::new();
    let mut state = QueryState::<(&'static Pos, &'static Goods)>::new(world);
    state.for_each(world, |(pos, g)| {
        goods.push(Good {
            at: (pos.x, pos.y),
            kind: g.kind,
        });
    });
    (walkers, goods)
}

/// Writes a version-1 save of one purse, loads it where `Purse` is at version 2, and says what came
/// out.
pub fn migrate_v1() -> String {
    let mut old = World::new();
    old.register::<PurseV1>().unwrap();
    old.spawn((PurseV1 { coins: 7 },));
    let bytes = old.save().expect("a purse saves");
    let mut world = fresh_world();
    world.load(&bytes).expect("a version-1 save migrates");
    let mut state = QueryState::<Entity>::new(&mut world);
    let mut entity = None;
    state.for_each(&mut world, |e| entity = Some(e));
    let json = entity
        .and_then(|e| world.entity_json(e))
        .unwrap_or_default();
    format!("version 1 saved {{\"coins\":7}}; loaded at version 2: {json}")
}
