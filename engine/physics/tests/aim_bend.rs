//! M10 shot bending (steps 5 and 6 of `docs/design/g-aim-assist.md`; `DECISIONS.md`,
//! 2026-11-12, "Track G, M10 aim assist": every shot flies, so bending chooses the launch
//! velocity, used only within the bend cone of the player's aim; Q5: solved so its arc meets
//! the target allowing for drop, drag, wind and lead, always the low arc).
//!
//! Step 5, straight: the launch turns toward the target's point within the cone, keeping its
//! speed; outside the cone it is unchanged, bit for bit. Bending comes before spread, so
//! pellets spread round the bent aim.
//!
//! Step 6, on arcs: the launch is solved for drop, drag, the firing step's wind and lead, the
//! low arc always, by a fixed number of steps; out of reach the shot is unchanged.
//!
//! Written before the code; not run yet.

use engine_core::math::{atan2, cos, sin};
use engine_core::rng::Pcg32;
use engine_core::vec::{Vec2, Vec3};
use engine_physics::{
    BendTarget, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileKind, Solids, Spread,
    Struck, Trajectory, Zone, aim_axes, bend_shot, card_velocity,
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

// Step 6: bending on arcs. The launch is solved so the arc meets the target, allowing for
// drop, drag, the firing step's wind and lead, and is used only inside the cone; always the
// low arc (Q5, the owner's answer).

const G: f64 = 9.8;

/// An arrow that drops and, with `drag`, slows and drifts in the wind.
fn arrow(drag: f64) -> ProjectileKind {
    ProjectileKind {
        gravity: v(0.0, 0.0, 0.0 - G),
        drag,
        ..bolt()
    }
}

fn air(wind: Vec2) -> Vec3 {
    Vec3::from_plane(wind, 0.0)
}

/// Where a shot of `kind` launched at `launch` in steady `wind` is after `t` seconds.
fn flown(kind: &ProjectileKind, launch: Vec3, wind: Vec2, t: f64) -> Vec3 {
    Trajectory::with_drag(EYE, launch, kind.gravity, kind.drag, air(wind)).position(t)
}

#[test]
fn a_dropping_arrow_is_solved_to_meet_a_still_target() {
    let target = BendTarget::still(v(3.0, 40.0, 1.0));
    let launch = aimed(0.07, 0.0, 50.0);
    let bend = bend_shot(&arrow(0.0), EYE, launch, NO_WIND, &target, 0.2);
    assert!(bend.bent, "{bend:?}");
    let t = bend.flight.unwrap();
    let miss = (flown(&arrow(0.0), bend.velocity, NO_WIND, t) - target.point).length();
    assert!(miss < 1e-9, "missed by {miss}");
    assert!(
        (bend.velocity.length() - 50.0).abs() < 1e-9,
        "the speed is kept"
    );
    // It aims above the target, to allow for the drop.
    assert!(bend.velocity.z / bend.velocity.length() > (target.point - EYE).normalized_or_zero().z);
}

#[test]
fn drag_and_a_steady_wind_are_allowed_for() {
    let target = BendTarget::still(v(-2.0, 45.0, 1.2));
    let wind = Vec2::new(6.0, -1.0);
    let kind = arrow(0.4);
    let launch = aimed(-0.04, 0.05, 55.0);
    let bend = bend_shot(&kind, EYE, launch, wind, &target, 0.25);
    assert!(bend.bent, "{bend:?}");
    let t = bend.flight.unwrap();
    let miss = (flown(&kind, bend.velocity, wind, t) - target.point).length();
    assert!(
        miss < 1e-6,
        "in the wind it was solved for, missed by {miss}"
    );
    assert!((bend.velocity.length() - 55.0).abs() < 1e-6);
    // The same launch in still air lands elsewhere: the wind was part of the solve.
    let still = (flown(&kind, bend.velocity, NO_WIND, t) - target.point).length();
    assert!(still > 0.1, "still air: {still}");
    // And the solve in still air is a different launch.
    let calm = bend_shot(&kind, EYE, launch, NO_WIND, &target, 0.25);
    assert!(calm.bent);
    assert!((calm.velocity - bend.velocity).length() > 1e-3);
}

#[test]
fn a_moving_target_is_led() {
    // A deer 40 units off running right at 8 units a second.
    let target = BendTarget {
        point: v(0.0, 40.0, 1.1),
        velocity: v(8.0, 0.0, 0.0),
    };
    let kind = arrow(0.2);
    let wind = Vec2::new(-2.0, 0.0);
    let launch = aimed(0.0, 0.0, 50.0);
    let bend = bend_shot(&kind, EYE, launch, wind, &target, 0.3);
    assert!(bend.bent, "{bend:?}");
    let t = bend.flight.unwrap();
    let there = target.point + target.velocity * t;
    let miss = (flown(&kind, bend.velocity, wind, t) - there).length();
    assert!(miss < 1e-6, "missed where it will be by {miss}");
    assert!(bend.velocity.x > 0.0, "aimed ahead of it");
}

#[test]
fn it_is_always_the_low_arc() {
    // Drag-free and level: range R at speed s has two elevations, the low one
    // asin(g R / s^2) / 2 with flight R / (s cos θ).
    let origin_level = v(0.0, 60.0, EYE.z);
    let target = BendTarget::still(origin_level);
    let speed = 30.0;
    let low = 0.5 * engine_core::math::asin(G * 60.0 / (speed * speed));
    let launch = aimed(0.0, low + 0.1, speed);
    let bend = bend_shot(&arrow(0.0), EYE, launch, NO_WIND, &target, 0.5);
    assert!(bend.bent, "{bend:?}");
    let t = bend.flight.unwrap();
    let want = 60.0 / (speed * cos(low));
    assert!((t - want).abs() < 1e-9, "flight {t}, the low arc's {want}");
    let rise = atan2(bend.velocity.z, bend.velocity.xy().length());
    assert!(
        (rise - low).abs() < 1e-9,
        "elevation {rise}, the low arc's {low}"
    );
    // Aimed near the high arc, the low arc is too far off for the cone, and the high arc is
    // never used: the shot is unchanged.
    let high = std::f64::consts::FRAC_PI_2 - low;
    let near_high = aimed(0.0, high - 0.05, speed);
    let bend = bend_shot(&arrow(0.0), EYE, near_high, NO_WIND, &target, 0.2);
    assert!(
        !bend.bent,
        "the low arc is too far from an aim near the high one"
    );
    assert_eq!(bits(bend.velocity), bits(near_high));
}

#[test]
fn out_of_reach_the_shot_is_unchanged() {
    // At 20 units a second a drag-free arrow reaches at most 20^2 / 9.8, about 41 units.
    let target = BendTarget::still(v(0.0, 60.0, EYE.z));
    let launch = aimed(0.0, 0.7, 20.0);
    let bend = bend_shot(&arrow(0.0), EYE, launch, NO_WIND, &target, 1.0);
    assert!(!bend.bent);
    assert_eq!(bits(bend.velocity), bits(launch));
    // Drag shortens the reach too: at 50 a second with drag 2, about 25 units at most.
    let target = BendTarget::still(v(0.0, 40.0, EYE.z));
    let launch = aimed(0.0, 0.5, 50.0);
    let bend = bend_shot(&arrow(2.0), EYE, launch, NO_WIND, &target, 1.0);
    assert!(!bend.bent);
    assert_eq!(bits(bend.velocity), bits(launch));
}

#[test]
fn the_solve_is_the_same_every_time() {
    let target = BendTarget {
        point: v(1.5, 35.0, 0.8),
        velocity: v(-3.0, 1.0, 0.0),
    };
    let kind = arrow(0.3);
    let launch = aimed(0.05, 0.02, 45.0);
    let wind = Vec2::new(1.0, 4.0);
    let a = bend_shot(&kind, EYE, launch, wind, &target, 0.3);
    let b = bend_shot(&kind, EYE, launch, wind, &target, 0.3);
    assert!(a.bent);
    assert_eq!(bits(a.velocity), bits(b.velocity));
    assert_eq!(a.flight.map(f64::to_bits), b.flight.map(f64::to_bits));
}

#[test]
fn a_cards_velocity_is_its_move_over_the_step() {
    let card = HurtCard::facing(
        v(3.0, 10.0, 0.0),
        v(2.0, 10.5, 0.0),
        Vec2::new(0.0, 1.0),
        0.3,
    );
    let got = card_velocity(&card, 0.5);
    assert_eq!(got, v(2.0, -1.0, 0.0));
    assert_eq!(card_velocity(&card, 0.0), Vec3::ZERO, "no time, no speed");
}

#[test]
fn a_bent_arrow_hits_a_running_deer_in_the_wind() {
    // The deer's feet start 40 units off and run right at 8 a second; its body's middle is
    // 1.1 up. The player aims straight at it, allowing for nothing.
    let anchor = v(0.0, 40.0, 0.0);
    let velocity = v(8.0, 0.0, 0.0);
    let kind = arrow(0.2);
    let wind = Vec2::new(-3.0, 1.0);
    let point = anchor + v(0.0, 0.0, 1.1);
    let launch = (point - EYE).normalized_or_zero() * 50.0;
    assert!(
        !hits_deer(&kind, launch, wind, anchor, velocity),
        "the drop and the run carry it past"
    );
    let target = BendTarget { point, velocity };
    let bend = bend_shot(&kind, EYE, launch, wind, &target, 0.3);
    assert!(bend.bent);
    assert!(hits_deer(&kind, bend.velocity, wind, anchor, velocity));
}
