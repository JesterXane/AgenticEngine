//! Phase 2's sample game (`DECISIONS.md`, "Sample game"): an original tiny side-scroller that
//! runs entirely on engine systems. Run and jump across a short tile level, collect sparks,
//! avoid patrolling enemies (a hit costs a life, with a hit-stop and a moment of safety), and
//! reach the exit. Escape pauses.
//!
//! Engine parts used: the ECS (`DECISIONS.md`, "ECS Phase 6, the engine port"): components for
//! the old fat entity's fields, systems in order, and each scene kind's `Phases`, run by the
//! [`SceneStack`]'s [`Director`]; event queues (`collects`, `hits`) and the `sounds` outbox, the
//! [`ScaledClock`]'s hit-stop, a [`Playhead`] for the safe time after a hit, and the [`Camera`].
//! The box-versus-tile movement is the game's own; engine physics comes in Phase 4. It's drawn by
//! [`draw`] (Phase 3a's gate).

pub mod audio;
pub mod characters;
pub mod draw;
pub mod host;
pub mod music;
pub mod talk;

use engine_core::camera::{AxisRig, Bounds, Camera, CameraRig, OneSided, Smoothing, Target};
use engine_core::events::{Events, Outbox};
use engine_core::scaled_clock::ScaledClock;
use engine_core::scene::{Director, Scene, SceneEvent, SceneStack};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::timeline::Playhead;
use engine_ecs::commands::Commands;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Changed;
use engine_ecs::query::{Query, QueryState, With};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::World;
use engine_extract::{Drawn, Placed};
use engine_platform::input::{ActionMap, Button, InputFrame, Key, PadButton, PadSlot};
use engine_render::scene::Pass;
use engine_render::transform::Transform;
use std::fmt;

/// Seconds per simulation step (60 Hz).
pub const STEP: f64 = 1.0 / 60.0;
/// The view in world units (logical pixels).
pub const VIEW: (f64, f64) = (320.0, 180.0);
pub const TILE: f64 = 16.0;
pub const PLAYER_SIZE: (f64, f64) = (12.0, 14.0);
pub const ENEMY_SIZE: (f64, f64) = (14.0, 12.0);
pub const SPARK_SIZE: (f64, f64) = (8.0, 8.0);
/// Units per second.
pub const RUN_SPEED: f64 = 90.0;
pub const JUMP_SPEED: f64 = 300.0;
pub const GRAVITY: f64 = 900.0;
pub const ENEMY_SPEED: f64 = 30.0;
/// How far each side of its start an enemy patrols.
pub const PATROL: f64 = 3.0 * TILE;
/// Real seconds of hit-stop after a hit, and its time scale.
pub const HIT_STOP: (f64, f64) = (0.25, 0.1);
/// Seconds of safety after a hit.
pub const SAFE_TIME: f64 = 1.0;
/// The hop a hit gives the player.
pub const HURT_HOP: f64 = 150.0;

/// `#` solid, `o` spark, `e` enemy, `P` player start, `X` exit.
const MAP: [&str; 12] = [
    "########################################",
    "#......................................#",
    "#......................................#",
    "#......................................#",
    "#......................................#",
    "#......................................#",
    "#.....................oo...............#",
    "#....................####..............#",
    "#..........o...........................#",
    "#.............######...........o.....X.#",
    "#..P...o.......e.............e.......X.#",
    "########################################",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Left,
    Right,
    Jump,
    Pause,
}

impl StateHash for Action {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_state(hasher);
    }
}

