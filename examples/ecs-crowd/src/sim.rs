//! The crowd: rows wandering a field, with a camera moving through them. Everything here runs through
//! Phase 1's ECS: phases, ordered and side-by-side systems, a run condition, rates per band, commands from
//! chunks and the shared LOD system. It's repeatable on any thread count.

use engine_core::math;
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::bundle::ConstShared;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::lod::{Band, LodInput, LodSettings, Rates, update_bands};
use engine_ecs::profile::{Profile, now_ns};
use engine_ecs::query::Query;
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut, Schedule};
use engine_ecs::world::{Threads, World, WorldConfig};
use std::sync::atomic::{AtomicU64, Ordering};

/// How far the field goes from its center, in world units.
pub const HALF_FIELD: (f32, f32) = (690.0, 530.0);
/// The fixed step's rate.
pub const STEP_HZ: u32 = 60;
/// Each band's declared rate, in Hz, with Off never ticking.
pub const DECLARED_HZ: [u32; 4] = [60, 20, 5, 0];
/// Each band's name, nearest first.
pub const BAND_NAMES: [&str; 4] = ["High", "Medium", "Low", "Off"];

/// How the bands are worked out: how often, in steps, and the settings. A pass looks at every row, so it
/// runs four times a second rather than every step.
const LOD_EVERY: u64 = 15;
/// How many times a second the bands are worked out.
pub const LOD_HZ: u64 = STEP_HZ as u64 / LOD_EVERY;
/// How far past a limit a row's score goes before it changes band.
pub const LOD_MARGIN: f32 = 0.10;

macro_rules! hashed {
    ($name:ident { $($field:ident: $kind:ty),+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name {
            $(pub $field: $kind,)+
        }
        impl StateHash for $name {
            fn hash_state(&self, hasher: &mut StateHasher) {
                $(self.$field.hash_state(hasher);)+
            }
        }
    };
}

hashed!(Position { x: f32, y: f32 });
impl Component for Position {}
hashed!(Velocity { x: f32, y: f32 });
impl Component for Velocity {}
hashed!(Walk {
    heading: f32,
    turn: f32,
    speed: f32
});
impl Component for Walk {}
hashed!(Pulse { value: f32 });
impl Component for Pulse {}

/// How much a row matters, which stretches its distance in [`LodInput`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Importance(pub f32);
impl Component for Importance {}
impl StateHash for Importance {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

// Where the camera is and which way it faces. It's what the bands follow.
hashed!(Camera {
    x: f32,
    y: f32,
    facing_x: f32,
    facing_y: f32,
    t: f32
});

/// Counts rows ticked per band, across threads, for the on-screen rates.
#[derive(Debug, Default)]
struct Tally {
    visited: [AtomicU64; 4],
}

/// Rows per band and the rates they're measured at, over the last second of steps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BandReport {
    /// Rows in each band now.
    pub rows: [u32; 4],
    rows_sum: [u64; 4],
    steps: u32,
    /// The last whole second's measured rate, in Hz.
    pub measured_hz: [f64; 4],
}

impl StateHash for BandReport {
    fn hash_state(&self, hasher: &mut StateHasher) {
        for rows in self.rows {
            rows.hash_state(hasher);
        }
    }
}

/// One row to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub band: Band,
}

/// What the renderer reads, gathered in the presentation phase.
#[derive(Debug, Default)]
struct DotList(Vec<Dot>);

/// What a crowd starts from.
#[derive(Clone, Copy, Debug)]
pub struct CrowdConfig {
    pub rows: u32,
    pub seed: u64,
    pub threads: Threads,
    pub deterministic: bool,
}

impl Default for CrowdConfig {
    fn default() -> CrowdConfig {
        CrowdConfig {
            rows: 100_000,
            seed: 11,
            threads: Threads::PerCore,
            deterministic: true,
        }
    }
}

// --- The systems

