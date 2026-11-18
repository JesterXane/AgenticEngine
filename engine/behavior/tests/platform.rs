//! Track I step 1, the platformer navigation graph (`DECISIONS.md`, 2026-11-18, "Track I step 1,
//! the navigation graph"): surface spans from a room's solids, walk edges where spans meet, jump
//! and fall links where a creature's own movement (its `[movement]` table) can make them, and the
//! fly, cling and burrow kinds.

use engine_behavior::path::{
    Graph, LinkKind, MoveKind, MoveProfile, NavZones, PlatformGraph, SpanKind,
};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, Solids, TriggerShape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn b(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

fn room(boxes: Vec<SolidBox>) -> Solids {
    Solids::new(boxes, None, 64)
}

const HOPPER: &str = r#"
[movement]
walk = 120.0
jump_height = 64.0
jump_speed = 200.0
gravity = 2000.0
max_fall = 900.0
size = [20, 30]
kinds = ["walk", "jump"]
"#;

fn hopper() -> MoveProfile {
    MoveProfile::read(HOPPER).unwrap()
}

fn with(text: &str, key: &str, value: &str) -> MoveProfile {
    let line = text
        .lines()
        .find(|l| l.starts_with(&format!("{key} =")))
        .unwrap();
    MoveProfile::read(&text.replace(line, &format!("{key} = {value}"))).unwrap()
}

/// The floor span whose left end is at x `x`.
fn floor_at(g: &PlatformGraph, x: f64) -> u32 {
    g.spans()
        .iter()
        .position(|s| s.kind == SpanKind::Floor && (s.a.0 - x).abs() < 0.5)
        .unwrap_or_else(|| panic!("no floor from x {x}: {:?}", g.spans())) as u32
}

fn linked(g: &PlatformGraph, from: u32, to: u32, kind: LinkKind) -> bool {
    g.links()
        .iter()
        .any(|l| l.from == from && l.to == to && l.kind == kind)
}

#[test]
fn a_profile_is_read_from_its_movement_table() {
    let p = hopper();
    assert_eq!(p.size, (20, 30));
    assert_eq!(p.kinds, vec![MoveKind::Walk, MoveKind::Jump]);
    assert!((p.jump_height - 64.0).abs() < 1e-12);
    let bad = |text: &str, word: &str| {
        let e = MoveProfile::read(text).unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    bad(
        &HOPPER.replace("walk = 120.0", "walk = 120.0\nswim = 3.0"),
        "swim",
    );
    bad(&HOPPER.replace("\"jump\"]", "\"teleport\"]"), "teleport");
    bad(
        &HOPPER.replace("gravity = 2000.0", "gravity = -1.0"),
        "gravity",
    );
    bad("[movement]\nwalk = 1.0\n", "jump_height");
}

#[test]
fn floors_are_the_tops_a_creature_can_stand_on() {
    // Two grounds with a gap; a slab low over the right one, leaving no headroom under it.
    let solids = room(vec![
        b(0, 400, 300, 40),
        b(380, 400, 320, 40),
        b(500, 380, 60, 10),
    ]);
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let floors: Vec<((f64, f64), (f64, f64))> = g
        .spans()
        .iter()
        .filter(|s| s.kind == SpanKind::Floor)
        .map(|s| (s.a, s.b))
        .collect();
    assert!(
        floors.contains(&((0.0, 400.0), (300.0, 400.0))),
        "{floors:?}"
    );
    // The right ground is cut where the slab leaves less than 30 above it.
    assert!(
        floors
            .iter()
            .all(|(a, b)| !(a.1 == 400.0 && a.0 < 540.0 && b.0 > 520.0)),
        "no floor under the slab: {floors:?}"
    );
    assert!(
        floors.iter().any(|(a, _)| a.1 == 380.0),
        "the slab's own top is a floor: {floors:?}"
    );
}

#[test]
fn touching_floors_at_one_height_merge_and_meeting_floors_join_by_walking() {
    // Two boxes side by side make one floor; a step up by a ground line joins by walking.
    let solids = room(vec![b(0, 400, 100, 40), b(100, 400, 100, 40)]);
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let tops: Vec<_> = g
        .spans()
        .iter()
        .filter(|s| s.kind == SpanKind::Floor)
        .collect();
    assert_eq!(tops.len(), 1, "merged: {tops:?}");
    assert_eq!((tops[0].a, tops[0].b), ((0.0, 400.0), (200.0, 400.0)));
    let ramp = engine_physics::GroundLine::new(vec![IVec2::new(200, 400), IVec2::new(260, 370)], 1);
    let solids = solids.with_lines(vec![ramp]);
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let (flat, ramp) = (floor_at(&g, 0.0), floor_at(&g, 200.0));
    assert!(linked(&g, flat, ramp, LinkKind::Walk) && linked(&g, ramp, flat, LinkKind::Walk));
}

#[test]
fn a_gap_is_jumped_only_by_a_creature_whose_jump_carries_it_across() {
    let solids = room(vec![b(0, 400, 300, 40), b(380, 400, 320, 40)]);
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let (left, right) = (floor_at(&g, 0.0), floor_at(&g, 380.0));
    assert!(linked(&g, left, right, LinkKind::Jump) && linked(&g, right, left, LinkKind::Jump));
    let short = with(HOPPER, "jump_speed", "60.0");
    let g = PlatformGraph::build(&solids, &NavZones::default(), &short);
    assert!(
        !linked(&g, left, right, LinkKind::Jump),
        "60 a second across doesn't clear 80"
    );
    let walker = with(HOPPER, "kinds", "[\"walk\"]");
    let g = PlatformGraph::build(&solids, &NavZones::default(), &walker);
    assert!(
        g.links().iter().all(|l| l.kind != LinkKind::Jump),
        "no jump kind"
    );
}

#[test]
fn a_ledge_is_reached_only_by_a_jump_high_enough_and_a_drop_by_falling() {
    // A ledge 150 above the ground's right end; a lower floor past the ground's right end.
    let solids = room(vec![
        b(0, 400, 300, 40),
        b(300, 250, 120, 20),
        b(340, 480, 300, 40),
    ]);
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let (ground, ledge, low) = (floor_at(&g, 0.0), floor_at(&g, 300.0), floor_at(&g, 340.0));
    assert!(
        !linked(&g, ground, ledge, LinkKind::Jump),
        "64 high can't reach 150"
    );
    let high = with(HOPPER, "jump_height", "200.0");
    let g = PlatformGraph::build(&solids, &NavZones::default(), &high);
    assert!(linked(&g, ground, ledge, LinkKind::Jump), "200 high can");
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    assert!(
        linked(&g, ground, low, LinkKind::Fall),
        "drops 80 off the end"
    );
    assert!(
        !linked(&g, low, ground, LinkKind::Fall),
        "falling only goes down"
    );
}

#[test]
fn fly_zones_join_the_floors_they_touch_for_a_flyer() {
    let solids = room(vec![b(0, 400, 300, 40), b(380, 400, 320, 40)]);
    let zones = NavZones {
        fly: vec![(
            "gap".into(),
            TriggerShape::Box(Aabb::new(IVec2::new(250, 200), IVec2::new(180, 210))),
        )],
        burrow: Vec::new(),
    };
    let flyer = with(HOPPER, "kinds", "[\"walk\", \"fly\"]");
    let g = PlatformGraph::build(&solids, &zones, &flyer);
    let zone = g
        .spans()
        .iter()
        .position(|s| s.kind == SpanKind::Fly)
        .unwrap() as u32;
    let (left, right) = (floor_at(&g, 0.0), floor_at(&g, 380.0));
    assert!(linked(&g, left, zone, LinkKind::Fly) && linked(&g, zone, right, LinkKind::Fly));
    let g = PlatformGraph::build(&solids, &zones, &hopper());
    assert!(
        g.spans().iter().all(|s| s.kind != SpanKind::Fly),
        "no fly kind: no fly nodes"
    );
}

#[test]
fn a_climber_clings_to_a_wall_from_the_floor_at_its_foot_and_the_top_at_its_head() {
    // A wall rising from the ground, with a floor on top of it.
    let solids = room(vec![b(0, 400, 400, 40), b(200, 200, 40, 200)]);
    let climber = with(HOPPER, "kinds", "[\"walk\", \"cling\"]");
    let g = PlatformGraph::build(&solids, &NavZones::default(), &climber);
    let walls: Vec<u32> = (0..g.node_count())
        .filter(|&i| matches!(g.spans()[i as usize].kind, SpanKind::Wall { .. }))
        .collect();
    assert!(walls.len() >= 2, "both faces: {:?}", g.spans());
    let ground_left = floor_at(&g, 0.0);
    let top = floor_at(&g, 200.0);
    assert!(
        walls
            .iter()
            .any(|&w| linked(&g, ground_left, w, LinkKind::Cling)
                && linked(&g, w, top, LinkKind::Cling)),
        "up the wall's left face onto its top: {:?}",
        g.links()
    );
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    assert!(
        g.spans()
            .iter()
            .all(|s| !matches!(s.kind, SpanKind::Wall { .. }))
    );
}

#[test]
fn a_burrower_digs_between_floors_in_the_same_burrowable_ground() {
    let solids = room(vec![b(0, 400, 300, 40), b(380, 400, 320, 40)]);
    let zones = NavZones {
        fly: Vec::new(),
        burrow: vec![(
            "soft earth".into(),
            TriggerShape::Box(Aabb::new(IVec2::new(200, 380), IVec2::new(300, 100))),
        )],
    };
    let digger = with(HOPPER, "kinds", "[\"walk\", \"burrow\"]");
    let g = PlatformGraph::build(&solids, &zones, &digger);
    let zone = g
        .spans()
        .iter()
        .position(|s| s.kind == SpanKind::Burrow)
        .unwrap() as u32;
    assert_eq!(g.spans()[zone as usize].zone.as_deref(), Some("soft earth"));
    let (left, right) = (floor_at(&g, 0.0), floor_at(&g, 380.0));
    for floor in [left, right] {
        assert!(
            linked(&g, floor, zone, LinkKind::Burrow) && linked(&g, zone, floor, LinkKind::Burrow)
        );
    }
    let g = PlatformGraph::build(&solids, &zones, &hopper());
    assert!(g.spans().iter().all(|s| s.kind != SpanKind::Burrow));
}

#[test]
fn the_graph_is_searchable_and_the_same_every_build() {
    let solids = room(vec![b(0, 400, 300, 40), b(380, 400, 320, 40)]);
    let build = || PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let (a, b) = (build(), build());
    assert_eq!(a.spans(), b.spans());
    assert_eq!(a.links(), b.links());
    let mut out = Vec::new();
    a.neighbors(floor_at(&a, 0.0), &mut out);
    assert!(
        out.iter()
            .any(|&(n, cost)| n == floor_at(&a, 380.0) && cost > 0)
    );
}

#[test]
fn a_ceiling_over_the_gap_blocks_the_jump_its_arc_would_hit() {
    // A slab over the gap, low enough that the 64-high arc's box (30 tall) meets it.
    let solids = room(vec![
        b(0, 400, 300, 40),
        b(380, 400, 320, 40),
        b(270, 330, 140, 10),
    ]);
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let (left, right) = (floor_at(&g, 0.0), floor_at(&g, 380.0));
    assert!(!linked(&g, left, right, LinkKind::Jump), "{:?}", g.links());
}

#[test]
fn a_link_costs_the_milliseconds_its_move_takes() {
    // Middle of the flat (100, 400) to where it meets the ramp (200, 400), 100 units, then up the
    // ramp to its middle (230, 385), 33.54: 133.54 units at 120 a second is 1112.8 ms, so 1113.
    let ramp = engine_physics::GroundLine::new(vec![IVec2::new(200, 400), IVec2::new(260, 370)], 1);
    let solids = room(vec![b(0, 400, 200, 40)]).with_lines(vec![ramp]);
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let (flat, up) = (floor_at(&g, 0.0), floor_at(&g, 200.0));
    let walk = g
        .links()
        .iter()
        .find(|l| l.from == flat && l.to == up && l.kind == LinkKind::Walk)
        .unwrap();
    assert_eq!(walk.cost, 1113);
    assert_eq!((walk.leave, walk.arrive), ((200.0, 400.0), (200.0, 400.0)));
    // The heuristic never overestimates: straight line over top speed.
    assert!(g.heuristic(flat, up) <= walk.cost);
}

#[test]
fn tiles_make_floors_too() {
    let map = engine_physics::TileMap::from_rows(
        IVec2::new(0, 0),
        IVec2::new(32, 32),
        &["......", "##..##"],
        1,
    );
    let solids = Solids::new(Vec::new(), Some(map), 64);
    let g = PlatformGraph::build(&solids, &NavZones::default(), &hopper());
    let (left, right) = (floor_at(&g, 0.0), floor_at(&g, 128.0));
    assert_eq!(g.spans()[left as usize].b, (64.0, 32.0), "two tiles merged");
    assert!(
        linked(&g, left, right, LinkKind::Jump),
        "a 64 gap is jumped"
    );
}

#[test]
fn the_profile_sits_beside_other_tables_in_a_creatures_file() {
    let file = format!("[target]\nhealth = 4\n\n[[hurt]]\nname = \"shell\"\n{HOPPER}");
    assert_eq!(MoveProfile::read(&file).unwrap(), hopper());
    assert!(
        MoveProfile::read("[target]\nhealth = 4\n")
            .unwrap_err()
            .contains("[movement]")
    );
}