/// Binds the game's actions: arrows or A/D and the d-pad to move, Space, Up, W or the bottom
/// face button to jump, Escape or Start to pause.
pub fn bind(map: &mut ActionMap<Action>) {
    let bindings: [(Action, &[Key], PadButton); 4] = [
        (
            Action::Left,
            &[Key::ArrowLeft, Key::KeyA],
            PadButton::DPadLeft,
        ),
        (
            Action::Right,
            &[Key::ArrowRight, Key::KeyD],
            PadButton::DPadRight,
        ),
        (
            Action::Jump,
            &[Key::Space, Key::ArrowUp, Key::KeyW],
            PadButton::South,
        ),
        (Action::Pause, &[Key::Escape], PadButton::Start),
    ];
    for (action, keys, button) in bindings {
        for &key in keys {
            map.bind_button(action, Button::Key(key));
        }
        map.bind_button(action, Button::Pad(PadSlot::Any, button));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sc {
    Play,
    Paused,
    Win,
    Over,
}

impl Scene for Sc {
    const NAMES: &'static [&'static str] = &["play", "paused", "win", "over"];

    fn name(&self) -> &'static str {
        match self {
            Sc::Play => "play",
            Sc::Paused => "paused",
            Sc::Win => "win",
            Sc::Over => "over",
        }
    }

    /// Every scene over play shows it underneath, stopped.
    fn draws_below(&self) -> bool {
        !matches!(self, Sc::Play)
    }
}

impl StateHash for Sc {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_state(hasher);
    }
}

/// Sounds leaving the simulation for the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Jump,
    Spark,
    Hit,
    Pause,
    Unpause,
    Win,
    Over,
}

/// The tile level, a resource.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub width: usize,
    pub height: usize,
    solid: Vec<bool>,
    exits: Vec<(usize, usize)>,
    start: (usize, usize),
    sparks: Vec<(usize, usize)>,
    enemies: Vec<(usize, usize)>,
}

impl Level {
    fn parse(rows: &[&str]) -> Self {
        let mut level = Level {
            width: rows[0].len(),
            height: rows.len(),
            solid: Vec::new(),
            exits: Vec::new(),
            start: (0, 0),
            sparks: Vec::new(),
            enemies: Vec::new(),
        };
        for (y, row) in rows.iter().enumerate() {
            assert_eq!(row.len(), level.width, "level rows must be the same width");
            for (x, c) in row.bytes().enumerate() {
                level.solid.push(c == b'#');
                match c {
                    b'X' => level.exits.push((x, y)),
                    b'P' => level.start = (x, y),
                    b'o' => level.sparks.push((x, y)),
                    b'e' => level.enemies.push((x, y)),
                    _ => {}
                }
            }
        }
        level
    }

    /// Whether the tile at (x, y) is solid; outside the level counts as solid.
    pub fn solid(&self, x: i64, y: i64) -> bool {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return true;
        }
        self.solid[y as usize * self.width + x as usize]
    }

    /// The tile columns or rows a span from `start` of length `size` covers (touching an edge
    /// doesn't count).
    fn covered(start: f64, size: f64) -> (i64, i64) {
        (
            (start / TILE).floor() as i64,
            ((start + size) / TILE).ceil() as i64 - 1,
        )
    }

    fn any_solid(&self, pos: (f64, f64), size: (f64, f64)) -> bool {
        let (x0, x1) = Self::covered(pos.0, size.0);
        let (y0, y1) = Self::covered(pos.1, size.1);
        (y0..=y1).any(|y| (x0..=x1).any(|x| self.solid(x, y)))
    }

    /// Where to stand the player inside the first exit tile.
    pub fn exit(&self) -> (f64, f64) {
        let (x, y) = self.exits[0];
        (x as f64 * TILE + 2.0, y as f64 * TILE + 2.0)
    }

    /// Whether the tile at (x, y) is an exit.
    pub fn is_exit(&self, x: usize, y: usize) -> bool {
        self.exits.contains(&(x, y))
    }
}

impl Level {
    /// Whether a box at `pos` of `size` overlaps an exit tile.
    fn at_exit(&self, pos: (f64, f64), size: (f64, f64)) -> bool {
        self.exits.iter().any(|&(x, y)| {
            overlaps(
                (pos, size),
                ((x as f64 * TILE, y as f64 * TILE), (TILE, TILE)),
            )
        })
    }

    fn bounds(&self) -> Bounds {
        Bounds {
            min: (0.0, 0.0),
            max: (self.width as f64 * TILE, self.height as f64 * TILE),
        }
    }
}

