//! The stand-in village (`DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9, the realistic scenes"): every
//! entity a villager with a Living Minds-shaped mind, at the spec's shares. 5% Near at 10 Hz, 20% Mid at
//! 1 Hz and 75% Far once a minute (the Living Minds spec's tier table), the spec's nine systems by name,
//! a hot part of 640 B in chunks and a sparse cold part, up to 32 `Trusts` pairs each.
//!
//! - **think** is model-sized: a shared two-layer network from the 160-float hot state through 2,422
//!   hidden units and back, about 775K multiply-adds, the spec's 1.55 MFLOP a mind tick.
//! - **Far minds sleep.** Rates are whole Hz, so once a minute is an impulse signal 60 s later that wakes
//!   a Far mind to think once and sleep again. Gossip from a trusting Near or Mid villager wakes one
//!   early.
//! - **tier** ranks every villager by distance to a moving camera once a second, sleepers included, and
//!   moves bands with commands.
//! - **[`Work`] off** keeps every system's visits and commands but skips the mind's math, so the same
//!   scene measures the ECS's own share.

use crate::Rng;
use engine_ecs::bundle::ConstShared;
use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::lod::{Band, Rates};
use engine_ecs::observer::Trigger;
use engine_ecs::query::Query;
use engine_ecs::relation::{Pairs, Relation};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::signal::{Asleep, Signal};
use engine_ecs::world::{World, WorldConfig};

// The deterministic-math lint bans f32 sin, cos and hypot (clippy.toml): these go through
// engine_core::math in f64, the same on every target.
fn sin(x: f32) -> f32 {
    engine_core::math::sin(f64::from(x)) as f32
}

fn cos(x: f32) -> f32 {
    engine_core::math::cos(f64::from(x)) as f32
}

fn hypot(x: f32, y: f32) -> f32 {
    let (x, y) = (f64::from(x), f64::from(y));
    engine_core::math::sqrt(x * x + y * y) as f32
}

/// Steps a second; band rates must divide it.
pub const STEP_HZ: u32 = 60;
/// The hot state: 160 floats, 640 B (the spec's hot part).
pub const HOT: usize = 160;
/// The hidden layer that makes a mind tick 1.55 MFLOP: 2 x 160 x 2,422 = 775,040 multiply-adds.
pub const HIDDEN: usize = 2_422;
/// Near and Mid shares of the village, from the spec's 50 and 200 of 1,000.
pub const NEAR_SHARE: f64 = 0.05;
pub const MID_SHARE: f64 = 0.20;
/// The most `Trusts` pairs a villager has: the spec's 32 relationship slots.
pub const MOST_TRUSTS: u64 = 32;
/// A Far mind's think interval, s.
pub const FAR_SECONDS: f64 = 60.0;
/// One trusting Near or Mid tick in this many gossips to a trusted villager.
pub const GOSSIP_EVERY: u64 = 200;
/// One Near tick in this many queues a speech request.
pub const SPEAK_EVERY: u64 = 100;

/// The mind's hot part, in chunks.
#[derive(Clone, Copy, Debug)]
pub struct MindHot {
    pub state: [f32; HOT],
}
impl Component for MindHot {}

/// The mind's cold part, sparse: place feelings, reservoir weights and episodes (the spec's cold
/// fields), about 2.8 KB, so a whole mind is near the spec's 3.8 KB.
#[derive(Clone, Copy, Debug)]
pub struct MindCold {
    pub place_feelings: [f32; 64],
    pub reservoir: [f32; 512],
    pub episodes: [u32; 128],
}
impl Component for MindCold {
    const STORAGE: Storage = Storage::Sparse;
}

/// Where a villager is.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}
impl Component for Spot {}

#[derive(Clone, Copy, Debug)]
pub struct Percepts {
    pub seen: [u32; 8],
}
impl Component for Percepts {}

#[derive(Clone, Copy, Debug)]
pub struct Intent {
    pub action: u8,
}
impl Component for Intent {}

#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub steps: [u8; 8],
    pub at: u8,
}
impl Component for Plan {}

/// The scene's own record of a villager's tier, 0 Near, 1 Mid, 2 Far, and which impulse chain is
/// current, so an impulse from before a promotion is ignored.
#[derive(Clone, Copy, Debug)]
pub struct Tier {
    pub tier: u8,
    pub generation: u32,
}
impl Component for Tier {}

/// Who a villager trusts.
pub struct Trusts;
impl Relation for Trusts {
    type Data = ();
}