/// Moves the camera on a slow curve through the field, facing the way it's going.
fn move_camera(mut camera: ResMut<Camera>) {
    let t = camera.t + 1.0 / STEP_HZ as f32;
    let (x, y) = camera_path(t);
    let (ahead_x, ahead_y) = camera_path(t + 0.5);
    let (dx, dy) = (ahead_x - x, ahead_y - y);
    let length = (dx * dx + dy * dy).sqrt().max(1e-3);
    *camera = Camera {
        x,
        y,
        facing_x: dx / length,
        facing_y: dy / length,
        t,
    };
}

/// `engine_core::math`'s sine and cosine, since `std`'s differ between native and the web.
fn sin(x: f32) -> f32 {
    math::sin(f64::from(x)) as f32
}

fn cos(x: f32) -> f32 {
    math::cos(f64::from(x)) as f32
}

fn camera_path(t: f32) -> (f32, f32) {
    (
        sin(t * 0.31) * HALF_FIELD.0 * 0.8,
        cos(t * 0.47) * HALF_FIELD.1 * 0.8,
    )
}

/// Writes each row's distance and whether it's in front of the camera, which the LOD system reads.
fn aim_lod(mut rows: Query<(&Position, &Importance, &mut LodInput)>, camera: Res<Camera>) {
    rows.par_for_each_chunk(|mut chunk| {
        for (position, importance, input) in chunk.iter_mut() {
            let (dx, dy) = (position.x - camera.x, position.y - camera.y);
            let distance = (dx * dx + dy * dy).sqrt();
            *input = LodInput {
                distance,
                // Nearby rows count as seen whichever way it faces, as a player would hear them.
                visible: dx * camera.facing_x + dy * camera.facing_y > -0.3 * distance
                    || distance < 60.0,
                importance: importance.0,
            };
        }
    });
}

/// Turns each row, at its band's rate. It's the heaviest work per row, on purpose.
fn wander(mut rows: Query<(&mut Walk, &mut Velocity)>) {
    rows.par_for_each_chunk(|mut chunk| {
        let elapsed = chunk.elapsed_steps() as f32;
        for (walk, velocity) in chunk.iter_mut() {
            walk.heading += walk.turn * elapsed;
            velocity.x = cos(walk.heading) * walk.speed;
            velocity.y = sin(walk.heading) * walk.speed;
        }
    });
}

/// Beats each row's pulse. It shares no data with [`wander`], so the two run side by side.
fn beat(mut rows: Query<&mut Pulse>) {
    rows.par_for_each_chunk(|mut chunk| {
        let elapsed = chunk.elapsed_steps() as f32;
        for pulse in chunk.iter_mut() {
            pulse.value = sin(pulse.value + 0.05 * elapsed) * 0.5 + pulse.value * 0.5;
        }
    });
}

/// Moves each row at its band's rate, covering as many steps as it skipped, and counts what it ticked.
fn integrate(mut rows: Query<(&mut Position, &Velocity)>, tally: Res<Tally>) {
    rows.par_for_each_chunk(|mut chunk| {
        let elapsed = chunk.elapsed_steps() as f32;
        if let Some(band) = chunk.band() {
            tally.visited[band as usize].fetch_add(chunk.len() as u64, Ordering::Relaxed);
        }
        for (position, velocity) in chunk.iter_mut() {
            position.x += velocity.x * elapsed;
            position.y += velocity.y * elapsed;
        }
    });
}

/// Keeps rows on the field, turning them back at its edge.
fn walls(mut rows: Query<(&mut Position, &mut Walk)>) {
    rows.par_for_each_chunk(|mut chunk| {
        for (position, walk) in chunk.iter_mut() {
            let (w, h) = HALF_FIELD;
            if position.x.abs() > w || position.y.abs() > h {
                position.x = position.x.clamp(-w, w);
                position.y = position.y.clamp(-h, h);
                walk.heading += std::f32::consts::PI;
            }
        }
    });
}

