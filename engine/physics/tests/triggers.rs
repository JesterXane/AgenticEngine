//! Track B4b, the trigger set (`DECISIONS.md`, 2026-11-17, "Track B4b, the trigger set"):
//! triggers added, removed, enabled or disabled and moved by generational handle; each step the
//! game gives its actors (key, box, layer) and gets enter, stay and exit events in a fixed order,
//! every enter matched by an exit.

use engine_core::rng::Pcg32;
use engine_core::vec::IVec2;
use engine_physics::{
    Aabb, Circle, Trigger, TriggerActor, TriggerEvent, TriggerId, TriggerPhase, TriggerShape,
    Triggers,
};
use std::collections::BTreeSet;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WANDERER: u32 = 1 << 0;
const CREATURES: u32 = 1 << 1;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn exit_area(mask: u32) -> Trigger {
    Trigger {
        shape: TriggerShape::Box(b(100, 0, 20, 100)),
        mask,
    }
}

fn actor(key: u64, x: i32, layer: u32) -> TriggerActor {
    TriggerActor {
        key,
        aabb: b(x, 50, 10, 20),
        layer,
    }
}

fn ev(trigger: TriggerId, actor: u64, phase: TriggerPhase) -> TriggerEvent {
    TriggerEvent {
        trigger,
        actor,
        phase,
    }
}

#[test]
fn an_actor_enters_stays_and_exits() {
    let mut triggers = Triggers::new();
    let exit = triggers.add(exit_area(WANDERER)).id();
    assert!(
        triggers.step(&[actor(7, 0, WANDERER)]).is_empty(),
        "outside"
    );
    assert_eq!(
        triggers.step(&[actor(7, 95, WANDERER)]),
        [ev(exit, 7, TriggerPhase::Enter)]
    );
    assert_eq!(
        triggers.step(&[actor(7, 100, WANDERER)]),
        [ev(exit, 7, TriggerPhase::Stay)]
    );
    assert_eq!(
        triggers.step(&[actor(7, 120, WANDERER)]),
        [ev(exit, 7, TriggerPhase::Exit)],
        "touching the far edge is outside"
    );
    assert!(triggers.step(&[actor(7, 200, WANDERER)]).is_empty());
}

#[test]
fn a_trigger_reports_only_the_actor_layers_in_its_mask() {
    let mut triggers = Triggers::new();
    let exit = triggers.add(exit_area(WANDERER)).id();
    let plate = triggers.add(exit_area(WANDERER | CREATURES)).id();
    let events = triggers.step(&[actor(1, 105, WANDERER), actor(2, 105, CREATURES)]);
    assert_eq!(
        events,
        [
            ev(exit, 1, TriggerPhase::Enter),
            ev(plate, 1, TriggerPhase::Enter),
            ev(plate, 2, TriggerPhase::Enter),
        ]
    );
}

#[test]
fn events_come_sorted_by_trigger_then_actor_whatever_the_actors_order() {
    let mut triggers = Triggers::new();
    let a = triggers.add(exit_area(WANDERER)).id();
    let c = triggers
        .add(Trigger {
            shape: TriggerShape::Circle(Circle::new(IVec2::new(110, 60), 40).unwrap()),
            mask: WANDERER,
        })
        .id();
    let actors = [actor(9, 105, WANDERER), actor(3, 105, WANDERER)];
    let mut reversed = actors;
    reversed.reverse();
    let mut other = Triggers::new();
    other.add(exit_area(WANDERER));
    other.add(Trigger {
        shape: TriggerShape::Circle(Circle::new(IVec2::new(110, 60), 40).unwrap()),
        mask: WANDERER,
    });
    let want = [
        ev(a, 3, TriggerPhase::Enter),
        ev(a, 9, TriggerPhase::Enter),
        ev(c, 3, TriggerPhase::Enter),
        ev(c, 9, TriggerPhase::Enter),
    ];
    assert_eq!(triggers.step(&actors), want);
    assert_eq!(other.step(&reversed), want);
}

#[test]
fn removing_disabling_or_moving_a_trigger_reports_exits_for_those_inside() {
    for how in ["remove", "disable", "move"] {
        let mut triggers = Triggers::new();
        let h = triggers.add(exit_area(WANDERER));
        let inside = [actor(4, 105, WANDERER)];
        triggers.step(&inside);
        match how {
            "remove" => triggers.remove(h),
            "disable" => triggers.set_enabled(h, false),
            _ => triggers.set_shape(h, TriggerShape::Box(b(500, 0, 20, 100))),
        }
        assert_eq!(
            triggers.step(&inside),
            [ev(h.id(), 4, TriggerPhase::Exit)],
            "{how}"
        );
        assert!(triggers.step(&inside).is_empty(), "{how}: once");
    }
}

