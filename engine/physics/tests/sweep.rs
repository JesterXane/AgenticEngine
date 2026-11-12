//! M9 step 2: a straight move against a box. The mover is a box of half size `half` whose
//! centre goes from `from` to `to`; the target is a `Box3` that may move too. `sweep_box` gives
//! the fraction of the move at which they first share volume. Touching doesn't count, as in M8.
//!
//! The reference is interval halving (the technique named in Ericson, *Real-Time Collision
//! Detection*, 5.5.1; only the book's table of contents was read, so the routine below is
//! written from the idea, not from the book): if the bounds of both boxes over a span of time
//! don't overlap, nothing is hit in it; otherwise halve the span.
//!
//! Written before the code; not run yet.

use engine_core::rng::Pcg32;
use engine_core::vec::Vec3;
use engine_physics::{Box3, sweep_box};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The box from (0, 0, 0) to (4, 4, 4).
fn cube() -> Box3 {
    Box3::new(Vec3::ZERO, v(4.0, 4.0, 4.0))
}

const STILL: Vec3 = Vec3::ZERO;
const POINT: Vec3 = Vec3::ZERO;

#[test]
fn a_point_enters_through_a_face() {
    let hit = sweep_box(v(-2.0, 2.0, 2.0), v(6.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, Some(0.25));
    // From the other side, and along each other axis.
    let hit = sweep_box(v(6.0, 2.0, 2.0), v(-2.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, Some(0.25));
    let hit = sweep_box(v(1.0, -4.0, 3.0), v(1.0, 4.0, 3.0), POINT, &cube(), STILL);
    assert_eq!(hit, Some(0.5));
    let hit = sweep_box(v(1.0, 1.0, 12.0), v(1.0, 1.0, -4.0), POINT, &cube(), STILL);
    assert_eq!(hit, Some(0.5));
    // Along the long diagonal.
    let hit = sweep_box(v(-2.0, -2.0, -2.0), v(6.0, 6.0, 6.0), POINT, &cube(), STILL);
    assert_eq!(hit, Some(0.25));
}

#[test]
fn a_move_that_stops_short_or_points_away_misses() {
    assert_eq!(
        sweep_box(v(-9.0, 2.0, 2.0), v(-1.0, 2.0, 2.0), POINT, &cube(), STILL),
        None
    );
    assert_eq!(
        sweep_box(v(-2.0, 2.0, 2.0), v(-9.0, 2.0, 2.0), POINT, &cube(), STILL),
        None
    );
    assert_eq!(
        sweep_box(v(-2.0, 9.0, 2.0), v(6.0, 9.0, 2.0), POINT, &cube(), STILL),
        None
    );
}

#[test]
fn a_bigger_mover_hits_sooner_and_wider() {
    let half = v(1.0, 1.0, 1.0);
    let hit = sweep_box(v(-2.0, 2.0, 2.0), v(6.0, 2.0, 2.0), half, &cube(), STILL);
    assert_eq!(hit, Some(0.125));
    // A path that a point takes past the box, half a unit clear of it.
    let (from, to) = (v(-2.0, 4.5, 2.0), v(6.0, 4.5, 2.0));
    assert_eq!(sweep_box(from, to, POINT, &cube(), STILL), None);
    assert_eq!(sweep_box(from, to, half, &cube(), STILL), Some(0.125));
    // Half sizes are per axis.
    let flat = v(1.0, 0.25, 0.0);
    assert_eq!(sweep_box(from, to, flat, &cube(), STILL), None);
}

#[test]
fn rays_parallel_to_a_face_hit_only_strictly_between_the_faces() {
    let along =
        |y: f64, half: Vec3| sweep_box(v(-2.0, y, 2.0), v(6.0, y, 2.0), half, &cube(), STILL);
    assert_eq!(along(3.999, POINT), Some(0.25));
    assert_eq!(along(4.0, POINT), None); // sliding along the face: touching doesn't count
    assert_eq!(along(0.0, POINT), None);
    assert_eq!(along(4.001, POINT), None);
    assert_eq!(along(-0.001, POINT), None);
    let half = v(0.0, 1.0, 0.0);
    assert_eq!(along(5.0, half), None); // the mover's side slides along the face
    assert_eq!(along(-1.0, half), None);
    assert_eq!(along(4.75, half), Some(0.25));
}

#[test]
fn starting_on_a_face_counts_only_when_moving_in() {
    // Into the box: they share volume from the first instant.
    let hit = sweep_box(v(0.0, 2.0, 2.0), v(2.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, Some(0.0));
    // Away from it, or along it: never.
    let hit = sweep_box(v(0.0, 2.0, 2.0), v(-2.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, None);
    let hit = sweep_box(v(0.0, 1.0, 2.0), v(0.0, 3.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, None);
    // The same on the far face, where the signs flip.
    let hit = sweep_box(v(4.0, 2.0, 2.0), v(3.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, Some(0.0));
    let hit = sweep_box(v(4.0, 2.0, 2.0), v(5.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, None);
    // A zero time is +0.0, so its hash is the same whichever face it came from.
    let hit = sweep_box(v(4.0, 2.0, 2.0), v(3.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert!(hit.unwrap().is_sign_positive());
    let hit = sweep_box(v(0.0, 2.0, 2.0), v(2.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert!(hit.unwrap().is_sign_positive());
}

#[test]
fn ending_on_a_face_or_passing_through_a_corner_is_only_touching() {
    let hit = sweep_box(v(-2.0, 2.0, 2.0), v(0.0, 2.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, None);
    // The line x + y = 0 at z = 2 meets the box only along its edge through (0, 0).
    let hit = sweep_box(v(-3.0, 3.0, 2.0), v(3.0, -3.0, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, None);
    // Shifted a little inward it passes through the box.
    let hit = sweep_box(v(-3.0, 3.5, 2.0), v(3.0, -2.5, 2.0), POINT, &cube(), STILL);
    assert_eq!(hit, Some(0.5));
}

#[test]
fn starting_inside_hits_at_once_and_standing_still_works() {
    let inside = v(1.0, 2.0, 3.0);
    assert_eq!(
        sweep_box(inside, v(9.0, 9.0, 9.0), POINT, &cube(), STILL),
        Some(0.0)
    );
    assert_eq!(sweep_box(inside, inside, POINT, &cube(), STILL), Some(0.0));
    let on_face = v(0.0, 2.0, 3.0);
    assert_eq!(sweep_box(on_face, on_face, POINT, &cube(), STILL), None);
    let outside = v(-1.0, 2.0, 3.0);
    assert_eq!(sweep_box(outside, outside, POINT, &cube(), STILL), None);
    // A mover with size, standing still, overlapping from outside.
    let half = v(1.5, 0.0, 0.0);
    assert_eq!(sweep_box(outside, outside, half, &cube(), STILL), Some(0.0));
}

#[test]
fn two_things_with_no_thickness_never_share_volume() {
    // A flat target at z = 2 and a point passing through it.
    let flat = Box3::new(v(0.0, 0.0, 2.0), v(4.0, 4.0, 2.0));
    let (from, to) = (v(2.0, 2.0, 0.0), v(2.0, 2.0, 4.0));
    assert_eq!(sweep_box(from, to, POINT, &flat, STILL), None);
    // Give either one some thickness and it is hit.
    let half = v(0.0, 0.0, 0.5);
    assert_eq!(sweep_box(from, to, half, &flat, STILL), Some(0.375));
    let slab = Box3::new(v(0.0, 0.0, 1.5), v(4.0, 4.0, 2.5));
    assert_eq!(sweep_box(from, to, POINT, &slab, STILL), Some(0.375));
}

#[test]
fn a_moving_target_is_met_where_the_two_paths_cross() {
    let (from, to) = (v(-2.0, 2.0, 2.0), v(6.0, 2.0, 2.0));
    // The target moves 4 along x during the move: they meet at half time, at x = 2.
    assert_eq!(
        sweep_box(from, to, POINT, &cube(), v(4.0, 0.0, 0.0)),
        Some(0.5)
    );
    // It keeps pace: never caught.
    assert_eq!(sweep_box(from, to, POINT, &cube(), v(8.0, 0.0, 0.0)), None);
    // It comes the other way: met sooner.
    assert_eq!(
        sweep_box(from, to, POINT, &cube(), v(-8.0, 0.0, 0.0)),
        Some(0.125)
    );
    // A still mover is hit by a target that comes to it.
    assert_eq!(
        sweep_box(from, from, POINT, &cube(), v(-4.0, 0.0, 0.0)),
        Some(0.5)
    );
    // Sideways motion carries the target out of the path before the mover arrives...
    assert_eq!(sweep_box(from, to, POINT, &cube(), v(0.0, 40.0, 0.0)), None);
    // ...or into it.
    let beside = Box3::new(v(0.0, 10.0, 0.0), v(4.0, 14.0, 4.0));
    assert_eq!(sweep_box(from, to, POINT, &beside, STILL), None);
    assert_eq!(
        sweep_box(from, to, POINT, &beside, v(0.0, -20.0, 0.0)),
        Some(0.4)
    );
}

#[test]
fn a_fast_target_cannot_jump_over_a_mover() {
    // A thin box starts on one side of a still point and ends on the other: neither its first
    // nor its last position overlaps the point, yet it passed through it.
    let thin = Box3::new(v(2.0, 0.0, 0.0), v(3.0, 4.0, 4.0));
    let at = v(0.0, 2.0, 2.0);
    let hit = sweep_box(at, at, POINT, &thin, v(-6.0, 0.0, 0.0));
    assert_eq!(hit, Some(2.0 / 6.0));
}

#[test]
#[should_panic(expected = "Box3")]
fn a_box_with_its_corners_the_wrong_way_round_is_refused() {
    let _ = Box3::new(v(0.0, 5.0, 0.0), v(4.0, 4.0, 4.0));
}

/// Whether a mover of half size `half` centred on `c` shares volume with the box `min..max`.
fn overlaps(c: Vec3, half: Vec3, min: Vec3, max: Vec3) -> bool {
    c.x - half.x < max.x
        && min.x < c.x + half.x
        && c.y - half.y < max.y
        && min.y < c.y + half.y
        && c.z - half.z < max.z
        && min.z < c.z + half.z
}

struct Case {
    from: Vec3,
    to: Vec3,
    half: Vec3,
    target: Box3,
    motion: Vec3,
}

impl Case {
    fn mover_at(&self, t: f64) -> Vec3 {
        self.from + (self.to - self.from) * t
    }

    /// Whether the bounds of the mover and of the target over `t0..t1` share volume. Both move
    /// in straight lines, so each one's bound is the box around its two end positions.
    fn bounds_overlap(&self, t0: f64, t1: f64) -> bool {
        let (a, b) = (self.mover_at(t0), self.mover_at(t1));
        let lo = v(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)) - self.half;
        let hi = v(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)) + self.half;
        let (m0, m1) = (self.motion * t0, self.motion * t1);
        let shift_lo = v(m0.x.min(m1.x), m0.y.min(m1.y), m0.z.min(m1.z));
        let shift_hi = v(m0.x.max(m1.x), m0.y.max(m1.y), m0.z.max(m1.z));
        let (min, max) = (self.target.min + shift_lo, self.target.max + shift_hi);
        lo.x < max.x && min.x < hi.x && lo.y < max.y && min.y < hi.y && lo.z < max.z && min.z < hi.z
    }

    /// The first time in `t0..t1` at which they share volume, to within 2^-`depth` of the span.
    fn first_hit(&self, t0: f64, t1: f64, depth: u32) -> Option<f64> {
        if !self.bounds_overlap(t0, t1) {
            return None;
        }
        if depth == 0 {
            return Some(t0);
        }
        let mid = 0.5 * (t0 + t1);
        self.first_hit(t0, mid, depth - 1)
            .or_else(|| self.first_hit(mid, t1, depth - 1))
    }
}

fn random_vec(rng: &mut Pcg32, lo: f64, hi: f64) -> Vec3 {
    v(
        rng.range_f64(lo, hi),
        rng.range_f64(lo, hi),
        rng.range_f64(lo, hi),
    )
}

fn random_case(rng: &mut Pcg32) -> Case {
    let min = random_vec(rng, -50.0, 40.0);
    let size = random_vec(rng, 0.5, 20.0);
    let target = Box3::new(min, min + size);
    let centre = min + size * 0.5;
    let from = random_vec(rng, -70.0, 70.0);
    // Half the moves are aimed near the target, so that hits are common.
    let to = if rng.below(2) == 0 {
        centre + random_vec(rng, -15.0, 15.0)
    } else {
        random_vec(rng, -70.0, 70.0)
    };
    let half = match rng.below(3) {
        0 => Vec3::ZERO,
        1 => random_vec(rng, 0.0, 3.0),
        _ => {
            let h = rng.range_f64(0.0, 2.0);
            v(h, h, h)
        }
    };
    let motion = if rng.below(2) == 0 {
        Vec3::ZERO
    } else {
        random_vec(rng, -12.0, 12.0)
    };
    Case {
        from,
        to,
        half,
        target,
        motion,
    }
}

#[test]
fn sweep_box_equals_interval_halving_on_seeded_cases() {
    let mut rng = Pcg32::new(1621, 10);
    let (mut hits, mut misses) = (0, 0);
    for i in 0..10_000 {
        let case = random_case(&mut rng);
        let got = sweep_box(case.from, case.to, case.half, &case.target, case.motion);
        let expected = case.first_hit(0.0, 1.0, 40);
        match (got, expected) {
            (Some(t), Some(reference)) => {
                hits += 1;
                assert!((0.0..=1.0).contains(&t), "case {i}: time {t}");
                assert!(
                    (t - reference).abs() <= 1.0e-9,
                    "case {i}: {t} against the reference's {reference}"
                );
            }
            (None, None) => misses += 1,
            _ => panic!("case {i}: {got:?} against the reference's {expected:?}"),
        }
        // What the time means: no shared volume a little before it. (A little after it there
        // usually is, but a move may clip a corner for less than any fixed nudge.)
        if let Some(t) = got
            && t > 1.0e-6
        {
            let before = t - 1.0e-6;
            let overlapping = overlaps(
                case.mover_at(before),
                case.half,
                case.target.min + case.motion * before,
                case.target.max + case.motion * before,
            );
            assert!(!overlapping, "case {i}: overlapping before {t}");
        }
    }
    assert!(hits >= 500 && misses >= 500, "{hits} hits, {misses} misses");
}

#[test]
fn the_seeded_cases_give_the_same_times_every_run() {
    let run = || {
        let mut rng = Pcg32::new(7, 7);
        (0..2_000)
            .map(|_| {
                let c = random_case(&mut rng);
                sweep_box(c.from, c.to, c.half, &c.target, c.motion).map(f64::to_bits)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}