/// Whether two boxes (top-left corner, size) overlap; touching doesn't count.
fn overlaps(a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))) -> bool {
    let ((ap, asz), (bp, bsz)) = (a, b);
    ap.0 < bp.0 + bsz.0 && bp.0 < ap.0 + asz.0 && ap.1 < bp.1 + bsz.1 && bp.1 < ap.1 + asz.1
}

fn center(pos: (f64, f64), size: (f64, f64)) -> (f64, f64) {
    (pos.0 + size.0 / 2.0, pos.1 + size.1 / 2.0)
}

// ---- components (`DECISIONS.md`, "ECS Phase 6, the engine port": the fat Entity, split) ----

/// Top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pos(pub (f64, f64));
impl Component for Pos {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vel(pub (f64, f64));
impl Component for Vel {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size(pub (f64, f64));
impl Component for Size {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnGround(pub bool);
impl Component for OnGround {}

/// An enemy's patrol range for its x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patrol(pub (f64, f64));
impl Component for Patrol {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player;
impl Component for Player {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spark;
impl Component for Spark {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enemy;
impl Component for Enemy {}

// ---- resources ----

/// This step's scaled seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dt(pub f64);

/// Sparks touched this step, cleared as each step begins (the old queue cleared as it ended).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collects(pub Events<Entity>);

/// Enemies touched this step, cleared as each step begins.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hits(pub Events<Entity>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lives(pub u32);

/// Time since the last hit, while safe.
#[derive(Clone, Debug, Default)]
pub struct Safe(pub Option<Playhead>);

/// This step's input.
#[derive(Clone, Debug)]
pub struct Frame(pub InputFrame<Action>);

/// The player as the tests and host read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerView {
    pub pos: (f64, f64),
    pub vel: (f64, f64),
    pub size: (f64, f64),
    pub on_ground: bool,
}

pub type Input = InputFrame<Action>;

type PlayerBody<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Pos,
        &'static mut Vel,
        &'static Size,
        &'static mut OnGround,
    ),
    With<Player>,
>;

// ---- play's systems, in order ----

fn clock(
    mut clock: ResMut<ScaledClock>,
    mut dt: ResMut<Dt>,
    mut collects: ResMut<Collects>,
    mut hits: ResMut<Hits>,
) {
    dt.0 = clock.advance(STEP);
    collects.0 = Events::new();
    hits.0 = Events::new();
}

fn pause(frame: Res<Frame>, mut scenes: ResMut<SceneStack<Sc>>, mut sounds: ResMut<Outbox<Sound>>) {
    // The press that just unpaused (popping the pause scene uncovered play) isn't a new pause.
    let uncovered = scenes.current_events().contains(&SceneEvent::Uncovered);
    if frame.0.presses(Action::Pause) > 0 && !uncovered {
        scenes.push(Sc::Paused);
        sounds.send(Sound::Pause);
    }
}

fn control(frame: Res<Frame>, mut player: PlayerBody<'_, '_>, mut sounds: ResMut<Outbox<Sound>>) {
    let input = &frame.0;
    let jump = input.presses(Action::Jump) > 0;
    let run = input.held(Action::Right) as u8 as f64 - input.held(Action::Left) as u8 as f64;
    player.for_each(|(_, vel, _, on_ground)| {
        vel.0.0 = run * RUN_SPEED;
        if jump && on_ground.0 {
            vel.0.1 = -JUMP_SPEED;
            on_ground.0 = false;
            sounds.send(Sound::Jump);
        }
    });
}

/// Moves a box along one axis, stopping it at solid tiles.
fn move_axis(
    level: &Level,
    pos: &mut (f64, f64),
    vel: &mut (f64, f64),
    size: (f64, f64),
    axis: usize,
    delta: f64,
) -> bool {
    if delta == 0.0 {
        return false;
    }
    let mut to = *pos;
    if axis == 0 {
        to.0 += delta;
    } else {
        to.1 += delta;
    }
    if !level.any_solid(to, size) {
        *pos = to;
        return false;
    }
    // Stop flush against the tile edge in the direction of travel.
    let (start, extent) = if axis == 0 {
        (to.0, size.0)
    } else {
        (to.1, size.1)
    };
    let edge = if delta > 0.0 {
        ((start + extent) / TILE).floor() * TILE - extent
    } else {
        ((start / TILE).floor() + 1.0) * TILE
    };
    if axis == 0 {
        pos.0 = edge;
        vel.0 = 0.0;
    } else {
        pos.1 = edge;
        vel.1 = 0.0;
    }
    true
}

fn physics(dt: Res<Dt>, level: Res<Level>, mut player: PlayerBody<'_, '_>) {
    let dt = dt.0;
    player.for_each(|(pos, vel, size, on_ground)| {
        vel.0.1 += GRAVITY * dt;
        let dx = vel.0.0 * dt;
        move_axis(&level, &mut pos.0, &mut vel.0, size.0, 0, dx);
        let falling = vel.0.1 > 0.0;
        let dy = vel.0.1 * dt;
        let hit = move_axis(&level, &mut pos.0, &mut vel.0, size.0, 1, dy);
        on_ground.0 = hit && falling;
    });
}

fn patrol(dt: Res<Dt>, mut enemies: Query<(&mut Pos, &mut Vel, &Patrol), With<Enemy>>) {
    let dt = dt.0;
    enemies.for_each(|(pos, vel, patrol)| {
        pos.0.0 += vel.0.0 * dt;
        if pos.0.0 > patrol.0.1 {
            pos.0.0 = patrol.0.1;
            vel.0.0 = -ENEMY_SPEED;
        } else if pos.0.0 < patrol.0.0 {
            pos.0.0 = patrol.0.0;
            vel.0.0 = ENEMY_SPEED;
        }
    });
}

fn touch(
    mut player: Query<(&Pos, &Size), With<Player>>,
    mut sparks: Query<(Entity, &Pos, &Size), With<Spark>>,
    mut enemies: Query<(Entity, &Pos, &Size), With<Enemy>>,
    safe: Res<Safe>,
    mut collects: ResMut<Collects>,
    mut hits: ResMut<Hits>,
) {
    let mut body = None;
    player.for_each(|(pos, size)| body = Some((pos.0, size.0)));
    let Some(body) = body else {
        return;
    };
    sparks.for_each(|(entity, pos, size)| {
        if overlaps(body, (pos.0, size.0)) {
            collects.0.send(entity);
        }
    });
    if safe.0.is_none() {
        enemies.for_each(|(entity, pos, size)| {
            if overlaps(body, (pos.0, size.0)) {
                hits.0.send(entity);
            }
        });
    }
}

fn collect(
    collects: Res<Collects>,
    mut score: ResMut<Score>,
    mut sounds: ResMut<Outbox<Sound>>,
    mut commands: Commands,
) {
    let mut seen: Vec<Entity> = Vec::new();
    for &spark in collects.0.iter() {
        if !seen.contains(&spark) {
            seen.push(spark);
            commands.despawn(spark);
            score.0 += 1;
            sounds.send(Sound::Spark);
        }
    }
}

fn hurt(
    hits: Res<Hits>,
    mut lives: ResMut<Lives>,
    mut clock: ResMut<ScaledClock>,
    mut safe: ResMut<Safe>,
    mut player: PlayerBody<'_, '_>,
    mut sounds: ResMut<Outbox<Sound>>,
) {
    // One hit a step, however many enemies touch.
    if hits.0.is_empty() || lives.0 == 0 {
        return;
    }
    lives.0 -= 1;
    clock.hit_stop(HIT_STOP.0, HIT_STOP.1);
    safe.0 = Some(Playhead::once());
    player.for_each(|(_, vel, _, _)| vel.0.1 = -HURT_HOP);
    sounds.send(Sound::Hit);
}

fn goal(
    lives: Res<Lives>,
    level: Res<Level>,
    mut player: Query<(&Pos, &Size), With<Player>>,
    mut scenes: ResMut<SceneStack<Sc>>,
    mut sounds: ResMut<Outbox<Sound>>,
) {
    if lives.0 == 0 {
        scenes.push(Sc::Over);
        sounds.send(Sound::Over);
        return;
    }
    let mut at_exit = false;
    player.for_each(|(pos, size)| at_exit |= level.at_exit(pos.0, size.0));
    if at_exit {
        scenes.push(Sc::Win);
        sounds.send(Sound::Win);
    }
}

/// Copies each moved entity's position into what extraction reads; a still one isn't touched.
fn place(mut moved: Query<(&Pos, &mut Placed), Changed<Pos>>) {
    moved.for_each(|(pos, placed)| placed.0 = Transform::at(pos.0.0, pos.0.1));
}

fn safety(mut safe: ResMut<Safe>, dt: Res<Dt>) {
    if let Some(playhead) = &mut safe.0 {
        playhead.advance(dt.0);
        if playhead.total() >= SAFE_TIME {
            safe.0 = None;
        }
    }
}

fn camera(
    dt: Res<Dt>,
    mut player: Query<(&Pos, &Size, &Vel, &OnGround), With<Player>>,
    mut camera: ResMut<Camera>,
) {
    let mut target = None;
    player.for_each(|(pos, size, vel, on_ground)| {
        target = Some(Target {
            position: center(pos.0, size.0),
            velocity: vel.0,
            facing: if vel.0.0 > 0.0 {
                1.0
            } else if vel.0.0 < 0.0 {
                -1.0
            } else {
                0.0
            },
            grounded: on_ground.0,
            ..Target::at(0.0, 0.0)
        });
    });
    if let Some(target) = target {
        camera.update(dt.0, &[target], VIEW);
    }
}

// ---- the pause scene ----

fn unpause(
    frame: Res<Frame>,
    mut scenes: ResMut<SceneStack<Sc>>,
    mut sounds: ResMut<Outbox<Sound>>,
) {
    // The press that opened the pause scene isn't also an unpause.
    let entered = scenes.current_events().contains(&SceneEvent::Entered);
    if frame.0.presses(Action::Pause) > 0 && !entered {
        scenes.pop();
        sounds.send(Sound::Unpause);
    }
}

/// Play's systems in their old order, chained, then the render sync after the physics phase.
fn play_phases() -> Phases {
    let mut phases = Phases::new();
    phases.add(Phase::Physics, clock);
    phases.add(Phase::Physics, pause.after("clock"));
    phases.add(Phase::Physics, control.after("pause"));
    phases.add(Phase::Physics, physics.after("control"));
    phases.add(Phase::Physics, patrol.after("physics"));
    phases.add(Phase::Physics, touch.after("patrol"));
    phases.add(Phase::Physics, collect.after("touch"));
    phases.add(Phase::Physics, hurt.after("collect"));
    phases.add(Phase::Physics, goal.after("hurt"));
    phases.add(Phase::Physics, safety.after("goal"));
    phases.add(Phase::Physics, camera.after("safety"));
    phases.add(Phase::Physics, place.after("camera"));
    phases.add_exclusive(Phase::PostPhysics, "render_sync", draw::render_sync);
    phases
}

fn paused_phases() -> Phases {
    let mut phases = Phases::new();
    phases.add(Phase::Physics, unpause);
    phases.add_exclusive(Phase::PostPhysics, "render_sync", draw::render_sync);
    phases
}

/// A scene that only shows the game underneath: the render sync alone.
fn still_phases() -> Phases {
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::PostPhysics, "render_sync", draw::render_sync);
    phases
}

/// The game: its world, each scene kind's phases, and the director running the active scenes.
pub struct Sim {
    pub world: World,
    scenes: Vec<(&'static str, Phases)>,
    director: Director<World, Sc>,
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Sim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sim").field("score", &self.score()).finish()
    }
}

fn scenes_of(world: &mut World) -> &mut SceneStack<Sc> {
    world
        .resource_mut::<SceneStack<Sc>>()
        .expect("the scene stack is a resource")
}

impl Sim {
    pub fn new() -> Self {
        let level = Level::parse(&MAP);
        let mut world = World::new();
        let tile = |(x, y): (usize, usize)| (x as f64 * TILE, y as f64 * TILE);
        let start = tile(level.start);
        // Standing on the floor of the start tile, so a jump on the first step works.
        let hero = (start.0 + 2.0, start.1 + TILE - PLAYER_SIZE.1);
        let mut roster = Roster::default();
        let drawn = |layer, mesh| Drawn::new(Pass::World, layer, draw::mesh(mesh));
        let placed = |(x, y): (f64, f64)| Placed(Transform::at(x, y));
        roster.player.push(world.spawn((
            Pos(hero),
            Vel((0.0, 0.0)),
            Size(PLAYER_SIZE),
            OnGround(true),
            Player,
            drawn(draw::HERO, draw::PLAYER_MESH),
            placed(hero),
        )));
        for &spot in &level.sparks {
            let (x, y) = tile(spot);
            let at = (x + 4.0, y + 4.0);
            roster.sparks.push(world.spawn((
                Pos(at),
                Size(SPARK_SIZE),
                Spark,
                drawn(draw::SPARKS, draw::SPARK_MESH),
                placed(at),
            )));
        }
        for &spot in &level.enemies {
            let (x, y) = tile(spot);
            let pos = (x + 1.0, y + TILE - ENEMY_SIZE.1);
            roster.enemies.push(world.spawn((
                Pos(pos),
                Vel((ENEMY_SPEED, 0.0)),
                Size(ENEMY_SIZE),
                Patrol((pos.0 - PATROL, pos.0 + PATROL)),
                Enemy,
                drawn(draw::ENEMIES, draw::ENEMY_MESH),
                placed(pos),
            )));
        }
        world.insert_resource(roster);
        let rig = CameraRig {
            x: AxisRig {
                window: 24.0,
                push_zone: 8.0,
                smoothing: Smoothing::Spring { omega: 8.0 },
                ..AxisRig::default()
            },
            y: AxisRig {
                window: 30.0,
                one_sided: OneSided::Both,
                platform_snap: true,
                smoothing: Smoothing::Lerp {
                    remaining_after_1s: 0.02,
                },
                ..AxisRig::default()
            },
            bounds: Some(level.bounds()),
            ..CameraRig::default()
        };
        world.insert_resource(Camera::new(rig, center(hero, PLAYER_SIZE)));
        let mut stack = SceneStack::new();
        stack.push(Sc::Play);
        world.insert_resource(stack);
        world.insert_resource(level);
        world.insert_resource(ScaledClock::new());
        world.insert_resource(Dt::default());
        world.insert_resource(Collects::default());
        world.insert_resource(Hits::default());
        world.insert_resource(Outbox::<Sound>::default());
        world.insert_resource(Score(0));
        world.insert_resource(Lives(3));
        world.insert_resource(Safe(None));
        world.insert_resource(draw::Render::default());
        // A frame with nothing pressed, so the systems that read input build; each step replaces it.
        world.insert_resource(Frame(Sim::bindings().take_step()));

        let mut scenes = vec![
            ("play", play_phases()),
            ("paused", paused_phases()),
            ("win", still_phases()),
            ("over", still_phases()),
        ];
        let names: Vec<&str> = scenes.iter().map(|(n, _)| *n).collect();
        Director::<World, Sc>::check(&names).unwrap_or_else(|errors| panic!("scenes: {errors:?}"));
        for (name, phases) in &mut scenes {
            phases
                .build(&mut world)
                .unwrap_or_else(|errors| panic!("{name}'s systems: {errors:?}"));
        }
        Sim {
            world,
            scenes,
            director: Director::new(scenes_of),
        }
    }

