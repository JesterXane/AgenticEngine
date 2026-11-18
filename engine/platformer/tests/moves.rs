//! Track C step 3, hooks for future moves (`DECISIONS.md`, 2026-11-18, "Track C step 3, hooks for
//! future moves"): a game's `Move` takes over the body while active. A zone's move starts when the
//! body enters the zone (a ladder's only with up or down pressed) and ends when it leaves or the
//! move says so; a grapple starts by a call. With no move active, the built-in step is unchanged.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, SolidBox, Solids, TriggerShape};
use engine_platformer::{
    Controls, Event, Motion, Move, MoveStep, MoveZone, Moves, Powers, Tuning, read_tuning,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TUNING: &str = include_str!("data/movement.toml");
const DT: f64 = 1.0 / 60.0;

fn tuning() -> Tuning {
    read_tuning(TUNING).unwrap()
}

fn floor() -> Solids {
    Solids::new(
        vec![SolidBox {
            aabb: Aabb::new(IVec2::new(-2000, 1000), IVec2::new(6000, 100)),
            layer: 1,
            height: None,
        }],
        None,
        64,
    )
}

/// A test move: drifts with the stick at 100 a second both ways, no gravity; ends on a jump press.
#[derive(Clone, Debug)]
struct Drift;

impl Move for Drift {
    fn boxed(&self) -> Box<dyn Move> {
        Box::new(self.clone())
    }

    fn step(
        &mut self,
        motion: &mut Motion,
        actor: &mut Actor,
        c: &Controls,
        _t: &Tuning,
        solids: &Solids,
        dt: f64,
    ) -> MoveStep {
        motion.vel = (c.run * 100.0, c.climb * 100.0);
        actor.move_x(motion.vel.0 * dt, solids);
        actor.move_y(motion.vel.1 * dt, solids);
        MoveStep {
            events: Vec::new(),
            done: c.jump_pressed,
        }
    }
}

fn drift(_: &MoveZone) -> Box<dyn Move> {
    Box::new(Drift)
}

fn zone(name: &str, x: i32, needs_climb: bool) -> MoveZone {
    MoveZone {
        name: name.into(),
        shape: TriggerShape::Box(Aabb::new(IVec2::new(x, 600), IVec2::new(300, 400))),
        needs_climb,
        start: drift,
    }
}

/// An actor standing on the floor at `x`, its box 56 by 120.
fn standing(x: i32) -> Actor {
    Actor::new(IVec2::new(x, 880), IVec2::new(56, 120), 1, u32::MAX)
}

#[test]
fn with_no_move_active_the_built_in_step_is_unchanged() {
    let solids = floor();
    let t = tuning();
    let (mut a, mut b) = (standing(0), standing(0));
    let (mut ma, mut mb) = (Motion::new(), Motion::new());
    let mut moves = Moves::new(Vec::new());
    for step in 0..120 {
        let c = Controls {
            run: 1.0,
            jump_pressed: step == 20,
            jump_held: step < 40,
            ..Controls::default()
        };
        let want = ma.step(&mut a, &c, Powers::ALL, &t, &solids, DT);
        let got = moves.step(&mut mb, &mut b, &c, Powers::ALL, &t, &solids, DT);
        assert_eq!((got, &b, &mb), (want, &a, &ma), "step {step}");
    }
}

#[test]
fn a_zone_starts_its_move_on_entry_and_ends_it_on_leaving() {
    let solids = floor();
    let t = tuning();
    let mut actor = standing(0);
    let mut motion = Motion::new();
    let mut moves = Moves::new(vec![zone("water", 200, false)]);
    let right = Controls {
        run: 1.0,
        ..Controls::default()
    };
    let mut started_at = None;
    for step in 0..60 {
        moves.step(
            &mut motion,
            &mut actor,
            &right,
            Powers::ALL,
            &t,
            &solids,
            DT,
        );
        if started_at.is_none() && moves.active() == Some("water") {
            started_at = Some(step);
            assert_eq!(moves.began(), Some("water"));
        }
    }
    let started = started_at.expect("it walked into the water");
    assert!(actor.pos.x + 56 > 200, "the box reached the zone");
    // Drifting right at 100 a second, it leaves the zone (x 500) and the move ends.
    let mut ended = false;
    for _ in 0..600 {
        moves.step(
            &mut motion,
            &mut actor,
            &right,
            Powers::ALL,
            &t,
            &solids,
            DT,
        );
        if moves.ended() == Some("water") {
            ended = true;
            break;
        }
    }
    assert!(
        ended && moves.active().is_none(),
        "left the water at x {}",
        actor.pos.x
    );
    assert!(actor.pos.x >= 500, "out past the zone: {}", actor.pos.x);
    let _ = started;
}

#[test]
fn a_ladder_needs_up_or_down_pressed_and_a_move_can_end_itself() {
    let solids = floor();
    let t = tuning();
    let mut actor = standing(250);
    let mut motion = Motion::new();
    let mut moves = Moves::new(vec![zone("ladder", 200, true)]);
    moves.step(
        &mut motion,
        &mut actor,
        &Controls::default(),
        Powers::ALL,
        &t,
        &solids,
        DT,
    );
    assert_eq!(moves.active(), None, "standing in it isn't enough");
    let up = Controls {
        climb: -1.0,
        ..Controls::default()
    };
    moves.step(&mut motion, &mut actor, &up, Powers::ALL, &t, &solids, DT);
    assert_eq!(moves.active(), Some("ladder"));
    let y = actor.pos.y;
    for _ in 0..30 {
        moves.step(&mut motion, &mut actor, &up, Powers::ALL, &t, &solids, DT);
    }
    assert!(actor.pos.y < y - 40, "it climbed: {} to {}", y, actor.pos.y);
    let off = Controls {
        jump_pressed: true,
        ..Controls::default()
    };
    moves.step(&mut motion, &mut actor, &off, Powers::ALL, &t, &solids, DT);
    assert_eq!(moves.ended(), Some("ladder"));
    assert_eq!(moves.active(), None);
}

#[test]
fn a_call_starts_a_move_with_no_zone() {
    let solids = floor();
    let t = tuning();
    let mut actor = standing(0);
    let mut motion = Motion::new();
    let mut moves = Moves::new(Vec::new());
    moves.start("grapple", Box::new(Drift));
    let still = Controls::default();
    let y = actor.pos.y;
    let events: Vec<Event> = moves.step(
        &mut motion,
        &mut actor,
        &still,
        Powers::ALL,
        &t,
        &solids,
        DT,
    );
    assert!(events.is_empty());
    assert_eq!(moves.active(), Some("grapple"));
    assert_eq!(actor.pos.y, y, "the move, not gravity, stepped it");
    // A called move has no zone to leave: it ends only when it says so.
    for _ in 0..10 {
        moves.step(
            &mut motion,
            &mut actor,
            &still,
            Powers::ALL,
            &t,
            &solids,
            DT,
        );
    }
    assert_eq!(moves.active(), Some("grapple"));
}

#[test]
fn a_move_that_ends_inside_its_zone_waits_for_the_body_to_leave_before_starting_again() {
    let solids = floor();
    let t = tuning();
    let mut actor = standing(250);
    let mut motion = Motion::new();
    let mut moves = Moves::new(vec![zone("water", 200, false)]);
    let still = Controls::default();
    moves.step(
        &mut motion,
        &mut actor,
        &still,
        Powers::ALL,
        &t,
        &solids,
        DT,
    );
    assert_eq!(moves.active(), Some("water"));
    let leap = Controls {
        jump_pressed: true,
        ..Controls::default()
    };
    moves.step(&mut motion, &mut actor, &leap, Powers::ALL, &t, &solids, DT);
    assert_eq!(moves.ended(), Some("water"));
    // Still inside, standing: the water doesn't take it back.
    for _ in 0..20 {
        moves.step(
            &mut motion,
            &mut actor,
            &still,
            Powers::ALL,
            &t,
            &solids,
            DT,
        );
        assert_eq!(moves.active(), None);
    }
    // Out of the zone and back in: it starts again.
    actor.pos.x = 600;
    moves.step(
        &mut motion,
        &mut actor,
        &still,
        Powers::ALL,
        &t,
        &solids,
        DT,
    );
    actor.pos.x = 250;
    moves.step(
        &mut motion,
        &mut actor,
        &still,
        Powers::ALL,
        &t,
        &solids,
        DT,
    );
    assert_eq!(moves.active(), Some("water"));
}
