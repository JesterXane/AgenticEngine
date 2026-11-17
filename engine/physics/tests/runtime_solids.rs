//! Track B1a, runtime solid boxes (`DECISIONS.md`, 2026-11-17, "Track B beside lanternfold's
//! ECS port" and "Track B and lanternfold's ECS port: the plans"): boxes added, removed, enabled
//! or disabled and moved by generational handle, without rebuilding `Solids`, answering every
//! query and move as a full rebuild over the same boxes would.

use engine_core::rng::Pcg32;
use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, SolidBox, SolidHandle, SolidId, SolidRef, Solids};
use std::collections::BTreeMap;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ALL: u32 = u32::MAX;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn solid(aabb: Aabb) -> SolidBox {
    SolidBox {
        aabb,
        layer: 1,
        height: None,
    }
}

fn ids(found: Vec<SolidRef>) -> Vec<u32> {
    found
        .into_iter()
        .filter_map(|r| match r {
            SolidRef::Box(SolidId(id)) => Some(id),
            _ => None,
        })
        .collect()
}

#[test]
fn an_added_box_is_found_and_a_removed_one_is_not() {
    let mut solids = Solids::new(vec![solid(b(0, 0, 10, 10))], None, 16);
    let door = solids.add_box(solid(b(40, 0, 10, 40)));
    assert_eq!(door.id(), SolidId(1));
    assert_eq!(ids(solids.query(&b(35, 5, 10, 10), ALL)), [1]);
    solids.remove_box(door);
    assert!(solids.query(&b(35, 5, 10, 10), ALL).is_empty());
    assert!(!solids.is_live(door));
    assert_eq!(
        ids(solids.query(&b(-5, -5, 10, 10), ALL)),
        [0],
        "the first box stays"
    );
}

#[test]
fn a_disabled_box_keeps_its_handle_and_id_but_blocks_nothing() {
    let mut solids = Solids::new(Vec::new(), None, 16);
    let fold = solids.add_box(solid(b(0, 0, 32, 8)));
    solids.set_enabled(fold, false);
    assert!(solids.is_live(fold) && !solids.is_enabled(fold));
    assert!(!solids.collides(&b(4, 2, 4, 4), ALL));
    solids.set_enabled(fold, true);
    assert_eq!(ids(solids.query(&b(4, 2, 4, 4), ALL)), [fold.id().0]);
}

#[test]
fn a_moved_box_is_found_only_where_it_is() {
    let mut solids = Solids::new(Vec::new(), None, 16);
    let lift = solids.add_box(solid(b(0, 0, 20, 4)));
    solids.move_box(lift, b(0, -100, 20, 4));
    assert!(!solids.collides(&b(5, 0, 4, 4), ALL));
    assert!(solids.collides(&b(5, -99, 4, 2), ALL));
    assert_eq!(solids.box_of(lift).map(|s| s.aabb), Some(b(0, -100, 20, 4)));
}

#[test]
fn boxes_given_to_new_have_handles_of_their_own() {
    let solids = Solids::new(vec![solid(b(0, 0, 4, 4)), solid(b(9, 0, 4, 4))], None, 16);
    let second = solids.handle(SolidId(1)).expect("a live box");
    assert_eq!(second.id(), SolidId(1));
    assert!(solids.handle(SolidId(2)).is_none());
}

#[test]
fn a_freed_slot_is_reused_lowest_first_with_a_new_generation() {
    let mut solids = Solids::new(Vec::new(), None, 16);
    let a = solids.add_box(solid(b(0, 0, 4, 4)));
    let c = solids.add_box(solid(b(10, 0, 4, 4)));
    let d = solids.add_box(solid(b(20, 0, 4, 4)));
    solids.remove_box(c);
    solids.remove_box(a);
    let e = solids.add_box(solid(b(30, 0, 4, 4)));
    assert_eq!(e.id(), a.id(), "the lowest free slot");
    assert_ne!(e, a, "a new generation");
    assert!(!solids.is_live(a) && solids.is_live(e) && solids.is_live(d));
    assert_eq!(solids.add_box(solid(b(40, 0, 4, 4))).id(), c.id());
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "stale")]
fn a_stale_handle_is_an_error_in_debug_builds() {
    let mut solids = Solids::new(Vec::new(), None, 16);
    let a = solids.add_box(solid(b(0, 0, 4, 4)));
    solids.remove_box(a);
    let _reused = solids.add_box(solid(b(50, 50, 4, 4)));
    solids.move_box(a, b(0, 0, 8, 8));
}

#[test]
fn a_box_added_far_outside_the_grid_or_to_empty_solids_is_found() {
    let mut empty = Solids::new(Vec::new(), None, 16);
    let far = empty.add_box(solid(b(5000, -3000, 10, 10)));
    assert_eq!(ids(empty.query(&b(5002, -2998, 2, 2), ALL)), [far.id().0]);
    let mut solids = Solids::new(vec![solid(b(0, 0, 10, 10))], None, 16);
    solids.add_box(solid(b(-900, 700, 30, 30)));
    assert!(solids.collides(&b(-890, 710, 2, 2), ALL));
    assert!(solids.collides(&b(2, 2, 2, 2), ALL));
}

