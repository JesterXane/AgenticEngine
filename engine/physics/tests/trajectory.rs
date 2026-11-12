//! M9 step 1: closed-form arcs. A `Trajectory` is the launch point, the launch velocity, a
//! constant acceleration and (optionally) linear drag toward the air's velocity; its position
//! and velocity at any time come from the closed form, so nothing accumulates over steps.
//!
//! The formulas checked against are Wikipedia's "Projectile motion"
//! (https://en.wikipedia.org/wiki/Projectile_motion, read Nov 11, 2026): time to the highest
//! point `v0 sin(theta) / g`, greatest height `v0^2 sin^2(theta) / (2 g)`, range
//! `v0^2 sin(2 theta) / g`, and, with Stokes drag (`mu = k / m`),
//! `x(t) = (vx0 / mu)(1 - e^(-mu t))` and
//! `y(t) = -(g / mu) t + (1 / mu)(vy0 + g / mu)(1 - e^(-mu t))`.
//!
//! Written before the code; not run yet.

use engine_core::math;
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::Vec3;
use engine_physics::Trajectory;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const G: f64 = 9.81;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// Whether `a` and `b` agree to `rel` of the larger (or of 1, for values near zero).
fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1.0)
}

fn close3(a: Vec3, b: Vec3, rel: f64) -> bool {
    let scale = a.length().max(b.length()).max(1.0);
    (a - b).length() <= rel * scale
}

/// A launch in the x-z plane at `speed` and `angle` above the x axis, falling along -z.
fn lob(speed: f64, angle: f64) -> Trajectory {
    Trajectory::new(
        Vec3::ZERO,
        v(speed * math::cos(angle), 0.0, speed * math::sin(angle)),
        v(0.0, 0.0, -G),
    )
}

#[test]
fn a_drag_free_arc_is_the_parabola_exactly() {
    let (o, vel, a) = (v(1.0, -2.0, 3.0), v(40.0, 7.5, 12.25), v(0.5, 0.0, -G));
    let arc = Trajectory::new(o, vel, a);
    for i in 0..=200 {
        let t = i as f64 / 64.0;
        let p = arc.position(t);
        assert_eq!(
            p.x.to_bits(),
            (o.x + vel.x * t + a.x * (0.5 * t * t)).to_bits()
        );
        assert_eq!(
            p.y.to_bits(),
            (o.y + vel.y * t + a.y * (0.5 * t * t)).to_bits()
        );
        assert_eq!(
            p.z.to_bits(),
            (o.z + vel.z * t + a.z * (0.5 * t * t)).to_bits()
        );
        let w = arc.velocity_at(t);
        assert_eq!(w.x.to_bits(), (vel.x + a.x * t).to_bits());
        assert_eq!(w.y.to_bits(), (vel.y + a.y * t).to_bits());
        assert_eq!(w.z.to_bits(), (vel.z + a.z * t).to_bits());
    }
    assert_eq!(arc.position(0.0), o);
    assert_eq!(arc.velocity_at(0.0), vel);
}

#[test]
fn zero_drag_is_the_drag_free_arc_bit_for_bit_whatever_the_wind() {
    let (o, vel, a) = (v(1.0, -2.0, 3.0), v(40.0, 7.5, 12.25), v(0.0, 0.0, -G));
    let plain = Trajectory::new(o, vel, a);
    let windy = Trajectory::with_drag(o, vel, a, 0.0, v(6.0, -3.0, 0.0));
    assert_eq!(plain.drag, 0.0);
    for i in 0..=200 {
        let t = i as f64 / 60.0;
        let (p, q) = (plain.position(t), windy.position(t));
        assert_eq!(
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
            [q.x.to_bits(), q.y.to_bits(), q.z.to_bits()]
        );
        let (p, q) = (plain.velocity_at(t), windy.velocity_at(t));
        assert_eq!(
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
            [q.x.to_bits(), q.y.to_bits(), q.z.to_bits()]
        );
    }
}

#[test]
fn the_highest_point_and_the_range_match_the_textbook() {
    for (speed, angle) in [(50.0, 0.6), (12.0, 1.2), (300.0, 0.05), (25.0, 0.785)] {
        let arc = lob(speed, angle);
        let sin = math::sin(angle);
        let top_time = speed * sin / G;
        let top = speed * speed * sin * sin / (2.0 * G);
        let range = speed * speed * math::sin(2.0 * angle) / G;
        let flight = 2.0 * speed * sin / G;
        assert!(close(arc.position(top_time).z, top, 1.0e-12));
        assert!(arc.velocity_at(top_time).z.abs() <= 1.0e-12 * speed);
        // Nothing is higher just before or after.
        assert!(arc.position(top_time - 1.0e-3).z < arc.position(top_time).z);
        assert!(arc.position(top_time + 1.0e-3).z < arc.position(top_time).z);
        let landing = arc.position(flight);
        assert!(close(landing.x, range, 1.0e-12));
        assert!(landing.z.abs() <= 1.0e-12 * top.max(1.0));
        assert_eq!(landing.y, 0.0);
    }
}

