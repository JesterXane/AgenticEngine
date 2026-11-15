//! Glue step 14: the boundary test (`docs/design/g-ecs-glue.md`, section 4, "The boundary test,
//! applied"; section 10, test 11). A second game of another shape uses the glue unchanged, with
//! only its own settings passed in: a side-view castle corridor, where two guards on one watch
//! (a `Group`) stand on a floor under gravity and a player walks toward them from behind a
//! curtain.
//!
//! The glue's parts it uses are the same as the hunt's: keys, kinds and groups; `crowd` and
//! `move_bodies` on a plane whose y is down; `sense` past a curtain that hides and doesn't stop;
//! `settle` and the call; the brain's `Trees` and `dice`; `steer` from `Drive`; `show` and
//! `flip`; flipbooks through extraction; and a `Lifetime` on the "!" over a guard who gives
//! chase. Everything side-view (gravity, standing on the floor, the script, what alarm means) is
//! this test's own. Nothing in the glue knows about hunts, animals or weapons.

use core::f64::consts::PI;

use engine_behavior::sense::{
    AlarmSettings, Alert, AwarenessSettings, HearingSettings, Noise, ScentSettings, SightRays,
    SightSettings, SightZone, Stagger, Stature,
};
use engine_behavior::steer::{FlockSettings, LeaderSettings, Vehicle, Wander, WanderSettings};
use engine_behavior::{Tree, action, condition, selector, sequence};
use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player, Transition};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::Component;
use engine_ecs::commands::Commands;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, QueryState, With};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::{Threads, World, WorldConfig};
use engine_extract::{Drawn, Extraction, Placed};
use engine_glue::{
    AlertBefore, Animated, Aware, Body, Brain, Calls, Clips, Crowd, DiceSeed, Drive, FixedDt,
    Group, Heard, Intent, Key, Keys, Kind, Lifetime, Moved, STEP_NOW, ScaledDt, Scenery, SenseKind,
    SenseKinds, Sensed, Showing, Staggers, Steering, StepNow, Trees, Velocity, Wandering,
    WindPlace, animate, crowd, dice, flip, lifetimes, move_bodies, send_calls, sense, settle, show,
    show_frames, steer, step_now, wind,
};
use engine_physics::{Aabb, Actor, ActorGrid, SolidBox, Solids, TileMap, WindSettings};
use engine_render::color::Color;
use engine_render::flipbook::FrameImage;
use engine_render::scene::{Pass, Scene, TextureId, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 77;
const WALLS: u32 = 1 << 0;
const CURTAIN: u32 = 1 << 1;
const GUARDS: u32 = 1 << 1;
const PLAYER: u32 = 1 << 2;
/// The watch both guards stand on: one call in its gap between them.
const WATCH: Group = Group(3);
const GUARD: Kind = Kind(0);
const HERO: Kind = Kind(1);
const PLAYER_KEY: Key = Key(100);
/// The floor's top, in units (y is down).
const FLOOR: i32 = 160;
const GRAVITY_FALL: f64 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Chase,
    Watch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cond {
    Alarmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum In {}

type Guarding = Tree<Act, Cond, In>;
type GuardTrees = Trees<Act, Cond, In>;
type GuardClips = Clips<FrameImage, ()>;

fn guarding() -> Guarding {
    match Tree::build(selector(vec![
        sequence(vec![condition(Cond::Alarmed), action(Act::Chase)]),
        action(Act::Watch),
    ])) {
        Ok(tree) => tree,
        Err(errors) => panic!("{errors:?}"),
    }
}

struct Alarmed(bool);

impl engine_behavior::Context<Cond, In> for Alarmed {
    fn condition(&self, _: &Cond) -> bool {
        self.0
    }

    fn input(&self, k: &In) -> f64 {
        match *k {}
    }
}

/// The guard's row and the player's (the player is only shown, never senses).
fn kinds() -> SenseKinds {
    let row = |call_loudness: f64| SenseKind {
        sight: SightSettings {
            zones: vec![SightZone {
                range: 250.0,
                half_angle: PI / 4.0,
                rate: 2.0,
            }],
        },
        rays: SightRays::new(WALLS | CURTAIN),
        scent: ScentSettings {
            still_radius: 0.0,
            carry: 0.0,
            narrow_half_angle: PI / 6.0,
            narrow_speed: 1.0,
            rate: 0.0,
        },
        hearing: HearingSettings {
            threshold: 50.0,
            gain: 0.25,
            max_noises: 4,
        },
        awareness: AwarenessSettings {
            wary: 0.3,
            alarmed: 0.75,
            hysteresis: AwarenessSettings::DEFAULT_HYSTERESIS,
            decay: 0.05,
            hold_steps: 120,
            memory_slots: 2,
            forget_steps: 600,
        },
        alarm: AlarmSettings {
            call_loudness,
            contagion: 0.0,
            spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
            call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
        },
        // Guards keep no formation: no neighbours.
        flock: FlockSettings {
            radius: 0.0,
            neighbors: 0,
            personal_space: 0.0,
            separation: 0.0,
            alignment: 0.0,
            cohesion: 0.0,
            separation_fades: false,
        },
        leader: LeaderSettings {
            behind: 20.0,
            slowing_distance: 40.0,
            clear_ahead: 0.0,
            clear_half_width: 0.0,
            gain: 1.0,
            swerve: engine_behavior::steer::Swerve::Full,
        },
        wander: WanderSettings {
            distance: 0.0,
            radius: 0.0,
            jitter: 0.0,
        },
        eye_height: 20.0,
        stature: Stature {
            base: 0.0,
            height: 24.0,
        },
        avoid_seconds: 1.0,
        contain: None,
        swerve: engine_behavior::steer::Swerve::Full,
        heading: engine_behavior::steer::HeadingSettings::FREE,
    };
    SenseKinds(vec![row(1.0e6), row(0.0)])
}

fn corridor() -> Solids {
    let rows: Vec<String> = (0..12)
        .map(|r| {
            if r >= 10 {
                "#".repeat(40)
            } else {
                ".".repeat(40)
            }
        })
        .collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut map = TileMap::from_rows(IVec2::ZERO, IVec2::new(16, 16), &rows, WALLS);
    map.outside_solid = true;
    // A curtain across the corridor: it hides, and stops nobody.
    let curtain = SolidBox {
        aabb: Aabb::new(IVec2::new(300, 0), IVec2::new(16, FLOOR)),
        layer: CURTAIN,
        height: None,
    };
    Solids::new(vec![curtain], Some(map), 64)
}

fn image(texture: u32) -> FrameImage {
    FrameImage {
        texture: TextureId(texture),
        texels: (16.0, 24.0),
        size: (16.0, 24.0),
        anchor: (0.5, 1.0),
    }
}

/// Standing, then running.
fn clips() -> Vec<Clip<FrameImage, ()>> {
    let frame = |t: u32| ClipFrame {
        image: image(t),
        duration: 0.2,
        events: Vec::new(),
    };
    vec![
        Clip::new(vec![frame(1)], Mode::Loop),
        Clip::new(vec![frame(2), frame(3)], Mode::Loop),
    ]
}

/// The player, walking toward the guards.
#[derive(Component, Clone, Copy, Debug)]
#[component(opaque)]
struct Hero;

/// A guard's own record, for the checks: when it first chased.
#[derive(Component, Clone, Copy, Debug, Default)]
#[component(opaque)]
struct Watchman {
    chased_on: Option<u32>,
}

/// The "!" over a guard who gives chase.
#[derive(Component, Clone, Copy, Debug)]
#[component(opaque)]
struct Bang;

fn player_at(step: u32) -> Actor {
    // He walks right at 60 units a second and stops at 380, past the curtain.
    let x = (60.0 + 60.0 * step as f64 * DT).min(380.0);
    let mut actor = Actor::new(
        IVec2::new(x.floor() as i32, FLOOR - 24),
        IVec2::new(12, 24),
        PLAYER,
        0,
    );
    actor.remainder = Vec2::new(x - x.floor(), 0.0);
    actor
}

/// Input: the player walks right, quietly.
fn walk(
    now: Res<StepNow>,
    mut heard: ResMut<Heard>,
    mut player: Query<(&mut Body, &mut Steering), With<Hero>>,
) {
    let step = now.0;
    player.for_each(|(body, steering)| {
        body.0 = player_at(step);
        let moving = body.0.pos.x < 380;
        steering.0.velocity = Vec2::new(if moving { 60.0 } else { 0.0 }, 0.0);
        if step.is_multiple_of(30) {
            heard.0.send(Noise {
                pos: body.middle(),
                loudness: 2_000.0,
                source: PLAYER_KEY,
            });
        }
    });
}

/// PrePhysics, after `send_calls`: an alarmed guard chases the player (following his shown
/// place), the rest stand still; a guard who starts to chase runs and shows a "!".
fn think(
    mut commands: Commands,
    (now, seed, kinds): (Res<StepNow>, Res<DiceSeed>, Res<SenseKinds>),
    (trees, clips): (Res<GuardTrees>, Res<GuardClips>),
    mut guards: Query<Thinking>,
) {
    guards.for_each(
        |((&key, &kind, body, aware), (brain, intent, drive, animated, record))| {
            let alarmed = aware.0.alert(&kinds.get(kind).awareness) == Alert::Alarmed;
            let tree = trees.get(kind);
            tree.tick(&mut brain.0, &Alarmed(alarmed), dice(key, now.0, seed.0));
            let before = intent.0;
            intent.0 = tree.intent(&brain.0).copied();
            let chasing = intent.0 == Some(Act::Chase);
            *drive = Drive {
                top_speed: if chasing { 120.0 } else { 0.0 },
                follow: chasing.then_some(PLAYER_KEY),
                hold_still: !chasing,
                stand: false,
                ..Drive::default()
            };
            if chasing && before != Some(Act::Chase) {
                record.chased_on.get_or_insert(now.0);
                animated.0.play(&clips.0, ClipId(1), Transition::CUT);
                // Its bottom middle just over the guard's head.
                let (x, _) = feet(&body.0);
                let over = (x, body.0.pos.y as f64 - 2.0);
                commands.spawn((
                    Bang,
                    Lifetime(30),
                    Drawn::new(
                        Pass::World,
                        2,
                        Visual::Sprite(image(9).sprite(Color::WHITE)),
                    ),
                    Placed(Transform::at(over.0, over.1)),
                ));
            }
        },
    );
}

type Thinking = (
    (&'static Key, &'static Kind, &'static Body, &'static Aware),
    (
        &'static mut Brain,
        &'static mut Intent<Act>,
        &'static mut Drive,
        &'static mut Animated,
        &'static mut Watchman,
    ),
);

/// Physics, after `steer` and before the moves: side view, so a guard walks along the floor and
/// gravity holds him to it.
fn gravity(mut guards: Query<&mut Velocity, With<Watchman>>) {
    guards.for_each(|v| v.0.y = GRAVITY_FALL);
}

/// The bottom middle of a body's box, where its sprite is anchored (y is down).
fn feet(actor: &Actor) -> (f64, f64) {
    (
        actor.pos.x as f64 + actor.size.x as f64 * 0.5,
        (actor.pos.y + actor.size.y) as f64,
    )
}

/// PostPhysics: each body is drawn standing where it stands: its sprite's anchor (bottom middle) on
/// its box's bottom middle.
fn place(mut drawn: Query<(&Body, &mut Placed)>) {
    drawn.for_each(|(body, placed)| {
        let (x, y) = feet(&body.0);
        placed.0 = Transform::at(x, y);
    });
}

fn world(config: WorldConfig) -> (World, Phases, [Entity; 2]) {
    let mut world = World::with_config(config).expect("config");
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(ScaledDt(DT));
    world.insert_resource(DiceSeed(SEED));
    // Indoors: no wind, but the glue's senses read the step's wind all the same.
    let still = WindPlace {
        settings: WindSettings {
            prevailing: 0.0,
            spread: 0.0,
            min_speed: 0.0,
            max_speed: 0.0,
            min_hold: 60,
            max_hold: 60,
            swing: 1,
            drift: 0.0,
            drift_period: 0,
        },
        seed: SEED,
    };
    world.insert_resource(still.now(0));
    world.insert_resource(still);
    world.insert_resource(Scenery(corridor()));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::ZERO, IVec2::new(640, 192)),
        64,
    )));
    world.insert_resource(kinds());
    world.insert_resource(Staggers {
        look: Stagger {
            every: 1,
            seed: SEED,
        },
        sniff: Stagger {
            every: 1,
            seed: SEED,
        },
    });
    world.insert_resource(Heard::default());
    world.insert_resource(Showing::default());
    world.insert_resource(Calls::default());
    world.insert_resource(Trees(vec![guarding(), guarding()]));
    world.insert_resource(Clips(clips()));

    let table = clips();
    let tree = guarding();
    // Guard 1 faces the curtain; guard 2 faces away, so only the call can reach him.
    let mut guards = [Entity::DANGLING; 2];
    for (i, (x, facing)) in [(450, -1.0), (520, 1.0)].into_iter().enumerate() {
        let actor = Actor::new(IVec2::new(x, FLOOR - 24), IVec2::new(14, 24), GUARDS, WALLS);
        let player = Player::new(ClipId(0));
        let e = world.spawn((
            Key(i as u32),
            GUARD,
            WATCH,
            Body(actor),
            Velocity(Vec2::ZERO),
            Moved::default(),
            Steering(Vehicle::new(Vec2::new(facing, 0.0), 800.0, 0.0)),
            Aware::default(),
            AlertBefore::default(),
            Drive::default(),
            Brain(tree.brain()),
            Intent::<Act>(None),
        ));
        world.insert(e, Watchman::default());
        world.insert(e, Animated(player.clone()));
        world.insert(e, Wandering(Wander::new()));
        world.insert(
            e,
            Drawn::new(
                Pass::World,
                1,
                Visual::Sprite(player.image(&table).sprite(Color::WHITE)),
            ),
        );
        let (fx, fy) = feet(&actor);
        world.insert(e, Placed(Transform::at(fx, fy)));
        guards[i] = e;
    }
    world.spawn((
        PLAYER_KEY,
        HERO,
        Hero,
        Body(player_at(0)),
        Steering(Vehicle::new(Vec2::new(1.0, 0.0), 0.0, 60.0)),
        Aware::default(),
        Sensed {
            stature: Stature {
                base: 0.0,
                height: 24.0,
            },
            scent: 0.0,
            movement: 1.0,
            posture: 1.0,
            visible: 1.0,
        },
        Drawn::new(
            Pass::World,
            1,
            Visual::Sprite(image(5).sprite(Color::WHITE)),
        ),
        Placed({
            let (x, y) = feet(&player_at(0));
            Transform::at(x, y)
        }),
    ));

    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::Input, wind.after(STEP_NOW));
    phases.add(Phase::Input, walk.after(STEP_NOW));
    phases.add(Phase::PrePhysics, crowd);
    phases.add(Phase::PrePhysics, sense.after("crowd"));
    phases.add(Phase::PrePhysics, settle.after("sense"));
    phases.add(Phase::PrePhysics, send_calls.after("settle"));
    phases.add(Phase::PrePhysics, think.after("send_calls"));
    phases.add(Phase::PrePhysics, steer.after("think"));
    phases.add(Phase::Physics, gravity);
    phases.add(Phase::Physics, move_bodies.after("gravity"));
    phases.add(Phase::Physics, animate::<FrameImage, ()>);
    phases.add(Phase::PostPhysics, show);
    phases.add(Phase::PostPhysics, flip.after("show"));
    phases.add(Phase::PostPhysics, lifetimes);
    phases.add(Phase::PostPhysics, place);
    phases.add(Phase::PostPhysics, show_frames::<()>);
    phases.build(&mut world).expect("build");
    (world, phases, guards)
}