/// A Far mind's once-a-minute wake, for one impulse chain.
pub struct Impulse(pub u32);
/// A trusted villager's news.
pub struct Gossip(pub f32);
/// A promotion out of Far, which wakes the sleeper.
pub struct Promote;

/// The mind network's shared weights.
pub struct Weights {
    pub w1: Vec<f32>,
    pub w2: Vec<f32>,
}

/// Whether systems do the mind's math; off measures the ECS's own share.
#[derive(Clone, Copy, Debug)]
pub struct Work(pub bool);

/// The camera the tiers follow, moving round the village.
#[derive(Clone, Copy, Debug, Default)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub step: u64,
}

/// What the village did, for the overlay and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VillageStats {
    pub mind_ticks: u64,
    pub far_ticks: u64,
    pub gossip: u64,
    pub speech: u64,
    pub tier_moves: u64,
}

/// Near and Mid at their spec rates; Far none (impulses do Far).
fn rates() -> Rates {
    Rates::hz(10, 1, 0)
}

fn band_of(tier: u8) -> Band {
    [Band::High, Band::Medium, Band::Low][usize::from(tier.min(2))]
}

/// One mind tick: hidden = relu(W1 state), out = W2 hidden, state eases toward out.
pub fn mind_core(weights: &Weights, state: &mut [f32; HOT]) {
    let mut hidden = vec![0.0f32; HIDDEN];
    for (h, row) in hidden.iter_mut().zip(weights.w1.as_chunks::<HOT>().0) {
        let sum: f32 = row.iter().zip(state.iter()).map(|(w, s)| w * s).sum();
        *h = sum.max(0.0);
    }
    for (i, row) in weights.w2.as_chunks::<HIDDEN>().0.iter().enumerate() {
        let out: f32 = row.iter().zip(&hidden).map(|(w, h)| w * h).sum();
        state[i] = state[i] * 0.9 + out.clamp(-1.0, 1.0) * 0.1;
    }
}

fn weights(seed: u64) -> Weights {
    let mut rng = Rng::new(seed);
    let scale_1 = 1.0 / (HOT as f32).sqrt();
    let scale_2 = 1.0 / (HIDDEN as f32).sqrt();
    Weights {
        w1: (0..HOT * HIDDEN).map(|_| rng.signed() * scale_1).collect(),
        w2: (0..HIDDEN * HOT).map(|_| rng.signed() * scale_2).collect(),
    }
}

fn perceive(mut rows: Query<(&Spot, &mut Percepts)>) {
    rows.for_each(|(spot, percepts)| {
        let cell = ((spot.x / 8.0) as i32 as u32).wrapping_mul(73_856_093)
            ^ ((spot.y / 8.0) as i32 as u32).wrapping_mul(19_349_663);
        for (k, seen) in percepts.seen.iter_mut().enumerate() {
            *seen = cell.wrapping_add(k as u32);
        }
    });
}

/// Once a second: rank every villager, sleepers included, by distance to the camera; the nearest 5% are
/// Near and the next 20% Mid. Naming `Asleep` in the query is what reaches sleepers.
fn tier(
    mut rows: Query<(Entity, &Spot, &mut Tier, Option<&Asleep>)>,
    mut camera: ResMut<Camera>,
    mut stats: ResMut<VillageStats>,
    mut commands: Commands,
) {
    camera.step += 1;
    let turn = camera.step as f32 / (STEP_HZ as f32 * 30.0) * std::f32::consts::TAU;
    let reach = hypot(camera.x, camera.y).max(1.0);
    (camera.x, camera.y) = (cos(turn) * reach, sin(turn) * reach);
    if camera.step % u64::from(STEP_HZ) != 1 {
        return;
    }
    let (cx, cy) = (camera.x, camera.y);
    let mut found: Vec<(f32, Entity)> = Vec::new();
    rows.for_each(|(entity, spot, _, _)| {
        found.push((hypot(spot.x - cx, spot.y - cy), entity));
    });
    let n = found.len();
    if n == 0 {
        return;
    }
    let near = ((n as f64 * NEAR_SHARE) as usize).min(n);
    let mid = ((n as f64 * (NEAR_SHARE + MID_SHARE)) as usize).min(n);
    let by_distance = |a: &(f32, Entity), b: &(f32, Entity)| a.0.total_cmp(&b.0);
    let near_limit = if near > 0 {
        *found.select_nth_unstable_by(near - 1, by_distance).1
    } else {
        (f32::NEG_INFINITY, Entity::DANGLING)
    };
    let mid_limit = if mid > 0 {
        *found.select_nth_unstable_by(mid - 1, by_distance).1
    } else {
        (f32::NEG_INFINITY, Entity::DANGLING)
    };
    rows.for_each(|(entity, spot, tier, _)| {
        let d = hypot(spot.x - cx, spot.y - cy);
        let wanted = if d <= near_limit.0 {
            0
        } else if d <= mid_limit.0 {
            1
        } else {
            2
        };
        if wanted == tier.tier {
            return;
        }
        stats.tier_moves += 1;
        let was_far = tier.tier == 2;
        tier.tier = wanted;
        tier.generation = tier.generation.wrapping_add(1);
        commands.insert(entity, ConstShared::new(band_of(wanted)));
        if wanted == 2 {
            commands.sleep(entity);
            commands.signal_after(entity, Impulse(tier.generation), FAR_SECONDS);
        } else if was_far {
            commands.signal(entity, Promote);
        }
    });
}

