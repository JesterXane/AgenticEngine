//! Phase 2's sample game (`DECISIONS.md`, "Sample game"): an original tiny side-scroller that
//! runs entirely on engine systems. Run and jump across a short tile level, collect sparks,
//! avoid patrolling enemies (a hit costs a life, with a hit-stop and a moment of safety), and
//! reach the exit. Escape pauses.
//!
//! Engine parts used: the fat-struct [`World`] with flags, a [`Schedule`] per scene with
//! checked declarations, event queues (`collects`, `hits`) and the `sounds` outbox, the
//! [`ScaledClock`]'s hit-stop, a [`Playhead`] for the safe time after a hit, the
//! [`SceneStack`] with its [`Director`], and the [`Camera`]. The box-versus-tile movement is
//! the game's own; engine physics comes in Phase 4. It's drawn by [`draw`] (Phase 3a's gate).

pub mod draw;
pub mod host;

use engine_core::camera::{AxisRig, Bounds, Camera, CameraRig, OneSided, Smoothing, Target};
use engine_core::events::{Events, Outbox};
use engine_core::scaled_clock::ScaledClock;
use engine_core::scene::{Director, Scene, SceneEvent, SceneStack};
use engine_core::schedule::{Schedule, System};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::timeline::Playhead;
use engine_core::world::{Handle, World};
use engine_platform::input::{ActionMap, Button, InputFrame, Key, PadButton, PadSlot};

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

/// Entity flags (the world's flag word); kinds are flag combinations.
pub const PLAYER: u64 = 1 << 0;
pub const SPARK: u64 = 1 << 1;
pub const ENEMY: u64 = 1 << 2;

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

/// One entity: the player, a spark or an enemy, told apart by flags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entity {
    /// Top-left corner.
    pub pos: (f64, f64),
    pub vel: (f64, f64),
    pub size: (f64, f64),
    pub on_ground: bool,
    /// An enemy's patrol range for its x.
    pub patrol: (f64, f64),
}

impl Entity {
    fn new(pos: (f64, f64), size: (f64, f64)) -> Self {
        Entity {
            pos,
            vel: (0.0, 0.0),
            size,
            on_ground: false,
            patrol: (pos.0, pos.0),
        }
    }

    fn overlaps(&self, other: &Entity) -> bool {
        self.pos.0 < other.pos.0 + other.size.0
            && other.pos.0 < self.pos.0 + self.size.0
            && self.pos.1 < other.pos.1 + other.size.1
            && other.pos.1 < self.pos.1 + self.size.1
    }

    fn center(&self) -> (f64, f64) {
        (
            self.pos.0 + self.size.0 / 2.0,
            self.pos.1 + self.size.1 / 2.0,
        )
    }
}

impl StateHash for Entity {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.pos.hash_state(hasher);
        self.vel.hash_state(hasher);
        self.size.hash_state(hasher);
        self.on_ground.hash_state(hasher);
        self.patrol.hash_state(hasher);
    }
}

/// The tile level.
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

    fn at_exit(&self, e: &Entity) -> bool {
        self.exits.iter().any(|&(x, y)| {
            let tile = Entity::new((x as f64 * TILE, y as f64 * TILE), (TILE, TILE));
            e.overlaps(&tile)
        })
    }

    fn bounds(&self) -> Bounds {
        Bounds {
            min: (0.0, 0.0),
            max: (self.width as f64 * TILE, self.height as f64 * TILE),
        }
    }
}

/// Everything that changes during play.
#[derive(Clone, Debug)]
pub struct State {
    pub world: World<Entity>,
    pub player: Handle,
    pub level: Level,
    pub scenes: SceneStack<Sc>,
    pub clock: ScaledClock,
    /// This step's scaled seconds.
    pub dt: f64,
    pub camera: Camera,
    pub collects: Events<Handle>,
    pub hits: Events<Handle>,
    pub sounds: Outbox<Sound>,
    pub score: u32,
    pub lives: u32,
    /// Time since the last hit, while safe.
    pub safe: Option<Playhead>,
    /// The render nodes, kept in step by `render_sync`; not part of the simulation's hash.
    pub render: draw::Render,
}