/// Counts rows per band and works out each band's measured rate, once a second.
fn report_bands(mut rows: Query<Entity>, tally: Res<Tally>, mut report: ResMut<BandReport>) {
    let mut counts = [0u32; 4];
    rows.for_each_chunk(|chunk| {
        if let Some(band) = chunk.band() {
            counts[band as usize] += chunk.len() as u32;
        }
    });
    report.rows = counts;
    for (sum, rows) in report.rows_sum.iter_mut().zip(counts) {
        *sum += u64::from(rows);
    }
    report.steps += 1;
    if report.steps == STEP_HZ {
        for band in 0..4 {
            let visited = tally.visited[band].swap(0, Ordering::Relaxed);
            let rows = report.rows_sum[band] as f64 / f64::from(STEP_HZ);
            report.measured_hz[band] = if rows > 0.0 {
                visited as f64 / rows
            } else {
                0.0
            };
            report.rows_sum[band] = 0;
        }
        report.steps = 0;
    }
}

/// Gathers what the renderer needs, in the frame's presentation phase.
fn gather_dots(mut rows: Query<&Position>, mut dots: ResMut<DotList>) {
    let list = &mut dots.0;
    list.clear();
    rows.for_each_chunk(|mut chunk| {
        let band = chunk.band().unwrap_or(Band::High);
        for position in chunk.iter_mut() {
            list.push(Dot {
                x: position.x,
                y: position.y,
                band,
            });
        }
    });
}

/// Whether this step runs a LOD pass. The first step does, so every row has a band from the start.
fn lod_is_due(step: Res<LodClock>) -> bool {
    step.0.is_multiple_of(LOD_EVERY)
}

/// Counts steps for [`lod_is_due`], which runs before the world's own count moves on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct LodClock(u64);
impl StateHash for LodClock {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

fn tick_lod_clock(mut clock: ResMut<LodClock>) {
    clock.0 += 1;
}

/// The crowd's world and its phases.
pub struct Crowd {
    world: World,
    phases: Phases,
    step_began_ns: u64,
}

impl std::fmt::Debug for Crowd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Crowd").finish_non_exhaustive()
    }
}

impl Crowd {
    pub fn new(config: CrowdConfig) -> Crowd {
        let mut world = World::with_config(WorldConfig {
            threads: config.threads,
            deterministic: config.deterministic,
            step_hz: STEP_HZ,
            profile: true,
            ..WorldConfig::default()
        })
        .expect("the crowd's settings are valid");
        world.register_hashed::<Position>();
        world.register_hashed::<Velocity>();
        world.register_hashed::<Walk>();
        world.register_hashed::<Pulse>();
        world.register_hashed::<Importance>();
        world.register_hashed::<LodInput>();
        world.register_hashed_const_shared::<Band>();
        world.register_hashed_resource::<Camera>();
        world.register_hashed_resource::<LodClock>();
        world.register_hashed_resource::<BandReport>();
        world.register_hashed_resource::<LodSettings>();
        world.insert_resource(Camera {
            x: 0.0,
            y: HALF_FIELD.1 * 0.8,
            facing_x: 1.0,
            facing_y: 0.0,
            t: 0.0,
        });
        world.insert_resource(LodClock::default());
        world.insert_resource(Tally::default());
        world.insert_resource(BandReport::default());
        world.insert_resource(DotList::default());
        world.insert_resource(LodSettings {
            limits: [170.0, 420.0, 760.0],
            max_counts: [9_000, 34_000, u32::MAX],
            invisible_drop: 1,
            margin: LOD_MARGIN,
        });
        let mut rng = Pcg32::new(config.seed, 3);
        let unit = |rng: &mut Pcg32| rng.next_u32() as f32 / u32::MAX as f32;
        let (w, h) = HALF_FIELD;
        for _ in 0..config.rows {
            let x = (unit(&mut rng) * 2.0 - 1.0) * w;
            let y = (unit(&mut rng) * 2.0 - 1.0) * h;
            // One row in a hundred matters more, so it stays in a nearer band for longer.
            let importance = if rng.next_u32().is_multiple_of(100) {
                3.0
            } else {
                1.0
            };
            world.spawn((
                Position { x, y },
                Velocity { x: 0.0, y: 0.0 },
                Walk {
                    heading: unit(&mut rng) * std::f32::consts::TAU,
                    turn: (unit(&mut rng) - 0.5) * 0.04,
                    speed: 0.15 + unit(&mut rng) * 0.5,
                },
                Pulse {
                    value: unit(&mut rng),
                },
                Importance(importance),
                LodInput {
                    distance: 0.0,
                    visible: true,
                    importance,
                },
                ConstShared::new(Band::Off),
            ));
        }
        let rates = Rates::hz(DECLARED_HZ[0], DECLARED_HZ[1], DECLARED_HZ[2]);
        let mut phases = Phases::new();
        phases.add(Phase::Input, move_camera);
        phases.add(Phase::PrePhysics, aim_lod);
        phases.add(
            Phase::PrePhysics,
            update_bands.after("aim_lod").run_if(lod_is_due),
        );
        phases.add(Phase::Physics, wander.tick_rates(rates));
        phases.add(Phase::Physics, beat.tick_rates(rates));
        phases.add(Phase::Physics, integrate.tick_rates(rates).after("wander"));
        phases.add(Phase::PostPhysics, walls);
        phases.add(Phase::PostPhysics, report_bands);
        phases.add(Phase::PostPhysics, tick_lod_clock);
        phases.add(Phase::Presentation, gather_dots);
        phases
            .build(&mut world)
            .expect("the crowd's schedule is valid");
        Crowd {
            world,
            phases,
            step_began_ns: 0,
        }
    }