/// What a run saw, step by step.
#[derive(Debug, PartialEq)]
struct Story {
    /// The first step each guard was alarmed on.
    alarmed: [Option<u32>; 2],
    /// The first step guard 2 remembered guard 1 (heard his call), and the first he
    /// remembered the player.
    heard_call: Option<u32>,
    saw_player: Option<u32>,
    calls: Vec<(u32, Key)>,
    most_bangs: usize,
    bangs_at_end: usize,
    start_x: [i32; 2],
    end_x: [i32; 2],
    running: bool,
    hashes: Vec<u64>,
}

fn run(config: WorldConfig) -> Story {
    let (mut world, mut phases, guards) = world(config);
    let mut scene = Scene::new();
    let mut extraction = Extraction::new(&mut world);
    extraction.run(&mut world, &mut scene);
    let x = |w: &World, e: Entity| w.get::<Body>(e).unwrap().0.pos.x;
    let mut story = Story {
        alarmed: [None; 2],
        heard_call: None,
        saw_player: None,
        calls: Vec::new(),
        most_bangs: 0,
        bangs_at_end: 0,
        start_x: [x(&world, guards[0]), x(&world, guards[1])],
        end_x: [0; 2],
        running: false,
        hashes: Vec::new(),
    };
    let table = kinds();
    for n in 0..600u32 {
        phases.run_step(&mut world);
        extraction.run(&mut world, &mut scene);
        for (i, &e) in guards.iter().enumerate() {
            let meter = &world.get::<Aware>(e).unwrap().0;
            if meter.alert(&table.0[0].awareness) == Alert::Alarmed {
                story.alarmed[i].get_or_insert(n);
            }
            if i == 1 {
                if meter.memory(Key(0)).is_some() {
                    story.heard_call.get_or_insert(n);
                }
                if meter.memory(PLAYER_KEY).is_some() {
                    story.saw_player.get_or_insert(n);
                }
            }
            // A guard stands on the floor all along.
            assert_eq!(
                world.get::<Body>(e).unwrap().0.pos.y,
                FLOOR - 24,
                "step {n}"
            );
        }
        // Sprites are anchored at their bottom middle, so each figure is drawn from its body's.
        let mut placed = Vec::new();
        QueryState::<(&Body, &Placed)>::new(&mut world).for_each(&mut world, |(body, at)| {
            placed.push((feet(&body.0), at.0.translation))
        });
        assert_eq!(placed.len(), 3, "step {n}");
        for (feet, at) in placed {
            assert_eq!(
                at, feet,
                "step {n}: a sprite drawn off its body's bottom middle"
            );
        }
        for noise in world.resource::<Heard>().unwrap().0.iter() {
            if noise.source != PLAYER_KEY {
                story.calls.push((n, noise.source));
            }
        }
        let mut bangs = 0;
        QueryState::<&Bang>::new(&mut world).for_each(&mut world, |_| bangs += 1);
        story.most_bangs = story.most_bangs.max(bangs);
        story.bangs_at_end = bangs;
        if n % 60 == 59 {
            let mut h = StateHasher::new();
            for &e in &guards {
                world.get::<Body>(e).unwrap().hash_state(&mut h);
                world.get::<Steering>(e).unwrap().hash_state(&mut h);
                world.get::<Aware>(e).unwrap().hash_state(&mut h);
                world.get::<Brain>(e).unwrap().hash_state(&mut h);
                world.get::<Animated>(e).unwrap().hash_state(&mut h);
            }
            world.resource::<Heard>().unwrap().hash_state(&mut h);
            world.resource::<Showing>().unwrap().hash_state(&mut h);
            world.resource::<Calls>().unwrap().hash_state(&mut h);
            story.hashes.push(h.finish());
        }
    }
    story.end_x = [x(&world, guards[0]), x(&world, guards[1])];
    story.running = guards.iter().all(|&e| {
        matches!(
            world.get::<Drawn>(e).unwrap().visual,
            Visual::Sprite(s) if s.texture == TextureId(2) || s.texture == TextureId(3)
        )
    });
    story
}