    /// Every scene kind's built systems, as the ECS's schedule graph, for agents and debugging.
    pub fn plan(&self) -> String {
        self.scenes
            .iter()
            .map(|(name, phases)| format!("{name}:\n{}\n", phases.graph_json(&self.world)))
            .collect()
    }

    /// The replay test's scripted playthrough, one frame a step: run right, jump on a beat, pause
    /// and resume (the same script as `tests/common`). For the stills tool and the web page.
    pub fn scripted_frames() -> Vec<Input> {
        use engine_platform::input::InputEvent;
        let down = |key| InputEvent::KeyDown { key, repeat: false };
        let up = |key| InputEvent::KeyUp { key };
        let mut map = Sim::bindings();
        (0..480u32)
            .map(|step| {
                let mut events = Vec::new();
                if step == 10 {
                    events.push(down(Key::ArrowRight));
                }
                if step % 45 == 20 {
                    events.push(down(Key::Space));
                }
                if step % 45 == 30 {
                    events.push(up(Key::Space));
                }
                if step == 100 || step == 130 {
                    events.push(down(Key::Escape));
                }
                if step == 101 || step == 131 {
                    events.push(up(Key::Escape));
                }
                for event in events {
                    map.handle(event);
                }
                map.take_step()
            })
            .collect()
    }