fn think(
    mut minds: Query<&mut MindHot>,
    weights: Res<Weights>,
    work: Res<Work>,
    mut stats: ResMut<VillageStats>,
) {
    let weights: &Weights = &weights;
    let on = work.0;
    let ticks = std::sync::atomic::AtomicU64::new(0);
    minds.par_for_each_chunk(|mut chunk| {
        let mut count = 0;
        for mind in chunk.iter_mut() {
            if on {
                mind_core(weights, &mut mind.state);
            }
            count += 1;
        }
        ticks.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
    });
    stats.mind_ticks += ticks.into_inner();
}

fn weather(mut colds: Query<&mut MindCold>, work: Res<Work>) {
    if !work.0 {
        colds.for_each(|_| {});
        return;
    }
    colds.for_each(|cold| {
        for r in cold.reservoir.iter_mut() {
            *r = *r * 0.995 + 0.001;
        }
    });
}

fn decide(mut rows: Query<(&MindHot, &mut Intent)>) {
    rows.for_each(|(mind, intent)| {
        let mut best = 0;
        for k in 1..8 {
            if mind.state[k] > mind.state[best] {
                best = k;
            }
        }
        intent.action = best as u8;
    });
}

fn act(mut rows: Query<(&Intent, &mut Plan, &mut Spot)>) {
    rows.for_each(|(intent, plan, spot)| {
        plan.at = (plan.at + 1) % 8;
        plan.steps[usize::from(plan.at)] = intent.action;
        let angle = f32::from(intent.action) * std::f32::consts::FRAC_PI_4;
        spot.x += cos(angle) * 0.05;
        spot.y += sin(angle) * 0.05;
    });
}

fn socialize(
    mut rows: Query<(Entity, &MindHot, Pairs<Trusts>)>,
    mut stats: ResMut<VillageStats>,
    mut commands: Commands,
) {
    let mut sent = 0;
    rows.for_each(|(entity, mind, pairs)| {
        let roll = u64::from(entity.index()).wrapping_mul(0x9E37_79B9) ^ stats.mind_ticks;
        if roll.is_multiple_of(GOSSIP_EVERY)
            && let Some((friend, ())) = pairs.iter().next()
        {
            commands.signal(*friend, Gossip(mind.state[0]));
            sent += 1;
        }
    });
    stats.gossip += sent;
}

fn speak(mut rows: Query<(Entity, &Intent)>, mut stats: ResMut<VillageStats>) {
    let mut queued = 0;
    rows.for_each(|(entity, intent)| {
        if (u64::from(entity.index()) + u64::from(intent.action) + stats.mind_ticks)
            .is_multiple_of(SPEAK_EVERY)
        {
            queued += 1;
        }
    });
    stats.speech += queued;
}

fn settle(mut rows: Query<(&mut MindHot, &mut MindCold)>, work: Res<Work>) {
    let on = work.0;
    rows.for_each(|(mind, cold)| {
        if on {
            for s in mind.state[HOT - 16..].iter_mut() {
                *s *= 0.98;
            }
        }
        cold.episodes.rotate_left(1);
    });
}

/// A Far mind's once-a-minute think: once, then asleep again with the next impulse sent.
fn impulse(
    trigger: Trigger<Signal<Impulse>>,
    mut minds: Query<(&mut MindHot, &Tier)>,
    weights: Res<Weights>,
    work: Res<Work>,
    mut stats: ResMut<VillageStats>,
    mut commands: Commands,
) {
    let Some(entity) = trigger.entity() else {
        return;
    };
    let Some((mind, tier)) = minds.get_mut(entity) else {
        return;
    };
    if tier.tier != 2 || tier.generation != trigger.event().payload.0 {
        return;
    }
    if work.0 {
        mind_core(&weights, &mut mind.state);
    }
    stats.far_ticks += 1;
    let generation = tier.generation;
    commands.sleep(entity);
    commands.signal_after(entity, Impulse(generation), FAR_SECONDS);
}

