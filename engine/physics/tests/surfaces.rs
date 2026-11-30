//! Track B5b, surface tags (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"):
//! no-cling, slippery and hazard on any solid box or tile, read back for whatever a query or move
//! met.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, SolidId, SolidRef, Solids, Surface, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn solid(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

#[test]
fn a_boxs_tags_are_set_and_read() {
    let mut solids = Solids::new(vec![solid(0, 0, 10, 10)], None, 32);
    let ice = solids.add_box(solid(20, 0, 10, 10));
    assert_eq!(solids.surface_at(SolidRef::Box(ice.id())), Surface::NONE);
    solids.set_surface(ice, Surface::SLIPPERY | Surface::NO_CLING);
    let s = solids.surface_at(SolidRef::Box(ice.id()));
    assert!(s.has(Surface::SLIPPERY) && s.has(Surface::NO_CLING) && !s.has(Surface::HAZARD));
    assert_eq!(solids.surface_at(SolidRef::Box(SolidId(0))), Surface::NONE);
    // A box added in a reused slot has none.
    solids.remove_box(ice);
    let again = solids.add_box(solid(20, 0, 10, 10));
    assert_eq!(solids.surface_at(SolidRef::Box(again.id())), Surface::NONE);
}

#[test]
fn a_tiles_tags_are_set_and_read() {
    let mut map = TileMap::new(IVec2::new(0, 0), IVec2::new(10, 10), 4, 4, 1);
    map.set(1, 2, true);
    map.set_surface(1, 2, Surface::HAZARD);
    assert_eq!(map.surface(1, 2), Surface::HAZARD);
    let solids = Solids::new(Vec::new(), Some(map.clone()), 32);
    assert_eq!(
        solids.surface_at(SolidRef::Tile { row: 2, col: 1 }),
        Surface::HAZARD
    );
    // Setting the tile again clears its tags.
    map.set(1, 2, true);
    assert_eq!(map.surface(1, 2), Surface::NONE);
}
