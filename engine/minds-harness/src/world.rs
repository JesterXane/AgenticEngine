//! The world a run plays: one built from a game's documents (`engine_minds::setup`), with its
//! schedule and a clock that says how long a game-day is and how much game time a step is.
//!
//! Decided Nov 13 (`DECISIONS.md`, "Living Minds Phase 1 step 2" and "step 2a"): the harness
//! plays any game's documents, first the Phase 0 showcase's village; for that village a
//! game-day is one game hour and a step a sixth of a game second.

use std::fmt;

use engine_ecs::schedule::Schedule;
use engine_ecs::world::World;
use engine_minds::entropy::EntropySource;
use engine_minds::feelings::GameTime;
use engine_minds::setup::{
    Built, Loaded, Mind, SetupError, WorldSettings, add_chance_events, add_systems,
};

use crate::runner::Playthrough;

/// How a harness world keeps time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    /// Game seconds in a game-day.
    pub day_seconds: u32,
    /// Steps in a game second. The world's systems run once a step, so more steps follow the
    /// game's own stepping more closely and take longer.
    pub steps_a_second: u32,
}

impl Default for Clock {
    /// The owner's choices for the showcase village (Nov 13): a game-day is one game hour, and
    /// a step is a sixth of a game second.
    fn default() -> Self {
        Clock {
            day_seconds: 3600,
            steps_a_second: 6,
        }
    }
}

impl Clock {
    /// Steps in a game-day.
    pub fn steps_a_day(&self) -> u64 {
        u64::from(self.day_seconds) * u64::from(self.steps_a_second)
    }
}

/// Why a world wasn't made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorldError {
    /// The clock has no day or no steps. The text says which.
    Clock(String),
    /// The world couldn't be built from the documents.
    Setup(SetupError),
    /// The systems don't make a schedule. The text lists why.
    Schedule(String),
}

impl fmt::Display for WorldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorldError::Clock(why) => write!(f, "the clock can't keep time: {why}"),
            WorldError::Setup(error) => write!(f, "{error}"),
            WorldError::Schedule(why) => write!(f, "the systems don't make a schedule: {why}"),
        }
    }
}

impl std::error::Error for WorldError {}

/// One world of Living Minds, headless, with nobody playing: what a run of the harness plays.
pub struct MindsWorld {
    world: World,
    schedule: Schedule,
    minds: Vec<Mind>,
    clock: Clock,
    steps: u64,
}

impl MindsWorld {
    /// A world built from `loaded` at game time 0, with `entropy` as its entropy, in which the
    /// events document's chance events happen. It is built
    /// with the default [`WorldSettings`], on one thread: a batch's threads each play whole
    /// runs.
    pub fn new(
        loaded: &Loaded,
        entropy: impl EntropySource,
        clock: Clock,
    ) -> Result<MindsWorld, WorldError> {
        if clock.day_seconds == 0 {
            return Err(WorldError::Clock("a game-day of no seconds".into()));
        }
        if clock.steps_a_second == 0 {
            return Err(WorldError::Clock("no steps in a game second".into()));
        }
        let Built { mut world, minds } = loaded
            .build(entropy, &WorldSettings::default())
            .map_err(WorldError::Setup)?;
        let mut schedule = Schedule::new();
        add_systems(&mut schedule);
        // The events document's chance events happen in a harness world (decided Nov 13).
        add_chance_events(&mut schedule);
        schedule
            .build(&mut world)
            .map_err(|problems| WorldError::Schedule(format!("{problems:?}")))?;
        Ok(MindsWorld {
            world,
            schedule,
            minds,
            clock,
            steps: 0,
        })
    }

    /// One step: game time moves on by the clock's step and every system runs.
    pub fn step(&mut self) {
        self.steps += 1;
        let seconds = self.seconds();
        if let Some(time) = self.world.resource_mut::<GameTime>() {
            time.seconds = seconds;
        }
        self.schedule.run(&mut self.world);
    }

    /// Steps taken so far.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// Game time so far, in seconds.
    pub fn seconds(&self) -> f64 {
        self.steps as f64 / f64::from(self.clock.steps_a_second)
    }

    /// The clock it keeps.
    pub fn clock(&self) -> Clock {
        self.clock
    }

    /// Its minds, in the order they were built.
    pub fn minds(&self) -> &[Mind] {
        &self.minds
    }

    /// The world, to read.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The world, to change: what a bot player or a test does to it.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }
}

impl Playthrough for MindsWorld {
    fn play_day(&mut self) {
        for _ in 0..self.clock.steps_a_day() {
            self.step();
        }
    }
}