    /// A fresh action map with the game's bindings.
    pub fn bindings() -> ActionMap<Action> {
        let mut map = ActionMap::new();
        bind(&mut map);
        map
    }

    /// One simulation step.
    pub fn step(&mut self, input: &Input) {
        self.world.insert_resource(Frame(input.clone()));
        let Sim {
            world,
            scenes,
            director,
        } = self;
        director.run(world, |world, name| {
            let (_, phases) = scenes
                .iter_mut()
                .find(|(n, _)| *n == name)
                .unwrap_or_else(|| panic!("scene {name:?} has no phases"));
            phases.run_step(world);
        });
    }

    fn player_entity(&mut self) -> Entity {
        let mut query = QueryState::<Entity, With<Player>>::new(&mut self.world);
        let mut found = None;
        query.for_each(&mut self.world, |e| found = Some(e));
        found.expect("the player is never despawned")
    }

    pub fn player(&mut self) -> PlayerView {
        let e = self.player_entity();
        let w = &self.world;
        PlayerView {
            pos: w.get::<Pos>(e).expect("a position").0,
            vel: w.get::<Vel>(e).expect("a velocity").0,
            size: w.get::<Size>(e).expect("a size").0,
            on_ground: w.get::<OnGround>(e).expect("on-ground").0,
        }
    }