impl State {
    fn new() -> Self {
        let level = Level::parse(&MAP);
        let mut world = World::new();
        let tile = |(x, y): (usize, usize)| (x as f64 * TILE, y as f64 * TILE);
        let start = tile(level.start);
        // Standing on the floor of the start tile, so a jump on the first step works.
        let mut hero = Entity::new((start.0 + 2.0, start.1 + TILE - PLAYER_SIZE.1), PLAYER_SIZE);
        hero.on_ground = true;
        let player = world.spawn(hero, PLAYER);
        for &spot in &level.sparks {
            let (x, y) = tile(spot);
            world.spawn(Entity::new((x + 4.0, y + 4.0), SPARK_SIZE), SPARK);
        }
        for &spot in &level.enemies {
            let (x, y) = tile(spot);
            let mut enemy = Entity::new((x + 1.0, y + TILE - ENEMY_SIZE.1), ENEMY_SIZE);
            enemy.vel.0 = ENEMY_SPEED;
            enemy.patrol = (enemy.pos.0 - PATROL, enemy.pos.0 + PATROL);
            world.spawn(enemy, ENEMY);
        }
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
        let camera = Camera::new(rig, world.get(player).unwrap().center());
        let mut scenes = SceneStack::new();
        scenes.push(Sc::Play);
        State {
            world,
            player,
            level,
            scenes,
            clock: ScaledClock::new(),
            dt: 0.0,
            camera,
            collects: Events::new(),
            hits: Events::new(),
            sounds: Outbox::default(),
            score: 0,
            lives: 3,
            safe: None,
            render: draw::Render::default(),
        }
    }

    pub fn player(&self) -> &Entity {
        self.world
            .get(self.player)
            .expect("the player is never despawned")
    }

    pub fn player_mut(&mut self) -> &mut Entity {
        self.world
            .get_mut(self.player)
            .expect("the player is never despawned")
    }

    fn of_kind(&self, flags: u64) -> Vec<(Handle, (f64, f64))> {
        self.world
            .iter_matching(flags)
            .map(|(h, e)| (h, e.pos))
            .collect()
    }

    /// Live sparks and their positions.
    pub fn sparks(&self) -> Vec<(Handle, (f64, f64))> {
        self.of_kind(SPARK)
    }

    /// Enemies and their positions.
    pub fn enemies(&self) -> Vec<(Handle, (f64, f64))> {
        self.of_kind(ENEMY)
    }
}

/// The simulation state (the level, sound outbox and director are left out: fixed or outside
/// the simulation).
impl StateHash for State {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.world.hash_state(hasher);
        self.player.hash_state(hasher);
        self.scenes.hash_state(hasher);
        self.clock.hash_state(hasher);
        self.dt.hash_state(hasher);
        self.camera.hash_state(hasher);
        self.collects.hash_state(hasher);
        self.hits.hash_state(hasher);
        self.score.hash_state(hasher);
        self.lives.hash_state(hasher);
        self.safe.is_some().hash_state(hasher);
        if let Some(safe) = &self.safe {
            safe.hash_state(hasher);
        }
    }
}

type Input = InputFrame<Action>;

// ---- play's systems, in order ----

fn clock(s: &mut State, _: &Input) {
    s.dt = s.clock.advance(STEP);
}

fn pause(s: &mut State, input: &Input) {
    // The press that just unpaused (popping the pause scene uncovered play) isn't a new pause.
    let uncovered = s.scenes.current_events().contains(&SceneEvent::Uncovered);
    if input.presses(Action::Pause) > 0 && !uncovered {
        s.scenes.push(Sc::Paused);
        s.sounds.send(Sound::Pause);
    }
}

fn control(s: &mut State, input: &Input) {
    let jump = input.presses(Action::Jump) > 0;
    let run = input.held(Action::Right) as u8 as f64 - input.held(Action::Left) as u8 as f64;
    let p = s.player_mut();
    p.vel.0 = run * RUN_SPEED;
    if jump && p.on_ground {
        p.vel.1 = -JUMP_SPEED;
        p.on_ground = false;
        s.sounds.send(Sound::Jump);
    }
}

