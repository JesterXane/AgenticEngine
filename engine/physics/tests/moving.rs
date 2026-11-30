//! Track B3a, moving solids (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"):
//! Thorson's model. A box moved by whole units (x first, then y) carries each actor standing on it
//! by the same amount, through the actor's own collision; pushes each actor its new place overlaps;
//! and reports an actor it can't push clear as squished, leaving it where it is for the game.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, SolidBox, SolidHandle, Solids, Squish};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn b(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// A floor at y 200, a wall from x 300, and a platform 100 wide with its top at y 100.
fn room() -> (Solids, SolidHandle) {
    let mut solids = Solids::new(
        vec![b(-500, 200, 1000, 50), b(300, -500, 50, 1000)],
        None,
        32,
    );
    let platform = solids.add_box(b(0, 100, 100, 20));
    (solids, platform)
}

fn actor(x: i32, y: i32) -> Actor {
    Actor::new(IVec2::new(x, y), IVec2::new(10, 20), 1, u32::MAX)
}

#[test]
fn a_rider_is_carried() {
    let (mut solids, platform) = room();
    let mut rider = actor(40, 80);
    let squished = solids.move_solid(platform, IVec2::new(30, -5), &mut [&mut rider]);
    assert!(squished.is_empty());
    assert_eq!(rider.pos, IVec2::new(70, 75), "moved with it");
    assert_eq!(
        solids.box_of(platform).unwrap().aabb.pos,
        IVec2::new(30, 95)
    );
    // Down too: still standing on it.
    solids.move_solid(platform, IVec2::new(0, 7), &mut [&mut rider]);
    assert_eq!(rider.pos.y + 20, 102);
}

#[test]
fn an_actor_in_the_way_is_pushed_and_others_are_left() {
    let (mut solids, platform) = room();
    let mut beside = actor(105, 100);
    let mut above = actor(40, 50);
    solids.move_solid(platform, IVec2::new(20, 0), &mut [&mut beside, &mut above]);
    assert_eq!(beside.pos.x, 120, "pushed to the platform's new edge");
    assert_eq!(above.pos, IVec2::new(40, 50), "not standing on it: left");
    // A lift rising into an actor above lifts it.
    let mut low = actor(40, 75);
    solids.move_solid(platform, IVec2::new(0, -10), &mut [&mut low]);
    assert_eq!(low.pos.y + 20, 90);
}

#[test]
fn an_actor_pushed_into_a_wall_is_squished() {
    let (mut solids, platform) = room();
    let mut caught = actor(280, 100);
    // Platform to x 195..295, the actor (280..290) pushed to 295, wall at 300: room for 5 only.
    let squished = solids.move_solid(platform, IVec2::new(195, 0), &mut [&mut caught]);
    assert_eq!(
        squished,
        vec![Squish {
            actor: 0,
            solid: platform
        }]
    );
    assert!(
        solids.collides(&caught.aabb(), u32::MAX),
        "left overlapping for the game"
    );
}

#[test]
fn a_rider_carried_into_a_wall_stays_against_it() {
    let (mut solids, platform) = room();
    let mut rider = actor(85, 80);
    let squished = solids.move_solid(platform, IVec2::new(250, 0), &mut [&mut rider]);
    assert!(squished.is_empty(), "a rider blocked is not squished");
    assert_eq!(rider.pos.x + 10, 300, "against the wall");
}

#[test]
fn a_one_way_box_carries_and_lifts_but_doesnt_push_sideways() {
    let (mut solids, platform) = room();
    solids.set_one_way(platform, true);
    let mut rider = actor(40, 80);
    let mut beside = actor(105, 100);
    solids.move_solid(platform, IVec2::new(20, 0), &mut [&mut rider, &mut beside]);
    assert_eq!(rider.pos.x, 60);
    assert_eq!(beside.pos.x, 105, "passed through, not pushed");
}

/// The replay: a lift going right 120 units and back, rising and falling 30 units at a time, with a
/// rider, and pushing a floating actor in front of it as it goes right; its state hashed every 10 steps. Recorded on its first run (2026-11-30).
#[test]
fn a_lift_with_a_rider_replays() {
    const GOLDEN: u64 = 0x372b_12c6_3daa_5e38;
    let (mut solids, platform) = room();
    let mut rider = actor(40, 80);
    // Tall enough to span the lift's whole rise and fall (y 70 to 120).
    let mut floater = Actor::new(IVec2::new(110, 60), IVec2::new(10, 60), 1, u32::MAX);
    let mut hasher = StateHasher::new();
    for step in 0..240 {
        let dy = if (step / 30) % 2 == 0 { -1 } else { 1 };
        let dx = if step < 120 { 1 } else { -1 };
        let squished = solids.move_solid(
            platform,
            IVec2::new(dx, dy),
            &mut [&mut rider, &mut floater],
        );
        assert!(squished.is_empty());
        rider.move_y(2.0, &solids);
        if step % 10 == 9 {
            rider.hash_state(&mut hasher);
            floater.hash_state(&mut hasher);
            solids
                .box_of(platform)
                .unwrap()
                .aabb
                .pos
                .hash_state(&mut hasher);
        }
    }
    let top = solids.box_of(platform).unwrap().aabb.pos.y;
    assert_eq!(rider.pos.y + 20, top, "still riding at the end");
    assert_eq!(
        floater.pos.x, 220,
        "pushed 110 to the lift's furthest right edge, then left"
    );
    assert_eq!(hasher.finish(), GOLDEN, "got {:#x}", hasher.finish());
}