    /// Moves the player, as the tests do to stand it somewhere.
    pub fn set_player_pos(&mut self, pos: (f64, f64)) {
        let e = self.player_entity();
        self.world.get_mut::<Pos>(e).expect("a position").0 = pos;
    }

    /// Entities of one kind and their positions, in spawn order.
    fn of_kind<K: Component>(&mut self) -> Vec<(Entity, (f64, f64))> {
        let mut query = QueryState::<(Entity, &Pos), With<K>>::new(&mut self.world);
        let mut out = Vec::new();
        query.for_each(&mut self.world, |(e, pos)| out.push((e, pos.0)));
        out.sort_by_key(|(e, _)| e.index());
        out
    }

    /// Live sparks and their positions.
    pub fn sparks(&mut self) -> Vec<(Entity, (f64, f64))> {
        self.of_kind::<Spark>()
    }

    /// Enemies and their positions.
    pub fn enemies(&mut self) -> Vec<(Entity, (f64, f64))> {
        self.of_kind::<Enemy>()
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.world.contains(entity)
    }

    pub fn score(&self) -> u32 {
        self.world.resource::<Score>().map_or(0, |s| s.0)
    }

    pub fn lives(&self) -> u32 {
        self.world.resource::<Lives>().map_or(0, |l| l.0)
    }