/// Moves the player along one axis, stopping it at solid tiles.
fn move_axis(level: &Level, e: &mut Entity, axis: usize, delta: f64) -> bool {
    if delta == 0.0 {
        return false;
    }
    let mut pos = e.pos;
    if axis == 0 {
        pos.0 += delta;
    } else {
        pos.1 += delta;
    }
    if !level.any_solid(pos, e.size) {
        e.pos = pos;
        return false;
    }
    // Stop flush against the tile edge in the direction of travel.
    let (start, size) = if axis == 0 {
        (pos.0, e.size.0)
    } else {
        (pos.1, e.size.1)
    };
    let edge = if delta > 0.0 {
        ((start + size) / TILE).floor() * TILE - size
    } else {
        ((start / TILE).floor() + 1.0) * TILE
    };
    if axis == 0 {
        e.pos.0 = edge;
        e.vel.0 = 0.0;
    } else {
        e.pos.1 = edge;
        e.vel.1 = 0.0;
    }
    true
}

fn physics(s: &mut State, _: &Input) {
    let dt = s.dt;
    let level = s.level.clone();
    let p = s.player_mut();
    p.vel.1 += GRAVITY * dt;
    move_axis(&level, p, 0, p.vel.0 * dt);
    let falling = p.vel.1 > 0.0;
    let hit = move_axis(&level, p, 1, p.vel.1 * dt);
    p.on_ground = hit && falling;
}

fn patrol(s: &mut State, _: &Input) {
    let dt = s.dt;
    for (_, e) in s.world.iter_matching_mut(ENEMY) {
        e.pos.0 += e.vel.0 * dt;
        if e.pos.0 > e.patrol.1 {
            e.pos.0 = e.patrol.1;
            e.vel.0 = -ENEMY_SPEED;
        } else if e.pos.0 < e.patrol.0 {
            e.pos.0 = e.patrol.0;
            e.vel.0 = ENEMY_SPEED;
        }
    }
}

fn touch(s: &mut State, _: &Input) {
    let player = *s.player();
    for (h, e) in s.world.iter_matching(SPARK) {
        if player.overlaps(e) {
            s.collects.send(h);
        }
    }
    if s.safe.is_none() {
        for (h, e) in s.world.iter_matching(ENEMY) {
            if player.overlaps(e) {
                s.hits.send(h);
            }
        }
    }
}

fn collect(s: &mut State, _: &Input) {
    let collected: Vec<Handle> = s.collects.iter().copied().collect();
    for spark in collected {
        if s.world.despawn(spark).is_some() {
            s.score += 1;
            s.sounds.send(Sound::Spark);
        }
    }
}

fn hurt(s: &mut State, _: &Input) {
    // One hit a step, however many enemies touch.
    if s.hits.is_empty() || s.lives == 0 {
        return;
    }
    s.lives -= 1;
    s.clock.hit_stop(HIT_STOP.0, HIT_STOP.1);
    s.safe = Some(Playhead::once());
    s.player_mut().vel.1 = -HURT_HOP;
    s.sounds.send(Sound::Hit);
}

fn goal(s: &mut State, _: &Input) {
    if s.lives == 0 {
        s.scenes.push(Sc::Over);
        s.sounds.send(Sound::Over);
    } else if s.level.at_exit(s.player()) {
        s.scenes.push(Sc::Win);
        s.sounds.send(Sound::Win);
    }
}

fn safety(s: &mut State, _: &Input) {
    if let Some(safe) = &mut s.safe {
        safe.advance(s.dt);
        if safe.total() >= SAFE_TIME {
            s.safe = None;
        }
    }
}

fn camera(s: &mut State, _: &Input) {
    let p = *s.player();
    let target = Target {
        position: p.center(),
        velocity: p.vel,
        facing: if p.vel.0 > 0.0 {
            1.0
        } else if p.vel.0 < 0.0 {
            -1.0
        } else {
            0.0
        },
        grounded: p.on_ground,
        ..Target::at(0.0, 0.0)
    };
    s.camera.update(s.dt, &[target], VIEW);
}

// ---- the pause scene ----

