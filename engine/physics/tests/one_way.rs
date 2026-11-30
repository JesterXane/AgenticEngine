//! Track B2a, one-way solids (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"):
//! a box or tile marked one-way stops an actor's move only from above, when its feet were at or
//! above the top before the move; queries count it only on its top row, so standing on it is
//! ground and passing up through it is not a wall; an actor dropping through ignores it.

use engine_core::state_hash::StateHasher;
use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, SolidBox, SolidRef, Solids, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ALL: u32 = u32::MAX;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

/// A floor at y 200, and a one-way ledge 100 wide, 20 deep, its top at y 100.
fn room() -> Solids {
    let floor = SolidBox {
        aabb: b(-100, 200, 400, 50),
        layer: 1,
        height: None,
    };
    let mut solids = Solids::new(vec![floor], None, 32);
    let ledge = solids.add_box(SolidBox {
        aabb: b(0, 100, 100, 20),
        layer: 1,
        height: None,
    });
    solids.set_one_way(ledge, true);
    assert!(solids.is_one_way(ledge));
    solids
}

fn actor(x: i32, y: i32) -> Actor {
    Actor::new(IVec2::new(x, y), IVec2::new(10, 20), 1, ALL)
}

#[test]
fn a_one_way_box_stops_a_fall_from_above() {
    let solids = room();
    let mut a = actor(40, 50);
    let hit = a.move_y(100.0, &solids);
    assert!(hit.is_some());
    assert_eq!(a.pos.y + a.size.y, 100, "feet on the ledge's top");
    // Standing on it is ground; a move of no whole unit down meets it.
    assert!(solids.collides(&a.aabb().shifted(IVec2::new(0, 1)), ALL));
    assert!(a.move_y(0.5, &solids).is_some());
}

#[test]
fn it_lets_an_actor_up_through_and_sideways_through() {
    let solids = room();
    // From below the floor-level gap: up through the ledge.
    let mut a = actor(40, 150);
    assert!(a.move_y(-120.0, &solids).is_none());
    assert_eq!(a.pos.y, 30);
    // Half inside it: sideways moves pass, and it isn't a wall to a query.
    let mut a = actor(-30, 95);
    assert!(!solids.collides(&a.aabb().shifted(IVec2::new(40, 0)), ALL));
    assert!(a.move_x(60.0, &solids).is_none());
    assert_eq!(a.pos.x, 30);
    // Feet below its top: falling on, it is passed (the feet weren't above it).
    let mut a = actor(40, 85);
    assert!(a.move_y(60.0, &solids).is_none());
}

#[test]
fn a_dropping_actor_falls_through() {
    let solids = room();
    let mut a = actor(40, 80);
    a.drop_through = true;
    assert!(a.move_y(150.0, &solids).is_some(), "the floor stops it");
    assert_eq!(a.pos.y + a.size.y, 200);
}

#[test]
fn a_one_way_tile_acts_the_same() {
    // Tiles 20 units; row 5 (y 100 to 120) holds one one-way tile at column 2 (x 40 to 60).
    let mut map = TileMap::new(IVec2::new(0, 0), IVec2::new(20, 20), 10, 10, 1);
    map.set(2, 5, true);
    map.set_one_way(2, 5, true);
    assert!(map.is_one_way(2, 5));
    let solids = Solids::new(Vec::new(), Some(map), 32);
    let mut a = actor(45, 50);
    assert_eq!(
        a.move_y(100.0, &solids).map(|h| h.solid),
        Some(SolidRef::Tile { row: 5, col: 2 })
    );
    assert_eq!(a.pos.y + a.size.y, 100);
    let mut a = actor(45, 150);
    assert!(a.move_y(-120.0, &solids).is_none(), "up through it");
    // Setting the tile again clears one-way, as setting a slope does.
    let mut map = TileMap::new(IVec2::new(0, 0), IVec2::new(20, 20), 10, 10, 1);
    map.set(2, 5, true);
    map.set_one_way(2, 5, true);
    map.set(2, 5, true);
    assert!(!map.is_one_way(2, 5));
}

#[test]
fn a_reused_slot_is_not_one_way() {
    let mut solids = room();
    let h = solids.handle(engine_physics::SolidId(1)).unwrap();
    solids.remove_box(h);
    let again = solids.add_box(SolidBox {
        aabb: b(0, 100, 100, 20),
        layer: 1,
        height: None,
    });
    assert!(!solids.is_one_way(again));
}

/// The replay test: a body jumping onto the ledge, standing, dropping through and landing on the
/// floor, its state hashed every 10 steps. Recorded on its first run (2026-11-30).
#[test]
fn the_hop_and_drop_replays() {
    const GOLDEN: u64 = 0x0488_a1d0_653d_e472;
    let solids = room();
    let mut a = actor(-40, 180);
    let mut vy = 0.0;
    let mut hasher = StateHasher::new();
    for step in 0..120 {
        if step == 20 {
            vy = -11.0;
        }
        if step == 69 {
            assert_eq!(a.pos.y + a.size.y, 100, "standing on the ledge at x {}", a.pos.x);
        }
        if step == 70 {
            a.drop_through = true;
        }
        vy += 0.4;
        if step < 55 {
            a.move_x(1.6, &solids);
        }
        if a.move_y(vy, &solids).is_some() {
            vy = 0.0;
        }
        if step % 10 == 9 {
            use engine_core::state_hash::StateHash;
            a.hash_state(&mut hasher);
        }
    }
    assert_eq!(a.pos.y + a.size.y, 200, "on the floor at the end");
    assert_eq!(hasher.finish(), GOLDEN, "got {:#x}", hasher.finish());
}