    pub fn set_lives(&mut self, lives: u32) {
        self.world.insert_resource(Lives(lives));
    }

    pub fn top_scene(&self) -> Option<Sc> {
        self.world
            .resource::<SceneStack<Sc>>()
            .and_then(|s| s.top().copied())
    }

    pub fn push_scene(&mut self, scene: Sc) {
        scenes_of(&mut self.world).push(scene);
    }

    pub fn drain_sounds(&mut self) -> Vec<Sound> {
        self.world
            .resource_mut::<Outbox<Sound>>()
            .map_or_else(Vec::new, |o| o.drain())
    }

    pub fn in_hit_stop(&self) -> bool {
        self.world
            .resource::<ScaledClock>()
            .is_some_and(ScaledClock::in_hit_stop)
    }

    pub fn camera(&self) -> &Camera {
        self.world.resource::<Camera>().expect("the camera")
    }

    pub fn level(&self) -> &Level {
        self.world.resource::<Level>().expect("the level")
    }

    pub fn render(&self) -> &draw::Render {
        self.world
            .resource::<draw::Render>()
            .expect("the render nodes")
    }

    /// The render nodes, to add the host's own (the talking sign and its dialogue box, 3d
    /// step 10c). The step's sync leaves nodes it didn't make alone.
    pub fn render_mut(&mut self) -> &mut draw::Render {
        self.world
            .resource_mut::<draw::Render>()
            .expect("the render nodes")
    }

