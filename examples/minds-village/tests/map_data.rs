//! The walkable village, map build 8: the map village's own documents (`DECISIONS.md`, Nov 16,
//! "map build 8, the village on the map": "Add warmth and privacy"; "warmth and privacy").
//! Until the map's new script replaces the plan's, the map village reads five documents of its
//! own under `data/map/`: the plan's, with warmth, privacy and the doors added. The plan village
//! reads the plan's as before.

use engine_ecs::query::Query;
use engine_ecs::schedule::{ResMut, Schedule};
use engine_minds::data::FeelingsSchema;
use engine_minds::setup::Loaded;
use engine_minds::standing::DoorOf;
use minds_village::sim::{Village, documents, map_documents};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn map_loaded() -> Loaded {
    Loaded::parse(&map_documents()).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// Warmth is a need that falls only out of doors, half in five game minutes; privacy a mood a
/// crowd of five or more raises.
#[test]
fn warmth_and_privacy_are_in_the_map_villages_feelings() {
    let feelings = FeelingsSchema::parse(map_documents().feelings).unwrap();
    let warmth = feelings
        .drives()
        .iter()
        .find(|drive| drive.name == "warmth")
        .expect("warmth");
    assert!(warmth.outdoors);
    assert!((warmth.rate_per_second - std::f64::consts::LN_2 / 300.0).abs() < 1.0e-12);
    let private = feelings
        .moods()
        .iter()
        .position(|mood| mood.name == "private")
        .expect("privacy");
    assert_eq!(
        feelings
            .mood_crowd(private)
            .expect("a crowd raises it")
            .from,
        5
    );
    // The plan village's feelings are as they were.
    let plan = FeelingsSchema::parse(documents().feelings).unwrap();
    assert!(plan.drives().iter().all(|drive| drive.name != "warmth"));
    assert!(plan.moods().iter().all(|mood| mood.name != "private"));
}

/// A quarrel had, a quarrel seen and the wolf's fright each raise privacy.
#[test]
fn a_quarrel_and_a_fright_raise_privacy() {
    let documents = map_documents();
    let quarrel = documents
        .affordances
        .split("\"action\": \"quarrel\"")
        .nth(1)
        .unwrap();
    let quarrel = &quarrel[..quarrel.find("\"joining\"").unwrap()];
    assert_eq!(
        quarrel.matches("\"private\": 0.3").count(),
        2,
        "both sides: {quarrel}"
    );
    for event in ["wolf_attack", "saw_quarrel"] {
        let entry = documents
            .events
            .split(&format!("\"name\": \"{event}\""))
            .nth(1)
            .unwrap();
        let entry = &entry[..entry.find('}').unwrap()];
        assert!(entry.contains("\"private\""), "{event}: {entry}");
    }
}

/// Doors are a kind of thing, and the door acts are on offer at them: shutting meets warmth and
/// privacy, opening is for company.
#[test]
fn the_door_acts_shut_for_warmth_and_privacy_and_open_for_company() {
    let loaded = map_loaded();
    assert!(loaded.world.kind_id("door").is_some());
    let documents = map_documents();
    let close = documents
        .affordances
        .split("\"action\": \"close_door\"")
        .nth(1)
        .unwrap();
    let close = &close[..close.find("\"action\"").unwrap()];
    assert!(close.contains("\"door\": \"close\""));
    assert!(close.contains("\"warmth\""));
    assert!(close.contains("\"private\": -"));
    let open = documents
        .affordances
        .split("\"action\": \"open_door\"")
        .nth(1)
        .unwrap();
    let open = &open[..open.find("\"action\"").unwrap()];
    assert!(open.contains("\"door\": \"open\""));
    assert!(open.contains("\"company\""));
}

/// How many doors a world holds.
#[derive(Default)]
struct Counted(usize);

fn count_doors(mut counted: ResMut<Counted>, mut doors: Query<&DoorOf>) {
    doors.for_each(|_| counted.0 += 1);
}

fn doors_in(village: &mut Village) -> usize {
    let world = village.world_mut();
    world.insert_resource(Counted::default());
    let mut schedule = Schedule::new();
    schedule.add(count_doors);
    schedule.build(world).unwrap();
    schedule.run(world);
    world.remove_resource::<Counted>().unwrap().0
}

/// The map village has a door at each of its twenty-one buildings; the plan village has none.
#[test]
fn the_map_village_has_its_doors() {
    assert_eq!(doors_in(&mut Village::on_maps(1)), 21);
    assert_eq!(doors_in(&mut Village::new(1)), 0);
}
