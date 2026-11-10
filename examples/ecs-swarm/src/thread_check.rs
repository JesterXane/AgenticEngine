//! A check that runs in every build, native and web: a busy schedule on a world's threads, reporting its
//! hash and whether work really reached another thread (`cargo xtask web-ecs`). It takes no locks and
//! no clock, since a browser's main thread can't block and `std::time::Instant` isn't there on Wasm.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::bundle::ConstShared;
use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::lod::{Band, Rates};
use engine_ecs::query::{Query, QueryState};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res};
use engine_ecs::world::World;
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

macro_rules! hashed_value {
    ($name:ident, $inner:ty) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        struct $name($inner);
        impl StateHash for $name {
            fn hash_state(&self, hasher: &mut StateHasher) {
                self.0.hash_state(hasher);
            }
        }
    };
}

hashed_value!(Position, f64);
impl Component for Position {}
hashed_value!(Velocity, f64);
impl Component for Velocity {}
hashed_value!(Health, u32);
impl Component for Health {}
hashed_value!(Burning, u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

/// How many entities the check starts with.
const ROWS: u32 = 20_000;
/// How many steps it runs.
const STEPS: u32 = 30;
/// How long the whole check waits for another thread, in spins. It's only long enough to fail rather
/// than hang: a few seconds.
const SPIN_LIMIT: u64 = 2_000_000_000;

/// What the check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadCheck {
    /// The world's hash at the end, which every thread count has to agree on.
    pub hash: u64,
    /// How many threads ran a chunk.
    pub ran_on: u32,
}

static NEXT_THREAD: AtomicU32 = AtomicU32::new(0);

std::thread_local! {
    static THREAD: Cell<u32> = const { Cell::new(u32::MAX) };
}

/// A number for this thread, from a counter, since a thread's id has no number to read.
fn this_thread() -> u32 {
    THREAD.with(|thread| {
        if thread.get() == u32::MAX {
            thread.set(NEXT_THREAD.fetch_add(1, Ordering::Relaxed));
        }
        thread.get()
    })
}

/// Waits for a chunk on another thread and counts who ran them. It's skipped on one thread, which has
/// nothing to wait for.
#[derive(Default)]
struct Seen {
    threads: AtomicU64,
    /// Spins so far, across every chunk, so a check with no other thread still ends.
    spins: AtomicU64,
}

impl Seen {
    fn note(&self) {
        self.threads
            .fetch_or(1 << (this_thread() % 64), Ordering::SeqCst);
    }

    fn count(&self) -> u32 {
        self.threads.load(Ordering::SeqCst).count_ones()
    }
}

fn spread(mut rows: Query<&Position>, seen: Res<Seen>, threads: Res<WorldThreads>) {
    rows.par_for_each_chunk(|_| {
        seen.note();
        if threads.0 < 2 {
            return;
        }
        while seen.count() < 2 && seen.spins.fetch_add(1, Ordering::Relaxed) < SPIN_LIMIT {
            std::hint::spin_loop();
        }
    });
}

/// The world's thread count, as a resource for a system to read.
struct WorldThreads(u32);

fn mover(mut rows: Query<(&mut Position, &Velocity)>) {
    rows.par_for_each_chunk(|mut chunk| {
        for (position, velocity) in chunk.iter_mut() {
            position.0 += velocity.0;
        }
    });
}

fn rated(mut rows: Query<&mut Velocity>) {
    rows.par_for_each_chunk(|mut chunk| {
        let elapsed = f64::from(chunk.elapsed_steps());
        for velocity in chunk.iter_mut() {
            velocity.0 += elapsed / 1024.0;
        }
    });
}

fn hurt(mut rows: Query<(Entity, &mut Health)>, mut commands: Commands) {
    rows.par_for_each_chunk_with(&mut commands, |mut chunk, buffer| {
        for (entity, health) in chunk.iter_mut() {
            health.0 = health.0.saturating_sub(1);
            if health.0 == 0 {
                buffer.despawn(entity);
            } else if health.0.is_multiple_of(13) {
                buffer.insert(entity, Burning(health.0));
            }
        }
    });
}

fn burn(mut rows: Query<&mut Burning>) {
    rows.par_for_each_chunk(|mut chunk| {
        for burning in chunk.iter_mut() {
            burning.0 += 1;
        }
    });
}

/// Fills a world for the check and opts everything into its hash.
pub fn fill(world: &mut World) {
    world.register_hashed::<Position>();
    world.register_hashed::<Velocity>();
    world.register_hashed::<Health>();
    world.register_hashed::<Burning>();
    world.register_hashed_const_shared::<Band>();
    for i in 0..ROWS {
        let band = [Band::High, Band::Medium, Band::Low][i as usize % 3];
        world.spawn((
            Position(f64::from(i)),
            Velocity(f64::from(i % 7) / 8.0),
            Health(i % 97 + 3),
            ConstShared::new(band),
        ));
    }
}

/// Runs the check on a filled world.
pub fn run(world: &mut World) -> ThreadCheck {
    world.insert_resource(Seen::default());
    world.insert_resource(WorldThreads(world.threads()));
    let mut phases = Phases::new();
    phases.add(Phase::Input, spread);
    phases.add(Phase::Physics, mover.in_set("motion"));
    phases.add(
        Phase::Physics,
        rated.tick_rates(Rates::hz(60, 30, 10)).before("motion"),
    );
    phases.add(Phase::PostPhysics, hurt);
    phases.add(Phase::PostPhysics, burn);
    phases.build(world).expect("the check's schedule is valid");
    for _ in 0..STEPS {
        phases.run_step(world);
    }
    let ran_on = world.resource::<Seen>().map_or(0, Seen::count);
    let mut rows = 0u32;
    QueryState::<&Position>::new(world).for_each(world, |_| rows += 1);
    assert!(rows > 0, "the check despawned every row");
    ThreadCheck {
        hash: world.state_hash(),
        ran_on,
    }
}

/// Panics in a chunk visit on any thread but this one, and waits for that to happen. On the web, where
/// panics abort, this only ends if the pool stops waiting for the worker it killed.
pub fn panic_on_a_worker(world: &mut World) {
    let caller = this_thread();
    QueryState::<&Position>::new(world).par_for_each_chunk(world, |_| {
        assert!(
            this_thread() == caller,
            "this chunk went to a worker, as it should"
        );
        let mut spins = 0u64;
        while spins < SPIN_LIMIT {
            spins += 1;
            std::hint::spin_loop();
        }
    });
}