    /// Settles the render nodes on this step: each node's previous transform (and the view's)
    /// becomes its current one, so every alpha draws this step, as alpha 1 does. For a game held
    /// on one step, whose frames land at any alpha.
    pub fn settle_render(&mut self) {
        self.world
            .resource_mut::<draw::Render>()
            .expect("the render nodes")
            .scene
            .begin_step();
    }

    /// Drops the render nodes, so the next sync builds them afresh.
    pub fn reset_render(&mut self) {
        self.world.insert_resource(draw::Render::default());
    }
}

/// Every entity the game spawned, by kind in spawn order, so the hash can read them without a query.
#[derive(Clone, Debug, Default)]
pub struct Roster {
    pub player: Vec<Entity>,
    pub sparks: Vec<Entity>,
    pub enemies: Vec<Entity>,
}

/// The simulation: every live entity's components, by kind in spawn order, then the scene stack,
/// clock, step time, camera, score, lives and safety. The level, sounds, input, this step's queues
/// and the render nodes are left out: fixed, outside the simulation, or transient.
impl StateHash for Sim {
    fn hash_state(&self, hasher: &mut StateHasher) {
        let w = &self.world;
        let roster = w.resource::<Roster>().expect("the roster");
        for group in [&roster.player, &roster.sparks, &roster.enemies] {
            let live: Vec<Entity> = group.iter().copied().filter(|e| w.contains(*e)).collect();
            (live.len() as u64).hash_state(hasher);
            for e in live {
                if let Some(p) = w.get::<Pos>(e) {
                    p.0.hash_state(hasher);
                }
                if let Some(v) = w.get::<Vel>(e) {
                    v.0.hash_state(hasher);
                }
                if let Some(s) = w.get::<Size>(e) {
                    s.0.hash_state(hasher);
                }
                if let Some(g) = w.get::<OnGround>(e) {
                    g.0.hash_state(hasher);
                }
                if let Some(r) = w.get::<Patrol>(e) {
                    r.0.hash_state(hasher);
                }
            }
        }
        if let Some(scenes) = w.resource::<SceneStack<Sc>>() {
            scenes.hash_state(hasher);
        }
        if let Some(clock) = w.resource::<ScaledClock>() {
            clock.hash_state(hasher);
        }
        w.resource::<Dt>().map_or(0.0, |d| d.0).hash_state(hasher);
        if let Some(camera) = w.resource::<Camera>() {
            camera.hash_state(hasher);
        }
        self.score().hash_state(hasher);
        self.lives().hash_state(hasher);
        let safe = w.resource::<Safe>().and_then(|s| s.0.as_ref());
        safe.is_some().hash_state(hasher);
        if let Some(safe) = safe {
            safe.hash_state(hasher);
        }
    }
}
