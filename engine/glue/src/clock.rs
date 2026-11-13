//! The step's number and length, as resources systems can read.

use engine_ecs::world::World;

/// The step being run, as [`World::step`] counts it: 0 on the first. `SystemParam` is sealed, so a
/// system can't read the world's count; [`step_now`] copies it. Not saved and not hashed: it's
/// set again at the start of every step. A schedule checks its resources when it is built, so insert
/// `StepNow::default()` before building one that reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepNow(pub u32);

/// The fixed step's length in seconds, which the game inserts (as the sample game's `Dt`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedDt(pub f64);

/// The name [`step_now`] is added under, for other systems to order after.
pub const STEP_NOW: &str = "step_now";

/// An exclusive system for the start of `Phase::Input`: sets [`StepNow`] from the world's step
/// count. Add it with `phases.add_exclusive(Phase::Input, STEP_NOW, step_now)`. Panics past
/// `u32::MAX` steps (about 2.3 years at 60 steps a second).
pub fn step_now(world: &mut World) {
    let step = u32::try_from(world.step()).expect("the step count passed u32::MAX");
    world.insert_resource(StepNow(step));
}
