//! Scripted input: drive an [`ActionMap`] with host events step by step, without a window.

use engine_platform::input::{ActionMap, InputEvent, InputFrame};

/// Applies each step's events to `map` in order, then takes that step's frame. Returns one
/// frame per step; `map` keeps its state afterwards.
pub fn run_script<A: Copy + Ord>(
    map: &mut ActionMap<A>,
    steps: &[&[InputEvent]],
) -> Vec<InputFrame<A>> {
    steps
        .iter()
        .map(|events| {
            for &event in events.iter() {
                map.handle(event);
            }
            map.take_step()
        })
        .collect()
}