#[test]
fn a_reused_slot_exits_the_old_trigger_before_the_new_one_enters() {
    let mut triggers = Triggers::new();
    let old = triggers.add(exit_area(WANDERER));
    let inside = [actor(4, 105, WANDERER)];
    triggers.step(&inside);
    triggers.remove(old);
    let new = triggers.add(exit_area(WANDERER));
    assert_eq!(new.id(), old.id(), "the slot is reused");
    assert_ne!(new, old);
    assert_eq!(
        triggers.step(&inside),
        [
            ev(old.id(), 4, TriggerPhase::Exit),
            ev(new.id(), 4, TriggerPhase::Enter)
        ]
    );
}

#[test]
fn an_actor_no_longer_given_exits() {
    let mut triggers = Triggers::new();
    let exit = triggers.add(exit_area(WANDERER)).id();
    triggers.step(&[actor(4, 105, WANDERER), actor(5, 105, WANDERER)]);
    assert_eq!(
        triggers.step(&[actor(5, 105, WANDERER)]),
        [
            ev(exit, 4, TriggerPhase::Exit),
            ev(exit, 5, TriggerPhase::Stay)
        ]
    );
}

#[test]
fn a_disabled_trigger_sees_no_one_until_enabled() {
    let mut triggers = Triggers::new();
    let h = triggers.add(exit_area(WANDERER));
    triggers.set_enabled(h, false);
    let inside = [actor(4, 105, WANDERER)];
    assert!(triggers.step(&inside).is_empty());
    triggers.set_enabled(h, true);
    assert_eq!(triggers.step(&inside), [ev(h.id(), 4, TriggerPhase::Enter)]);
    assert!(triggers.is_live(h) && triggers.is_enabled(h));
    assert_eq!(triggers.get(h).map(|t| t.mask), Some(WANDERER));
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "stale")]
fn a_stale_handle_is_an_error_in_debug_builds() {
    let mut triggers = Triggers::new();
    let h = triggers.add(exit_area(WANDERER));
    triggers.remove(h);
    triggers.set_enabled(h, false);
}

#[test]
#[should_panic(expected = "twice")]
fn an_actor_key_given_twice_in_a_step_is_an_error() {
    let mut triggers = Triggers::new();
    triggers.add(exit_area(WANDERER));
    triggers.step(&[actor(4, 105, WANDERER), actor(4, 0, WANDERER)]);
}

#[test]
fn every_enter_is_matched_by_an_exit_over_random_play() {
    let mut rng = Pcg32::new(11, 2);
    let mut triggers = Triggers::new();
    let mut handles = Vec::new();
    let mut inside: BTreeSet<(TriggerId, u64)> = BTreeSet::new();
    for step in 0..3000 {
        match rng.below(8) {
            0 => {
                let x = rng.below(400) as i32;
                handles.push(triggers.add(Trigger {
                    shape: TriggerShape::Box(b(x, 0, 60, 100)),
                    mask: WANDERER,
                }));
            }
            1 if !handles.is_empty() => {
                let i = rng.below(handles.len() as u32) as usize;
                triggers.remove(handles.swap_remove(i));
            }
            2 if !handles.is_empty() => {
                let h = handles[rng.below(handles.len() as u32) as usize];
                let on = rng.below(2) == 0;
                triggers.set_enabled(h, on);
            }
            _ => {}
        }
        let actors: Vec<TriggerActor> = (0..rng.below(4) as u64)
            .map(|key| actor(key, rng.below(460) as i32, WANDERER))
            .collect();
        for e in triggers.step(&actors) {
            let pair = (e.trigger, e.actor);
            match e.phase {
                TriggerPhase::Enter => assert!(inside.insert(pair), "step {step}: entered twice"),
                TriggerPhase::Stay => {
                    assert!(inside.contains(&pair), "step {step}: stay unentered")
                }
                TriggerPhase::Exit => assert!(inside.remove(&pair), "step {step}: exit unentered"),
            }
        }
    }
    // Everyone leaves: every pair still inside exits.
    for h in handles {
        triggers.remove(h);
    }
    for e in triggers.step(&[]) {
        assert_eq!(e.phase, TriggerPhase::Exit);
        assert!(inside.remove(&(e.trigger, e.actor)));
    }
    assert!(inside.is_empty());
}