#[test]
fn a_time_gives_the_same_position_however_it_is_reached() {
    let drag_free = Trajectory::new(v(1.0, 2.0, 3.0), v(40.0, -3.0, 20.0), v(0.0, 0.0, -G));
    let dragged = Trajectory::with_drag(
        v(1.0, 2.0, 3.0),
        v(40.0, -3.0, 20.0),
        v(0.0, 0.0, -G),
        0.35,
        v(2.0, 1.0, 0.0),
    );
    for arc in [drag_free, dragged] {
        // Walk to t = 2 in steps of 1/64 and of 1/128 (both exact), asking at every step.
        let mut coarse = Vec3::ZERO;
        for n in 0..=128 {
            coarse = arc.position(n as f64 * (1.0 / 64.0));
        }
        let mut fine = Vec3::ZERO;
        for n in 0..=256 {
            fine = arc.position(n as f64 * (1.0 / 128.0));
        }
        let direct = arc.position(2.0);
        for p in [coarse, fine] {
            assert_eq!(
                [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
                [direct.x.to_bits(), direct.y.to_bits(), direct.z.to_bits()]
            );
        }
        // Asking out of order changes nothing: there is no hidden state.
        let _ = arc.position(7.0);
        assert_eq!(arc.position(2.0), direct);
    }
}

#[test]
fn linear_drag_in_still_air_matches_the_stokes_formulas() {
    let (vx0, vy0) = (30.0, 18.0);
    for mu in [0.25, 1.0, 3.0] {
        let arc = Trajectory::with_drag(
            Vec3::ZERO,
            v(vx0, 0.0, vy0),
            v(0.0, 0.0, -G),
            mu,
            Vec3::ZERO,
        );
        for t in [0.1, 0.5, 1.0, 2.0, 4.0] {
            let decay = math::exp(-mu * t);
            let x = (vx0 / mu) * (1.0 - decay);
            let y = -(G / mu) * t + (1.0 / mu) * (vy0 + G / mu) * (1.0 - decay);
            let p = arc.position(t);
            assert!(close(p.x, x, 1.0e-10), "mu {mu} t {t}: x {} vs {x}", p.x);
            assert!(close(p.z, y, 1.0e-10), "mu {mu} t {t}: z {} vs {y}", p.z);
            assert_eq!(p.y, 0.0);
            let w = arc.velocity_at(t);
            assert!(close(w.x, vx0 * decay, 1.0e-10));
            assert!(close(w.z, -G / mu + (vy0 + G / mu) * decay, 1.0e-10));
        }
    }
}

#[test]
fn drag_pulls_toward_the_airs_velocity() {
    // In the air's own frame the wind is still air, so a windy arc is the still-air arc of the
    // relative launch velocity, carried along by the wind.
    let (o, vel, a) = (v(5.0, 6.0, 7.0), v(30.0, -4.0, 18.0), v(0.0, 0.0, -G));
    let wind = v(4.0, -2.5, 0.0);
    for mu in [0.01, 0.4, 2.0] {
        let windy = Trajectory::with_drag(o, vel, a, mu, wind);
        let still = Trajectory::with_drag(o, vel - wind, a, mu, Vec3::ZERO);
        for t in [0.0, 0.02, 0.5, 3.0, 9.0] {
            assert!(close3(
                windy.position(t),
                still.position(t) + wind * t,
                1.0e-12
            ));
            assert!(close3(
                windy.velocity_at(t),
                still.velocity_at(t) + wind,
                1.0e-12
            ));
        }
    }
    // A light arrow (more drag) drifts further downwind than a heavy ball (less drag).
    let side_wind = v(0.0, 5.0, 0.0);
    let ball = Trajectory::with_drag(o, v(30.0, 0.0, 10.0), a, 0.05, side_wind);
    let arrow = Trajectory::with_drag(o, v(30.0, 0.0, 10.0), a, 0.8, side_wind);
    assert!(arrow.position(1.5).y - o.y > ball.position(1.5).y - o.y);
    assert!(ball.position(1.5).y - o.y > 0.0);
}

#[test]
fn the_launch_state_is_exact_with_drag() {
    let (o, vel) = (v(0.1, 0.2, 0.3), v(0.3, 0.7, -0.9));
    let arc = Trajectory::with_drag(o, vel, v(0.0, 0.0, -G), 0.7, v(0.1, 0.1, 0.0));
    assert_eq!(arc.position(0.0), o);
    assert_eq!(arc.velocity_at(0.0), vel);
}

/// `(phi1, phi2)` by their power series, which converge for every x and need no subtraction of
/// near-equal numbers for small x: phi1 = sum (-x)^n / (n+1)!, phi2 = sum (-x)^n / (n+2)!.
fn phi_series(x: f64) -> (f64, f64) {
    let (mut phi1, mut phi2) = (0.0, 0.0);
    let mut term = 1.0; // (-x)^n / n!
    for n in 0..40 {
        phi1 += term / (n as f64 + 1.0);
        phi2 += term / ((n as f64 + 1.0) * (n as f64 + 2.0));
        term *= -x / (n as f64 + 1.0);
    }
    (phi1, phi2)
}

#[test]
fn drag_keeps_its_digits_from_tiny_to_large_mu_t() {
    // Position = origin + v t phi1 + (a + mu air) t^2 phi2, with the phi functions from their
    // series as an independent reference. The values of mu t straddle wherever the code
    // changes from a series to the direct form.
    let (o, vel, a) = (v(1.0, 2.0, 3.0), v(35.0, -6.0, 14.0), v(0.0, 0.0, -G));
    let air = v(3.0, 1.0, 0.0);
    let t = 2.0;
    for x in [
        1.0e-12, 1.0e-8, 1.0e-4, 0.01, 0.06, 0.0624, 0.0625, 0.0626, 0.1, 0.24, 0.25, 0.26, 0.49,
        0.5, 0.51, 0.99, 1.0, 1.01, 2.0,
    ] {
        let mu = x / t;
        let arc = Trajectory::with_drag(o, vel, a, mu, air);
        let (phi1, phi2) = phi_series(mu * t);
        let pull = a + air * mu;
        let expected = o + vel * (t * phi1) + pull * (t * t * phi2);
        assert!(
            close3(arc.position(t), expected, 1.0e-13),
            "mu t = {x}: {:?} vs {expected:?}",
            arc.position(t)
        );
        let speed = vel * math::exp(-mu * t) + pull * (t * phi1);
        assert!(close3(arc.velocity_at(t), speed, 1.0e-13), "mu t = {x}");
    }
}

#[test]
fn vanishing_drag_approaches_the_parabola() {
    let (o, vel, a) = (v(1.0, 2.0, 3.0), v(35.0, -6.0, 14.0), v(0.0, 0.0, -G));
    let parabola = Trajectory::new(o, vel, a);
    for mu in [1.0e-6, 1.0e-9, 1.0e-12, 1.0e-15, 1.0e-18, 1.0e-300] {
        let arc = Trajectory::with_drag(o, vel, a, mu, Vec3::ZERO);
        for t in [1.0 / 60.0, 1.0, 10.0] {
            // Drag changes the position by about mu t (v t / 2 + a t^2 / 6) to first order.
            let allowed = 2.0 * mu * t * (vel.length() * t + G * t * t) + 1.0e-12 * 500.0;
            let gap = (arc.position(t) - parabola.position(t)).length();
            assert!(gap <= allowed, "mu {mu} t {t}: off by {gap}");
            let allowed = 2.0 * mu * t * (vel.length() + G * t) + 1.0e-12 * 150.0;
            let gap = (arc.velocity_at(t) - parabola.velocity_at(t)).length();
            assert!(gap <= allowed, "mu {mu} t {t}: velocity off by {gap}");
        }
    }
}

#[test]
fn drag_ends_at_the_terminal_velocity() {
    let (mu, wind) = (2.0, v(3.0, -1.0, 0.0));
    let a = v(0.0, 0.0, -G);
    let arc = Trajectory::with_drag(Vec3::ZERO, v(80.0, 5.0, 30.0), a, mu, wind);
    let terminal = wind + a / mu;
    assert!(close3(arc.velocity_at(40.0), terminal, 1.0e-12));
    // Late on it moves in a straight line at that velocity.
    let moved = arc.position(41.0) - arc.position(40.0);
    assert!(close3(moved, terminal, 1.0e-9));
}

#[test]
fn velocity_is_the_slope_of_position_and_obeys_the_drag_law() {
    let (a, wind) = (v(0.0, 0.0, -G), v(2.0, 3.0, 0.0));
    for mu in [0.0, 0.03, 0.5, 4.0] {
        let arc = Trajectory::with_drag(v(1.0, 1.0, 1.0), v(30.0, -8.0, 16.0), a, mu, wind);
        let h = 1.0e-4;
        for t in [0.3, 1.0, 2.5] {
            let slope = (arc.position(t + h) - arc.position(t - h)) / (2.0 * h);
            assert!(close3(slope, arc.velocity_at(t), 1.0e-6), "mu {mu} t {t}");
            // dv/dt = a - mu (v - air).
            let turn = (arc.velocity_at(t + h) - arc.velocity_at(t - h)) / (2.0 * h);
            let law = a - (arc.velocity_at(t) - wind) * mu;
            assert!(close3(turn, law, 1.0e-6), "mu {mu} t {t}");
        }
    }
}

#[test]
fn restarting_an_arc_continues_it() {
    let (a, wind) = (v(0.0, 0.0, -G), v(2.0, 3.0, 0.0));
    for mu in [0.0, 0.5] {
        let arc = Trajectory::with_drag(v(1.0, 1.0, 1.0), v(30.0, -8.0, 16.0), a, mu, wind);
        // The same air: the restarted arc is the old one, shifted in time.
        let again = arc.restarted(0.75, wind);
        assert_eq!(again.origin, arc.position(0.75));
        assert_eq!(again.velocity, arc.velocity_at(0.75));
        assert_eq!((again.accel, again.drag, again.air), (a, mu, wind));
        for t in [0.0, 0.25, 1.5] {
            assert!(close3(again.position(t), arc.position(0.75 + t), 1.0e-12));
            assert!(close3(
                again.velocity_at(t),
                arc.velocity_at(0.75 + t),
                1.0e-12
            ));
        }
        // New air: the same point and velocity at the restart, a different arc after it when
        // there is drag, the same arc when there is none.
        let gust = arc.restarted(0.75, v(-9.0, 0.0, 0.0));
        assert_eq!(gust.origin, again.origin);
        assert_eq!(gust.velocity, again.velocity);
        let differs = gust.position(1.0) != again.position(1.0);
        assert_eq!(differs, mu > 0.0);
    }
}

#[test]
#[should_panic(expected = "drag")]
fn negative_drag_is_refused() {
    let _ = Trajectory::with_drag(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, -0.1, Vec3::ZERO);
}

#[test]
#[should_panic(expected = "drag")]
fn drag_that_is_not_a_number_is_refused() {
    let _ = Trajectory::with_drag(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, f64::NAN, Vec3::ZERO);
}

#[test]
fn a_trajectory_hashes_its_five_fields_in_order() {
    let arc = Trajectory::with_drag(
        v(1.0, 2.0, 3.0),
        v(4.0, 5.0, 6.0),
        v(7.0, 8.0, 9.0),
        0.5,
        v(10.0, 11.0, 12.0),
    );
    let mut expected = StateHasher::new();
    for n in [
        1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 0.5, 10.0, 11.0, 12.0f64,
    ] {
        n.hash_state(&mut expected);
    }
    assert_eq!(state_hash(&arc), expected.finish());
}

/// 100 seeded launches, half with drag and wind, sampled at 17 times each.
fn launches() -> Vec<Vec3> {
    let mut rng = Pcg32::new(1621, 9);
    let mut out = Vec::new();
    for i in 0..100 {
        let origin = v(
            rng.range_f64(-50.0, 50.0),
            rng.range_f64(-50.0, 50.0),
            rng.range_f64(0.0, 3.0),
        );
        let velocity = v(
            rng.range_f64(-120.0, 120.0),
            rng.range_f64(-120.0, 120.0),
            rng.range_f64(-10.0, 60.0),
        );
        let accel = v(0.0, 0.0, -rng.range_f64(5.0, 30.0));
        let drag = rng.range_f64(0.001, 1.5);
        let air = v(rng.range_f64(-8.0, 8.0), rng.range_f64(-8.0, 8.0), 0.0);
        let arc = if i % 2 == 0 {
            Trajectory::new(origin, velocity, accel)
        } else {
            Trajectory::with_drag(origin, velocity, accel, drag, air)
        };
        for k in 0..=16 {
            let t = k as f64 / 8.0;
            out.push(arc.position(t));
            out.push(arc.velocity_at(t));
        }
    }
    out
}

// GOLDEN: recorded natively 2026-11-12; the wasm build reaches the same value.
const GOLDEN: u64 = 0x3c946725f9d13ab2;

#[test]
fn a_hundred_seeded_launches_match_their_golden_hash() {
    let hash = state_hash(&launches());
    assert_eq!(hash, GOLDEN, "actual: {hash:#018x}");
}

#[test]
fn the_seeded_launches_are_the_same_every_run() {
    assert_eq!(state_hash(&launches()), state_hash(&launches()));
}
