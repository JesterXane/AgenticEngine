//! A slide down a slope too steep to stand on gathers speed (lanternfold's tuning: "on a slope over
//! 30 degrees it slides down it, gathering slide_accel to at most slide_max"). Found while making
//! track C's demo: on a steep ground line the body left the slope every other step, air control
//! braked it with the stick released, and the slide began again from nothing, creeping at about
//! 40 a second.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, GroundLine, SolidBox, Solids};
use engine_platformer::{Controls, Motion, Powers, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;

#[test]
fn a_body_on_a_steep_slope_slides_faster_and_faster_with_the_stick_released() {
    let t = read_tuning(include_str!("data/movement.toml")).unwrap();
    // A ledge at y 500, then a slope down to the right at 48° (10 down for 9 across).
    let solids = Solids::new(
        vec![SolidBox {
            aabb: Aabb::new(IVec2::new(-2000, 1000), IVec2::new(8000, 1000)),
            layer: 1,
            height: None,
        }],
        None,
        64,
    )
    .with_lines(vec![GroundLine::new(
        vec![
            IVec2::new(-400, 500),
            IVec2::new(0, 500),
            IVec2::new(450, 1000),
        ],
        1,
    )]);
    // Standing on the slope's top, just past the ledge, the stick released.
    let mut actor = Actor::new(IVec2::new(7, 387), IVec2::new(56, 120), 1, u32::MAX);
    let mut motion = Motion::new();
    let (start, mut sliding) = (actor.pos, 0);
    for _ in 0..20 {
        motion.step(
            &mut actor,
            &Controls::default(),
            Powers::default(),
            &t,
            &solids,
            DT,
        );
        sliding += usize::from(motion.sliding.is_some());
    }
    let speed = (motion.vel.0 * motion.vel.0 + motion.vel.1 * motion.vel.1).sqrt();
    // 2600 a second each second: about 870 after a third of a second, held to 900.
    assert!(speed > 600.0, "it gathered speed: {speed}");
    assert!(
        sliding >= 18,
        "it stayed on the slope: {sliding} of 20 steps"
    );
    assert!(
        actor.pos.y - start.y > 100,
        "it slid down: {:?} to {:?}",
        start,
        actor.pos
    );
}