#[test]
fn the_overlay_and_callers_see_only_live_enabled_boxes() {
    let mut solids = Solids::new(vec![solid(b(0, 0, 4, 4))], None, 16);
    let gone = solids.add_box(solid(b(10, 0, 4, 4)));
    let off = solids.add_box(solid(b(20, 0, 4, 4)));
    solids.remove_box(gone);
    solids.set_enabled(off, false);
    let live: Vec<(SolidId, Aabb)> = solids.live_boxes().map(|(id, s)| (id, s.aabb)).collect();
    assert_eq!(live, [(SolidId(0), b(0, 0, 4, 4))]);
}

/// What a set of boxes answers, named by the boxes themselves rather than their ids: for each
/// probe, the boxes it overlaps; for each actor move, where the actor ends and what it hit.
fn answers(solids: &Solids, probes: &[Aabb], by_id: &BTreeMap<u32, Aabb>) -> Vec<String> {
    let name = |r: &SolidRef| match r {
        SolidRef::Box(SolidId(id)) => format!("{:?}", by_id[id]),
        other => format!("{other:?}"),
    };
    let mut out = Vec::new();
    for probe in probes {
        let mut found: Vec<String> = solids.query(probe, ALL).iter().map(name).collect();
        found.sort();
        out.push(format!("query {probe:?}: {found:?}"));
        let mut actor = Actor::new(probe.pos, IVec2::new(6, 6), 1, ALL);
        if !solids.collides(&actor.aabb(), ALL) {
            let hit_x = actor.move_x(37.0, solids).map(|h| name(&h.solid));
            let hit_y = actor.move_y(-23.0, solids).map(|h| name(&h.solid));
            out.push(format!("move to {:?}: {hit_x:?} {hit_y:?}", actor.aabb()));
        }
    }
    out
}

#[test]
fn thousands_of_random_edits_answer_as_a_full_rebuild_does() {
    let mut rng = Pcg32::new(17, 3);
    let range = |rng: &mut Pcg32, lo: i32, hi: i32| lo + rng.below((hi - lo) as u32) as i32;
    let random_box = |rng: &mut Pcg32| {
        let (x, y) = (range(rng, -300, 300), range(rng, -300, 300));
        b(x, y, range(rng, 0, 60), range(rng, 0, 60))
    };
    let mut solids = Solids::new(
        (0..8).map(|_| solid(random_box(&mut rng))).collect(),
        None,
        32,
    );
    let mut handles: Vec<SolidHandle> =
        (0..8).map(|i| solids.handle(SolidId(i)).unwrap()).collect();
    for edit in 0..2000 {
        match rng.below(5) {
            0 | 1 => handles.push(solids.add_box(solid(random_box(&mut rng)))),
            2 if !handles.is_empty() => {
                let i = rng.below(handles.len() as u32) as usize;
                solids.remove_box(handles.swap_remove(i));
            }
            3 if !handles.is_empty() => {
                let h = handles[rng.below(handles.len() as u32) as usize];
                let on = rng.below(2) == 0;
                solids.set_enabled(h, on);
            }
            _ if !handles.is_empty() => {
                let h = handles[rng.below(handles.len() as u32) as usize];
                let to = random_box(&mut rng);
                solids.move_box(h, to);
            }
            _ => {}
        }
        if edit % 25 != 0 {
            continue;
        }
        let live: Vec<(SolidId, SolidBox)> = solids.live_boxes().map(|(id, s)| (id, *s)).collect();
        let rebuilt = Solids::new(live.iter().map(|(_, s)| *s).collect(), None, 32);
        let edited_ids: BTreeMap<u32, Aabb> = live.iter().map(|(id, s)| (id.0, s.aabb)).collect();
        let rebuilt_ids: BTreeMap<u32, Aabb> = live
            .iter()
            .enumerate()
            .map(|(i, (_, s))| (i as u32, s.aabb))
            .collect();
        let probes: Vec<Aabb> = (0..20).map(|_| random_box(&mut rng)).collect();
        assert_eq!(
            answers(&solids, &probes, &edited_ids),
            answers(&rebuilt, &probes, &rebuilt_ids),
            "after edit {edit}"
        );
    }
}

#[test]
fn the_same_edits_give_the_same_ids() {
    let run = || {
        let mut solids = Solids::new(Vec::new(), None, 16);
        let mut made = Vec::new();
        for i in 0..20 {
            let h = solids.add_box(solid(b(i * 7, 0, 5, 5)));
            if i % 3 == 0 {
                solids.remove_box(h);
            } else {
                made.push(h);
            }
        }
        made
    };
    assert_eq!(run(), run());
}
