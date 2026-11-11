//! Living Minds Phase 0 step 1: the parts a game can use separately, and their system sets.

use engine_ecs::schedule::{IntoSystem, ResMut, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_parts_are_the_ten_decided_in_their_order() {
    assert_eq!(
        Part::ALL,
        [
            Part::Feelings,
            Part::PlaceFeelings,
            Part::Relationships,
            Part::KnownEntities,
            Part::Episodes,
            Part::Gossip,
            Part::Decisions,
            Part::InnerWeather,
            Part::Planner,
            Part::Dialogue,
        ]
    );
}

#[test]
fn every_part_has_its_own_set_name_under_minds() {
    for (i, part) in Part::ALL.iter().enumerate() {
        let name = part.set_name();
        assert!(
            name.starts_with("minds.") && name.len() > "minds.".len(),
            "{part:?} has the set name {name:?}"
        );
        for other in &Part::ALL[i + 1..] {
            assert_ne!(
                name,
                other.set_name(),
                "{part:?} and {other:?} share a set name"
            );
        }
    }
}

#[test]
fn a_set_name_reads_as_words_an_error_can_show() {
    assert_eq!(Part::Feelings.set_name(), "minds.feelings");
    assert_eq!(Part::PlaceFeelings.set_name(), "minds.place_feelings");
    assert_eq!(Part::KnownEntities.set_name(), "minds.known_entities");
    assert_eq!(Part::InnerWeather.set_name(), "minds.inner_weather");
}

#[derive(Default)]
struct Log(Vec<&'static str>);

fn settle(mut log: ResMut<Log>) {
    log.0.push("settle");
}

fn socialize(mut log: ResMut<Log>) {
    log.0.push("socialize");
}

/// A game orders its own systems, and one part against another, by a part's set name.
#[test]
fn a_schedule_orders_systems_by_a_parts_set() {
    let mut world = World::new();
    world.insert_resource(Log::default());
    let mut schedule = Schedule::new();
    schedule.add(
        socialize
            .in_set(Part::Gossip.set_name())
            .after(Part::Feelings.set_name()),
    );
    schedule.add(settle.in_set(Part::Feelings.set_name()));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<Log>().unwrap().0, ["settle", "socialize"]);
}
