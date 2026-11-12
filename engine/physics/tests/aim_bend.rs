//! M10 shot bending (steps 5 and 6 of `docs/design/g-aim-assist.md`; `DECISIONS.md`,
//! 2026-11-12, "Track G, M10 aim assist": every shot flies, so bending chooses the launch
//! velocity, used only within the bend cone of the player's aim; Q5: solved so its arc meets
//! the target allowing for drop, drag, wind and lead, always the low arc).
//!
//! Step 5, straight: the launch turns toward the target's point within the cone, keeping its
//! speed; outside the cone it is unchanged, bit for bit. Bending comes before spread, so
//! pellets spread round the bent aim.
//!
//! Written before the code; not run yet.

use engine_core::math::{atan2, cos, sin};
use engine_core::rng::Pcg32;
use engine_core::vec::{Vec2, Vec3};
use engine_physics::{
    BendTarget, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileKind, Solids, Spread,
    Struck, Zone, aim_axes, bend_shot,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GAME: u32 = 1 << 0;
const WALLS: u32 = 1 << 1;
const DT: f64 = 1.0 / 60.0;
const NO_WIND: Vec2 = Vec2::ZERO;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn angle(a: Vec3, b: Vec3) -> f64 {
    atan2(a.cross(b).length(), a.dot(b))
}

/// Nothing pulls it down or slows it: it flies straight.
fn bolt() -> ProjectileKind {
    ProjectileKind {
        gravity: Vec3::ZERO,
        drag: 0.0,
        half: 0.05,
        pierce: 0,
        solid_mask: WALLS,
        target_mask: GAME,
    }
}

/// Along +y, turned `yaw` to the right and `rise` up, at `speed`.
fn aimed(yaw: f64, rise: f64, speed: f64) -> Vec3 {
    v(sin(yaw) * cos(rise), cos(yaw) * cos(rise), sin(rise)) * speed
}

fn bits(a: Vec3) -> [u64; 3] {
    [a.x.to_bits(), a.y.to_bits(), a.z.to_bits()]
}

const EYE: Vec3 = Vec3::new(0.0, 0.0, 1.6);

#[test]
fn a_still_target_is_made_with_no_velocity() {
    let t = BendTarget::still(v(1.0, 2.0, 3.0));
    assert_eq!(t.point, v(1.0, 2.0, 3.0));
    assert_eq!(t.velocity, Vec3::ZERO);
}

#[test]
fn inside_the_cone_the_shot_turns_onto_the_target() {
    let target = BendTarget::still(v(0.0, 30.0, 1.6));
    // Aimed 0.02 rad right of it, with a cone of 0.05.
    let launch = aimed(0.02, 0.0, 60.0);
    let bend = bend_shot(&bolt(), EYE, launch, NO_WIND, &target, 0.05);
    assert!(bend.bent);
    assert!(angle(bend.velocity, target.point - EYE) < 1e-9, "{bend:?}");
    assert!(
        (bend.velocity.length() - 60.0).abs() < 1e-9,
        "the speed is kept"
    );
    let flight = bend.flight.expect("a flight time");
    assert!(
        (flight - 0.5).abs() < 1e-9,
        "30 units at 60 a second: {flight}"
    );
}

#[test]
fn outside_the_cone_or_with_none_the_shot_is_unchanged_bit_for_bit() {
    let target = BendTarget::still(v(0.0, 30.0, 1.6));
    let launch = aimed(0.08, 0.01, 60.0);
    for cone in [0.05, 0.0, -1.0, f64::NAN] {
        let bend = bend_shot(&bolt(), EYE, launch, NO_WIND, &target, cone);
        assert!(!bend.bent, "{cone}");
        assert_eq!(bits(bend.velocity), bits(launch), "{cone}");
        assert_eq!(bend.flight, None);
    }
    // Aimed straight at it with a cone of 0: still unchanged, not "bent" onto itself.
    let straight = (target.point - EYE).normalized_or_zero() * 60.0;
    let bend = bend_shot(&bolt(), EYE, straight, NO_WIND, &target, 0.0);
    assert!(!bend.bent);
    assert_eq!(bits(bend.velocity), bits(straight));
}

#[test]
fn a_target_behind_or_at_the_muzzle_is_not_bent_toward() {
    let launch = aimed(0.0, 0.0, 60.0);
    for point in [EYE, v(0.0, -30.0, 1.6)] {
        let bend = bend_shot(
            &bolt(),
            EYE,
            launch,
            NO_WIND,
            &BendTarget::still(point),
            3.0,
        );
        assert!(!bend.bent, "{point:?}");
        assert_eq!(bits(bend.velocity), bits(launch));
    }
    // And a shot with no speed is left alone.
    let bend = bend_shot(
        &bolt(),
        EYE,
        Vec3::ZERO,
        NO_WIND,
        &BendTarget::still(v(0.0, 30.0, 1.6)),
        3.0,
    );
    assert!(!bend.bent);
}

#[test]
fn bending_never_turns_the_shot_by_more_than_the_cone() {
    let mut rng = Pcg32::new(5, 2);
    for case in 0..2_000 {
        let target = BendTarget::still(v(
            rng.range_f64(-10.0, 10.0),
            rng.range_f64(5.0, 80.0),
            rng.range_f64(-2.0, 6.0),
        ));
        let launch = aimed(
            rng.range_f64(-0.4, 0.4),
            rng.range_f64(-0.2, 0.2),
            rng.range_f64(20.0, 300.0),
        );
        let cone = rng.range_f64(0.0, 0.2);
        let bend = bend_shot(&bolt(), EYE, launch, NO_WIND, &target, cone);
        let turned = angle(bend.velocity, launch);
        if bend.bent {
            assert!(turned <= cone + 1e-12, "case {case}: {turned} > {cone}");
        } else {
            assert_eq!(bits(bend.velocity), bits(launch), "case {case}");
            assert!(
                angle(target.point - EYE, launch) > cone - 1e-9,
                "case {case}"
            );
        }
    }
}

#[test]
fn pellets_spread_round_the_bent_aim() {
    let target = BendTarget::still(v(0.0, 30.0, 1.6));
    let launch = aimed(0.03, 0.0, 400.0);
    let bend = bend_shot(&bolt(), EYE, launch, NO_WIND, &target, 0.05);
    assert!(bend.bent);
    let forward = bend.velocity.normalized_or_zero();
    let (right, up) = aim_axes(forward);
    let spread = Spread::disc(9, 0.5, 0.03).with_centre_pellet();
    let centre = spread.direction(forward, right, up, 1, 0, 77);
    assert!(
        angle(centre, target.point - EYE) < 1e-9,
        "the centre pellet flies at it"
    );
    for pellet in 1..spread.pellets() {
        let d = spread.direction(forward, right, up, 1, pellet, 77);
        assert!(angle(d, forward) <= 0.03 + 1e-12, "pellet {pellet}");
    }
}

fn deer_shape() -> HurtShape {
    HurtShape::new(vec![Zone {
        name: "body",
        min: Vec2::new(-0.6, 0.6),
        max: Vec2::new(0.6, 1.6),
        multiplier: 1.0,
        priority: 0,
    }])
}

/// Flies a shot for up to three seconds against one deer whose anchor moves at `velocity`
/// from `anchor`, and says whether it hit.
fn hits_deer(
    kind: &ProjectileKind,
    launch: Vec3,
    wind: Vec2,
    anchor: Vec3,
    velocity: Vec3,
) -> bool {
    let shape = deer_shape();
    let solids = Solids::new(Vec::new(), None, 16);
    let mut shot: Projectile<u32> = Projectile::launch(kind, EYE, launch, wind);
    for step in 0..180 {
        let now = anchor + velocity * ((step + 1) as f64 * DT);
        let before = anchor + velocity * (step as f64 * DT);
        let card = HurtCard::facing(now, before, Vec2::new(0.0, 1.0), 0.3);
        let target = HurtTarget {
            key: 1,
            layer: GAME,
            card,
            shape: &shape,
            pose: None,
        };
        let hits = shot.step(0, kind, DT, wind, &solids, [target]);
        if hits
            .iter()
            .any(|h| matches!(h.what, Struck::Target { key: 1, .. }))
        {
            return true;
        }
        if shot.stopped {
            return false;
        }
    }
    false
}

#[test]
fn a_bent_bolt_hits_the_deer_that_an_unbent_one_misses() {
    // A deer 30 units off; its body's middle is 1.1 up from its feet.
    let anchor = v(0.0, 30.0, 0.0);
    let target = BendTarget::still(anchor + v(0.0, 0.0, 1.1));
    let launch = aimed(0.04, -0.01, 60.0);
    assert!(
        !hits_deer(&bolt(), launch, NO_WIND, anchor, Vec3::ZERO),
        "aimed past it"
    );
    let bend = bend_shot(&bolt(), EYE, launch, NO_WIND, &target, 0.06);
    assert!(bend.bent);
    assert!(hits_deer(
        &bolt(),
        bend.velocity,
        NO_WIND,
        anchor,
        Vec3::ZERO
    ));
}