fn unpause(s: &mut State, input: &Input) {
    // The press that opened the pause scene isn't also an unpause.
    let entered = s.scenes.current_events().contains(&SceneEvent::Entered);
    if input.presses(Action::Pause) > 0 && !entered {
        s.scenes.pop();
        s.sounds.send(Sound::Unpause);
    }
}

fn play_schedule() -> Schedule<State, Input> {
    Schedule::builder()
        .queue("collects", |s: &mut State| &mut s.collects)
        .queue("hits", |s: &mut State| &mut s.hits)
        .outbox("sounds")
        .given(&["level"])
        .systems(vec![
            System::new("clock", clock).writes(&["clock", "dt"]),
            System::new("pause", pause)
                .reads(&["scenes"])
                .writes(&["scenes"])
                .sends(&["sounds"]),
            System::new("control", control)
                .writes(&["world"])
                .sends(&["sounds"]),
            System::new("physics", physics)
                .reads(&["dt", "level"])
                .writes(&["world"]),
            System::new("patrol", patrol)
                .reads(&["dt"])
                .writes(&["world"]),
            System::new("touch", touch)
                .reads(&["world", "safe"])
                .sends(&["collects", "hits"]),
            System::new("collect", collect)
                .receives(&["collects"])
                .writes(&["world", "score"])
                .sends(&["sounds"]),
            System::new("hurt", hurt)
                .receives(&["hits"])
                .writes(&["world", "lives", "clock", "safe"])
                .sends(&["sounds"]),
            System::new("goal", goal)
                .reads(&["world", "lives", "level"])
                .writes(&["scenes"])
                .sends(&["sounds"]),
            System::new("safety", safety)
                .reads(&["dt"])
                .writes(&["safe"]),
            System::new("camera", camera)
                .reads(&["world", "dt"])
                .writes(&["camera"]),
            render_sync(),
        ])
        .build()
        .unwrap_or_else(|errors| panic!("play's schedule: {errors:?}"))
}

fn paused_schedule() -> Schedule<State, Input> {
    Schedule::builder()
        .outbox("sounds")
        .given(&["world", "camera", "score", "lives", "safe", "level"])
        .systems(vec![
            System::new("unpause", unpause)
                .reads(&["scenes"])
                .writes(&["scenes"])
                .sends(&["sounds"]),
            render_sync(),
        ])
        .build()
        .unwrap_or_else(|errors| panic!("paused's schedule: {errors:?}"))
}

/// The render sync, last in every scene's schedule (`draw::render_sync`).
fn render_sync() -> System<State, Input> {
    System::new("render_sync", draw::render_sync)
        .reads(&[
            "world", "camera", "scenes", "score", "lives", "safe", "level",
        ])
        .writes(&["render"])
}

/// A scene that only shows the game underneath: the render sync alone.
fn still_schedule(name: &str) -> Schedule<State, Input> {
    Schedule::builder()
        .given(&[
            "world", "camera", "scenes", "score", "lives", "safe", "level",
        ])
        .system(render_sync())
        .build()
        .unwrap_or_else(|errors| panic!("{name}'s schedule: {errors:?}"))
}

/// The game: its state and the director running each scene's systems.
pub struct Sim {
    pub state: State,
    director: Director<State, Input, Sc>,
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

impl Sim {
    pub fn new() -> Self {
        let director = Director::builder(|s: &mut State| &mut s.scenes)
            .scene("play", play_schedule())
            .scene("paused", paused_schedule())
            .scene("win", still_schedule("win"))
            .scene("over", still_schedule("over"))
            .build()
            .unwrap_or_else(|errors| panic!("scenes: {errors:?}"));
        Sim {
            state: State::new(),
            director,
        }
    }

    /// A fresh action map with the game's bindings.
    pub fn bindings() -> ActionMap<Action> {
        let mut map = ActionMap::new();
        bind(&mut map);
        map
    }

    /// One simulation step.
    pub fn step(&mut self, input: &Input) {
        self.director.run(&mut self.state, input);
    }

    /// Every scene's systems and declarations.
    pub fn plan(&self) -> String {
        self.director.plan()
    }
}

impl StateHash for Sim {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.state.hash_state(hasher);
    }
}
