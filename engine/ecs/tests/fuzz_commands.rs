//! Seeded command sequences checked against a plain model (`DECISIONS.md`, "ECS safety tools"). Each
//! run is a PCG32 seed, printed in any failure, so it replays exactly. Miri runs fewer steps, since
//! it is far slower, but exercises the same paths.

use engine_core::rng::Pcg32;
use engine_ecs::bundle::{ConstShared, Shared};
use engine_ecs::commands::CommandBuffer;
use engine_ecs::component::{Component, SharedComponent, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::query::QueryState;
use engine_ecs::world::World;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const STEPS: u32 = if cfg!(miri) { 300 } else { 6000 };
const SEEDS: u64 = if cfg!(miri) { 3 } else { 24 };

/// Counts how many exist, to catch one dropped twice or never.
#[derive(Debug)]
struct Tracked(u32, Arc<AtomicI64>);
impl Component for Tracked {}
impl Tracked {
    fn new(value: u32, live: &Arc<AtomicI64>) -> Tracked {
        live.fetch_add(1, Ordering::Relaxed);
        Tracked(value, live.clone())
    }
}
impl Drop for Tracked {
    fn drop(&mut self) {
        self.1.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Plain(u32);
impl Component for Plain {}

/// Wider and more aligned than the others, so its column lands apart.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(align(32))]
struct Wide(u32);
impl Component for Wide {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Tag;
impl Component for Tag {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Toggle(u32);
impl Component for Toggle {
    const ENABLEABLE: bool = true;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rare(u32);
impl Component for Rare {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Kind(u32);
impl SharedComponent for Kind {}

/// What one entity should hold.
#[derive(Clone, Debug, Default, PartialEq)]
struct Model {
    tracked: Option<u32>,
    plain: Option<u32>,
    wide: Option<u32>,
    tag: bool,
    toggle: Option<(u32, bool)>,
    rare: Option<u32>,
    shared: Option<u32>,
    const_shared: Option<u32>,
}

struct Fuzz {
    rng: Pcg32,
    world: World,
    model: BTreeMap<Entity, Model>,
    live: Arc<AtomicI64>,
    seed: u64,
}

impl Fuzz {
    fn new(seed: u64) -> Fuzz {
        Fuzz {
            rng: Pcg32::new(seed, 54),
            world: World::new(),
            model: BTreeMap::new(),
            live: Arc::new(AtomicI64::new(0)),
            seed,
        }
    }

    fn below(&mut self, bound: u32) -> u32 {
        self.rng.below(bound)
    }

    fn pick(&mut self) -> Option<Entity> {
        if self.model.is_empty() {
            return None;
        }
        let at = self.below(self.model.len() as u32) as usize;
        self.model.keys().nth(at).copied()
    }

    fn spawn(&mut self) {
        let value = self.below(1000);
        let e = match self.below(5) {
            0 => {
                let e = self.world.spawn(Plain(value));
                self.model.insert(e, plain(value));
                e
            }
            1 => {
                let live = self.live.clone();
                let e = self
                    .world
                    .spawn((Plain(value), Tracked::new(value, &live), Tag));
                self.model.insert(
                    e,
                    Model {
                        tracked: Some(value),
                        tag: true,
                        ..plain(value)
                    },
                );
                e
            }
            2 => {
                let e = self.world.spawn((Toggle(value), Rare(value)));
                self.model.insert(
                    e,
                    Model {
                        toggle: Some((value, true)),
                        rare: Some(value),
                        ..Model::default()
                    },
                );
                e
            }
            3 => {
                let kind = value % 6;
                let e = self
                    .world
                    .spawn((Wide(value), ConstShared::new(Kind(kind))));
                self.model.insert(
                    e,
                    Model {
                        wide: Some(value),
                        const_shared: Some(kind),
                        ..Model::default()
                    },
                );
                e
            }
            _ => {
                let kind = value % 6;
                let e = self.world.spawn((Plain(value), Shared::new(Kind(kind))));
                self.model.insert(
                    e,
                    Model {
                        shared: Some(kind),
                        ..plain(value)
                    },
                );
                e
            }
        };
        assert!(self.world.contains(e));
    }

    /// One structural or data change, applied straight to the world and the model.
    fn direct(&mut self, e: Entity) {
        let value = self.below(1000);
        let live = self.live.clone();
        let world = &mut self.world;
        let model = self.model.get_mut(&e).unwrap();
        match self.rng.below(14) {
            0 => {
                world.insert(e, Tracked::new(value, &live));
                model.tracked = Some(value);
            }
            1 => {
                let removed = world.remove::<Tracked>(e).map(|t| t.0);
                assert_eq!(removed, model.tracked.take());
            }
            2 => {
                world.insert(e, Plain(value));
                model.plain = Some(value);
            }
            3 => {
                let removed = world.remove::<Plain>(e).map(|p| p.0);
                assert_eq!(removed, model.plain.take());
            }
            4 => {
                world.insert(e, Wide(value));
                model.wide = Some(value);
            }
            5 => {
                world.remove::<Wide>(e);
                model.wide = None;
            }
            6 => {
                world.insert(e, Tag);
                model.tag = true;
            }
            7 => {
                world.remove::<Tag>(e);
                model.tag = false;
            }
            8 => {
                world.insert(e, Toggle(value));
                let on = model.toggle.is_none_or(|(_, on)| on);
                model.toggle = Some((value, on));
            }
            9 => {
                let on = value.is_multiple_of(2);
                let had = world.set_enabled::<Toggle>(e, on);
                assert_eq!(had, model.toggle.is_some());
                if let Some(toggle) = &mut model.toggle {
                    toggle.1 = on;
                }
            }
            10 => {
                world.insert(e, Rare(value));
                model.rare = Some(value);
            }
            11 => {
                let removed = world.remove::<Rare>(e).map(|r| r.0);
                assert_eq!(removed, model.rare.take());
            }
            12 => {
                let kind = value % 6;
                world.set_shared(e, Kind(kind));
                model.shared = Some(kind);
            }
            _ => {
                let kind = value % 6;
                world.set_const_shared(e, Kind(kind));
                model.const_shared = Some(kind);
            }
        }
    }

    /// A burst of commands, some on one entity and some spawning, applied together.
    fn buffered(&mut self) {
        let mut buffer = CommandBuffer::new();
        let mut pendings = Vec::new();
        for _ in 0..self.below(12) {
            let Some(e) = self.pick() else {
                let value = self.below(1000);
                let p = buffer.spawn(Plain(value));
                pendings.push((p, plain(value)));
                continue;
            };
            let value = self.below(1000);
            let live = self.live.clone();
            let op = self.below(9);
            let model = self.model.get_mut(&e).unwrap();
            match op {
                0 => {
                    buffer.insert(e, Tracked::new(value, &live));
                    model.tracked = Some(value);
                }
                1 => {
                    buffer.remove::<Tracked>(e);
                    model.tracked = None;
                }
                2 => {
                    buffer.insert(e, Plain(value));
                    model.plain = Some(value);
                }
                3 => {
                    buffer.remove::<Plain>(e);
                    model.plain = None;
                }
                4 => {
                    buffer.insert(e, Rare(value));
                    model.rare = Some(value);
                }
                5 => {
                    buffer.insert(e, ConstShared::new(Kind(value % 6)));
                    model.const_shared = Some(value % 6);
                }
                6 => {
                    buffer.remove_const_shared::<Kind>(e);
                    model.const_shared = None;
                }
                7 => {
                    buffer.despawn(e);
                    self.model.remove(&e);
                }
                _ => {
                    let p = buffer.spawn((Plain(value), Tag));
                    pendings.push((
                        p,
                        Model {
                            tag: true,
                            ..plain(value)
                        },
                    ));
                }
            }
        }
        let applied = self.world.apply(&mut buffer);
        for (pending, model) in pendings {
            let e = applied.entity(pending).expect("nothing despawned it");
            self.model.insert(e, model);
        }
    }

    fn step(&mut self) {
        match self.below(10) {
            0..=2 => self.spawn(),
            3 => {
                if let Some(e) = self.pick() {
                    assert!(self.world.despawn(e));
                    self.model.remove(&e);
                }
            }
            4 => self.buffered(),
            _ => {
                if let Some(e) = self.pick() {
                    self.direct(e);
                }
            }
        }
    }

    fn check(&mut self, step: u32) {
        let seed = self.seed;
        let world = &self.world;
        assert_eq!(
            world.len() as usize,
            self.model.len(),
            "seed {seed} step {step}"
        );
        let mut tracked = 0;
        for (e, want) in &self.model {
            let at = format!("seed {seed} step {step} {e:?}");
            assert!(world.contains(*e), "{at}");
            assert_eq!(world.get::<Tracked>(*e).map(|t| t.0), want.tracked, "{at}");
            assert_eq!(world.get::<Plain>(*e).map(|p| p.0), want.plain, "{at}");
            assert_eq!(world.get::<Wide>(*e).map(|w| w.0), want.wide, "{at}");
            assert_eq!(world.get::<Tag>(*e).is_some(), want.tag, "{at}");
            assert_eq!(world.get::<Rare>(*e).map(|r| r.0), want.rare, "{at}");
            assert_eq!(
                world.get::<Toggle>(*e).map(|t| t.0),
                want.toggle.map(|t| t.0),
                "{at}"
            );
            assert_eq!(
                world.is_enabled::<Toggle>(*e),
                want.toggle.map(|t| t.1),
                "{at}"
            );
            assert_eq!(world.shared::<Kind>(*e).map(|k| k.0), want.shared, "{at}");
            assert_eq!(
                world.const_shared::<Kind>(*e).map(|k| k.0),
                want.const_shared,
                "{at}"
            );
            tracked += i64::from(want.tracked.is_some());
        }
        assert_eq!(
            self.live.load(Ordering::Relaxed),
            tracked,
            "seed {seed} step {step}: drops"
        );

        // A chunk's rows and the world's location records must agree.
        let mut rows = 0;
        let mut query = QueryState::<&Plain>::new(&mut self.world);
        query.for_each(&mut self.world, |_| rows += 1);
        let plains = self.model.values().filter(|m| m.plain.is_some()).count();
        assert_eq!(rows, plains, "seed {seed} step {step}: visited rows");
    }
}

fn plain(value: u32) -> Model {
    Model {
        plain: Some(value),
        ..Model::default()
    }
}

/// Every chunk's fill and every live entity's place: same seed, same answer.
fn layout_of(fuzz: &Fuzz) -> Vec<u64> {
    let mut layout: Vec<u64> = fuzz
        .world
        .chunk_stats()
        .iter()
        .map(|s| u64::from(s.archetype) << 40 | u64::from(s.chunk) << 20 | u64::from(s.len))
        .collect();
    for e in fuzz.model.keys() {
        let at = fuzz.world.location(*e).unwrap();
        layout.push(e.to_bits());
        layout.push(
            u64::from(at.archetype()) << 40 | u64::from(at.chunk()) << 20 | u64::from(at.row()),
        );
    }
    layout
}

fn run(seed: u64) -> Fuzz {
    let mut fuzz = Fuzz::new(seed);
    for step in 0..STEPS {
        fuzz.step();
        if step.is_multiple_of(50) {
            fuzz.check(step);
        }
    }
    fuzz.check(STEPS);
    fuzz
}

#[test]
fn seeded_command_sequences_match_the_model() {
    for seed in 0..SEEDS {
        let fuzz = run(seed);
        let live = fuzz.live.clone();
        let tracked = fuzz.model.values().filter(|m| m.tracked.is_some()).count();
        assert_eq!(live.load(Ordering::Relaxed), tracked as i64);
        drop(fuzz);
        assert_eq!(
            live.load(Ordering::Relaxed),
            0,
            "seed {seed}: dropped with the world"
        );
    }
}

#[test]
fn the_same_seed_gives_the_same_layout() {
    for seed in [7, 8] {
        assert_eq!(layout_of(&run(seed)), layout_of(&run(seed)), "seed {seed}");
    }
}