    /// Runs one fixed step.
    pub fn step(&mut self) {
        self.step_began_ns = now_ns();
        self.phases.run_step(&mut self.world);
    }

    /// Runs one frame's phases.
    pub fn frame(&mut self) {
        self.phases.run_frame(&mut self.world);
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn step_number(&self) -> u64 {
        self.world.step()
    }

    /// When the last step began, for placing its systems on a timeline.
    pub fn step_began_ns(&self) -> u64 {
        self.step_began_ns
    }

    pub fn hash(&self) -> u64 {
        self.world.state_hash()
    }

    pub fn lints(&self) -> Vec<String> {
        self.world.lints()
    }

    pub fn camera(&self) -> Camera {
        *self.world.resource::<Camera>().expect("set when made")
    }

    pub fn settings(&self) -> LodSettings {
        *self.world.resource::<LodSettings>().expect("set when made")
    }

    pub fn band_rows(&self) -> [u32; 4] {
        self.world
            .resource::<BandReport>()
            .expect("set when made")
            .rows
    }

    /// Each band's rate over the last whole second, in Hz.
    pub fn measured_hz(&self) -> [f64; 4] {
        self.world
            .resource::<BandReport>()
            .expect("set when made")
            .measured_hz
    }

    /// Rows that have changed band so far: each is a command the shared LOD system recorded.
    pub fn band_changes(&self) -> u64 {
        self.profile()
            .systems
            .iter()
            .find(|system| system.name == "update_bands")
            .map_or(0, |system| system.commands)
    }

    /// What the last frame gathered to draw.
    pub fn dots(&self) -> &[Dot] {
        &self.world.resource::<DotList>().expect("set when made").0
    }

    pub fn describe(&self) -> String {
        self.phases.describe(&self.world)
    }

    pub fn profile(&self) -> Profile {
        self.phases.profile(&self.world)
    }
}

/// Seeds a conflict and returns what the schedule's build says: a second system writing what [`wander`]
/// writes, with no order between them.
pub fn seeded_conflict() -> String {
    fn wander_again(_: Query<&mut Velocity>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(wander);
    schedule.add(wander_again);
    match schedule.build(&mut world) {
        Ok(()) => "the conflict wasn't caught".to_owned(),
        Err(errors) => errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    }
}