#[test]
fn a_side_view_guard_post_runs_on_the_glue_unchanged() {
    let story = run(WorldConfig::default());
    // The curtain hides the player until he passes it (x 316, step 256), though he's in range
    // from x 200 (step 140).
    let first = story.alarmed[0].expect("guard 1 should be alarmed");
    assert!(first > 256, "{story:?}");
    // Guard 2 faces away: he learns of the player from guard 1's call, a step after it.
    let heard = story.heard_call.expect("guard 2 should hear the call");
    assert_eq!(story.calls.first().map(|c| c.1), Some(Key(0)), "{story:?}");
    assert!(heard > first, "{story:?}");
    assert!(
        story.alarmed[1].is_some(),
        "the call alarms guard 2: {story:?}"
    );
    // One watch, one call in its gap: guard 2 doesn't call too.
    assert_eq!(story.calls.len(), 1, "{story:?}");
    // Both give chase, toward the player (left), and run; each "!" goes after 30 steps.
    for i in 0..2 {
        assert!(
            story.end_x[i] < story.start_x[i] - 40,
            "guard {i}: {story:?}"
        );
    }
    assert!(story.running, "{story:?}");
    assert_eq!(story.most_bangs, 2, "{story:?}");
    assert_eq!(story.bangs_at_end, 0, "{story:?}");
}

#[test]
fn the_guard_post_is_the_same_every_run_and_on_1_and_4_threads() {
    let one = run(WorldConfig {
        threads: Threads::Exactly(1),
        ..WorldConfig::default()
    });
    assert_eq!(run(WorldConfig::default()), one);
    let four = run(WorldConfig {
        threads: Threads::Exactly(4),
        deterministic: true,
        ..WorldConfig::default()
    });
    assert_eq!(four, one);
}
