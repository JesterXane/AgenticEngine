//! The particle-heavy action scene (`DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9, the realistic
//! scenes"): `size` particles from 64 emitters under gravity with a floor bounce, each living about 20
//! frames, in two forms reported as two lines:
//!
//! - **churn:** a dead particle is despawned and a new one spawned, through command buffers;
//! - **pooled:** a dead particle is switched off with its enable bit and a waiting one switched back on,
//!   so nothing is spawned after the start.
//!
//! [`Work`] off keeps the visits and the churn but skips the motion's math.

use crate::Rng;
use engine_ecs::commands::Commands;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Phase, Phases, Res, ResMut};
use engine_ecs::world::{World, WorldConfig};

// The deterministic-math lint bans f32 sin, cos and hypot (clippy.toml): these go through
// engine_core::math in f64, the same on every target.
fn sin(x: f32) -> f32 {
    engine_core::math::sin(f64::from(x)) as f32
}

fn cos(x: f32) -> f32 {
    engine_core::math::cos(f64::from(x)) as f32
}

pub const STEP_HZ: u32 = 60;
pub const EMITTERS: u32 = 64;
/// A particle's mean life in frames: about 5% die each frame.
pub const LIFE: u16 = 20;
const GRAVITY: f32 = -0.02;
const FLOOR: f32 = 0.0;

/// Which form of the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Churn,
    Pooled,
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: [f32; 2],
    pub vel: [f32; 2],
    pub age: u16,
    pub life: u16,
    pub emitter: u32,
}
impl Component for Particle {
    /// The pooled form switches dead particles off and back on.
    const ENABLEABLE: bool = true;
}

/// Whether the motion's math runs; off measures the ECS's own share.
#[derive(Clone, Copy, Debug)]
pub struct Work(pub bool);

/// Who died this frame, and the pooled form's waiting particles.
#[derive(Debug, Default)]
pub struct Graveyard {
    pub dead: Vec<Entity>,
    pub waiting: std::collections::VecDeque<Entity>,
    pub rng: u64,
    pub respawned: u64,
}

fn emitter_at(emitter: u32) -> [f32; 2] {
    let angle = emitter as f32 / EMITTERS as f32 * std::f32::consts::TAU;
    [cos(angle) * 400.0, 200.0 + sin(angle) * 100.0]
}

/// A fresh particle from an emitter.
pub fn launch(rng: &mut Rng, emitter: u32) -> Particle {
    Particle {
        pos: emitter_at(emitter),
        vel: [rng.signed() * 2.0, rng.unit() * 3.0],
        age: 0,
        life: LIFE / 2 + rng.below(u64::from(LIFE)) as u16,
        emitter,
    }
}

fn integrate(
    mut rows: Query<(Entity, &mut Particle)>,
    work: Res<Work>,
    mut yard: ResMut<Graveyard>,
) {
    let on = work.0;
    let mut dead = std::mem::take(&mut yard.dead);
    dead.clear();
    rows.for_each(|(entity, p)| {
        if on {
            p.vel[1] += GRAVITY;
            p.pos[0] += p.vel[0];
            p.pos[1] += p.vel[1];
            if p.pos[1] < FLOOR {
                p.pos[1] = FLOOR;
                p.vel[1] = -p.vel[1] * 0.6;
            }
        }
        p.age += 1;
        if p.age >= p.life {
            dead.push(entity);
        }
    });
    yard.dead = dead;
}

/// Churn: each dead particle despawned, and as many new ones spawned.
fn respawn_churn(mut yard: ResMut<Graveyard>, mut commands: Commands) {
    let mut rng = Rng::new(yard.rng);
    for (k, entity) in yard.dead.iter().enumerate() {
        commands.despawn(*entity);
        commands.spawn((launch(&mut rng, k as u32 % EMITTERS),));
    }
    yard.respawned += yard.dead.len() as u64;
    yard.rng = rng.next_u64();
}

/// Pooled: the dead switched off and queued; as many waiting ones relaunched and switched on.
fn respawn_pooled(world: &mut World) {
    let mut yard = world.remove_resource::<Graveyard>().expect("the graveyard");
    let mut rng = Rng::new(yard.rng);
    let dead = std::mem::take(&mut yard.dead);
    for &entity in &dead {
        world.set_enabled::<Particle>(entity, false);
        yard.waiting.push_back(entity);
    }
    for k in 0..dead.len() {
        let Some(entity) = yard.waiting.pop_front() else {
            break;
        };
        if let Some(p) = world.get_mut::<Particle>(entity) {
            *p = launch(&mut rng, k as u32 % EMITTERS);
        }
        world.set_enabled::<Particle>(entity, true);
        yard.respawned += 1;
    }
    yard.dead = dead;
    yard.rng = rng.next_u64();
    world.insert_resource(yard);
}

/// The scene at `size` particles, in `form`, its systems built.
pub fn build(size: u64, form: Form, work: bool) -> (World, Phases) {
    let mut world = World::with_config(WorldConfig {
        step_hz: STEP_HZ,
        ..WorldConfig::default()
    })
    .expect("the particles' world");
    world.insert_resource(Work(work));
    let mut rng = Rng::new(size ^ 0x5EED);
    world.spawn_batch((0..size).map(|k| {
        let mut p = launch(&mut rng, k as u32 % EMITTERS);
        // Start at every age, so deaths spread evenly over frames from the first.
        p.age = (k % u64::from(p.life)) as u16;
        (p,)
    }));
    let mut yard = Graveyard {
        rng: rng.next_u64(),
        ..Graveyard::default()
    };
    if form == Form::Pooled {
        // A small reserve waiting off, so a frame with more deaths than usual still relaunches as many.
        let reserve = (size / 20).max(1);
        let spare =
            world.spawn_batch((0..reserve).map(|k| (launch(&mut rng, k as u32 % EMITTERS),)));
        for &entity in &spare {
            world.set_enabled::<Particle>(entity, false);
        }
        yard.waiting.extend(spare);
    }
    world.insert_resource(yard);
    let mut phases = Phases::new();
    phases.add(Phase::Physics, integrate);
    match form {
        Form::Churn => phases.add(Phase::PostPhysics, respawn_churn),
        Form::Pooled => {
            phases.add_exclusive(Phase::PostPhysics, "respawn_pooled", respawn_pooled);
        }
    }
    phases
        .build(&mut world)
        .expect("the particles' systems build");
    (world, phases)
}

/// Particles switched on now.
pub fn live(world: &mut World) -> u64 {
    let mut query = engine_ecs::query::QueryState::<&Particle>::new(world);
    let mut count = 0;
    query.for_each(world, |_| count += 1);
    count
}