/// Gossip blends into the hearer's mood; a Far hearer goes back to sleep after.
fn gossip(
    trigger: Trigger<Signal<Gossip>>,
    mut minds: Query<(&mut MindHot, &Tier)>,
    mut commands: Commands,
) {
    let Some(entity) = trigger.entity() else {
        return;
    };
    if let Some((mind, tier)) = minds.get_mut(entity) {
        mind.state[1] = mind.state[1] * 0.8 + trigger.event().payload.0 * 0.2;
        if tier.tier == 2 {
            commands.sleep(entity);
        }
    }
}

/// The village at `size` villagers, its systems built.
pub fn build(size: u64, work: bool) -> (World, Phases) {
    let mut world = World::with_config(WorldConfig {
        step_hz: STEP_HZ,
        ..WorldConfig::default()
    })
    .expect("the village's world");
    world.insert_resource(weights(0x7EA5));
    world.insert_resource(Work(work));
    let radius = (size as f32).sqrt() * 2.0;
    world.insert_resource(Camera {
        x: radius * 0.5,
        y: 0.0,
        step: 0,
    });
    world.insert_resource(VillageStats::default());
    world.observe(impulse);
    world.observe(gossip);

    let mut rng = Rng::new(size);
    let villagers = world.spawn_batch((0..size).map(|_| {
        let angle = rng.unit() * std::f32::consts::TAU;
        let reach = rng.unit().sqrt() * radius;
        let mut state = [0.0f32; HOT];
        for s in &mut state {
            *s = rng.signed() * 0.5;
        }
        (
            MindHot { state },
            Spot {
                x: cos(angle) * reach,
                y: sin(angle) * reach,
            },
            Percepts { seen: [0; 8] },
            Intent { action: 0 },
            Plan {
                steps: [0; 8],
                at: 0,
            },
            Tier {
                tier: 2,
                generation: 0,
            },
            ConstShared::new(Band::Low),
        )
    }));
    for &v in &villagers {
        world.insert(
            v,
            MindCold {
                place_feelings: [0.0; 64],
                reservoir: [0.0; 512],
                episodes: [0; 128],
            },
        );
    }
    for &v in &villagers {
        for _ in 0..rng.below(MOST_TRUSTS + 1) {
            let friend = villagers[rng.below(size) as usize];
            if friend != v {
                world.relate::<Trusts>(v, friend, ());
            }
        }
    }
    // Everyone starts Far and asleep, each impulse chain spread over the first minute; the first tier
    // pass then promotes the nearest quarter.
    for &v in &villagers {
        world.sleep(v);
        let first = 1.0 + f64::from(rng.unit()) * (FAR_SECONDS - 1.0);
        world.signal_after(v, Impulse(0), first);
    }

    let mut phases = Phases::new();
    phases.add(Phase::Input, perceive.tick_rates(rates()));
    phases.add(Phase::PrePhysics, tier);
    phases.add(Phase::Physics, think.tick_rates(rates()));
    phases.add(Phase::Physics, weather.tick_rates(rates()));
    // In the spec's order, which also settles who touches Intent, MindHot and the stats first.
    phases.add(Phase::PostPhysics, decide.tick_rates(rates()));
    phases.add(Phase::PostPhysics, act.tick_rates(rates()).after("decide"));
    phases.add(
        Phase::PostPhysics,
        socialize.tick_rates(rates()).after("act"),
    );
    phases.add(
        Phase::PostPhysics,
        speak.tick_rates(Rates::hz(10, 0, 0)).after("socialize"),
    );
    phases.add(
        Phase::PostPhysics,
        settle.tick_rates(rates()).after("speak"),
    );
    phases
        .build(&mut world)
        .expect("the village's systems build");
    (world, phases)
}

/// How many villagers are asleep now: `With<Asleep>` reaches only sleepers.
pub fn asleep_count(world: &mut World) -> u64 {
    let mut query =
        engine_ecs::query::QueryState::<&Tier, engine_ecs::query::With<Asleep>>::new(world);
    let mut count = 0;
    query.for_each(world, |_| count += 1);
    count
}

/// Each tier's head count, Near, Mid and Far.
pub fn tier_counts(world: &mut World) -> [u64; 3] {
    let mut counts = [0u64; 3];
    let mut query = engine_ecs::query::QueryState::<(&Tier, Option<&Asleep>)>::new(world);
    query.for_each(world, |(tier, _)| {
        counts[usize::from(tier.tier.min(2))] += 1
    });
    counts
}
