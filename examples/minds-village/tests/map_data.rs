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

/// Warmth is a need that falls only out of doors, half in forty game minutes; privacy a mood a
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
    // Eight times slower than first set, with every need (routines build 2, Nov 18).
    assert!((warmth.rate_per_second - std::f64::consts::LN_2 / 2400.0).abs() < 1.0e-12);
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

// --- the hearths inside (decided Nov 16, "Hearths, and shutting from inside") ---

use engine_minds::senses::{Census, Kind};
use engine_minds::standing::Standing;

/// The four insides' hearths, by the names their maps give them, and the places they stand in.
const FIRESIDES: [(&str, &str); 4] = [
    ("taproom_hearth", "taproom"),
    ("kitchen_hearth", "kitchen"),
    ("hall_hearth", "hall"),
    ("workshop_hearth", "workshop"),
];

/// Each inside's hearth is a fireside, a thing of the map village standing on its inside's map,
/// in its inside's place, and every villager knows of it.
#[test]
fn each_insides_hearth_is_a_fireside_on_its_map() {
    let loaded = map_loaded();
    let fireside = loaded.world.kind_id("fireside").expect("a fireside kind");
    // The census lists who is present once a step has run.
    let mut village = Village::on_maps(1);
    village.step();
    let world = village.world();
    let census = world.resource::<Census>().unwrap();
    for (name, place) in FIRESIDES {
        let number = loaded
            .numbers
            .named(name)
            .unwrap_or_else(|| panic!("{name}"));
        let entity = census
            .all()
            .iter()
            .find(|present| present.number == Some(number))
            .map(|present| present.entity)
            .unwrap_or_else(|| panic!("{name} is in the world"));
        assert_eq!(world.get::<Kind>(entity), Some(&Kind(fireside)), "{name}");
        let standing = world.get::<Standing>(entity).unwrap();
        assert!(standing.map() >= 1, "{name} stands on an inside");
        let ground = census.ground_of(standing.map()).unwrap();
        assert_eq!(
            ground.place_at(standing.at()),
            loaded.geography.region(place),
            "{name}"
        );
        assert!(
            loaded.start.home(name).is_some(),
            "{name} has a home in the start document"
        );
    }
    let knows = map_documents().start.split("\"knows\"").nth(1).unwrap();
    // A villager weighs a trip only to a place it knows of: the four insides too.
    for place in ["taproom", "kitchen", "hall", "workshop"] {
        assert!(
            knows.contains(&format!("\"{place}\"")),
            "villagers know the {place}"
        );
    }
    for (name, _) in FIRESIDES {
        assert!(
            knows.contains(&format!("\"{name}\"")),
            "villagers know {name}"
        );
    }
}

/// Warming up at a fireside restores warmth; shutting a door warms only one inside it.
#[test]
fn warming_up_is_at_a_fireside_and_a_shut_door_warms_only_inside() {
    let documents = map_documents();
    let warm = documents
        .affordances
        .split("\"action\": \"warm_up\"")
        .nth(1)
        .expect("a warm-up act");
    let warm = &warm[..warm.find("\"action\"").unwrap()];
    assert!(warm.contains("\"offered_by\": \"fireside\""));
    assert!(warm.contains("\"warmth\""));
    // Restores warmth to full, with a weaker pull to go (decided Nov 16, "Weaker pull, 0.25").
    assert!(warm.contains("\"drives\": { \"warmth\": 1.0 }"), "{warm}");
    assert!(
        warm.contains("\"appeal\": { \"needs\": { \"warmth\": 0.25 } }"),
        "{warm}"
    );
    let close = documents
        .affordances
        .split("\"action\": \"close_door\"")
        .nth(1)
        .unwrap();
    let close = &close[..close.find("\"action\"").unwrap()];
    assert!(
        close.contains("\"drives_indoors\": { \"warmth\""),
        "{close}"
    );
    assert!(!close.contains("\"drives\": { \"warmth\""), "{close}");
}

// --- breaking off, a walk's cost and holding, on the map (map build 8, part thirteen) ---

/// On the map the village breaks off part-way with the numbers decided (Nov 15, "the pull to
/// carry on": every 5 game seconds, a pull of 1.2 divided by the square root of restlessness;
/// "the steadiest": kept to at most 1.1), and a trip costs the tiles of its walk as well as its
/// links ("Both: links plus walk"). The plan village does as before.
#[test]
fn the_map_village_breaks_off_and_counts_a_walks_tiles() {
    let decisions = map_loaded().decisions;
    let breaking_off = decisions.breaking_off.expect("breaking off is on");
    assert_eq!(breaking_off.every_seconds, 5.0);
    assert_eq!(breaking_off.carry_on, 1.2);
    assert_eq!(breaking_off.at_most, Some(1.1));
    // The weight per tile: 0.005 (decided Nov 17, "0.005 a tile").
    assert_eq!(decisions.travel_per_tile, 0.005);
    // A journey keeps to where it is going (decided Nov 17, "A setting, on for the map").
    assert!(decisions.keep_to_destination);
    let plan = Loaded::parse(&documents()).unwrap().decisions;
    assert!(plan.breaking_off.is_none());
    assert_eq!(plan.travel_per_tile, 0.0);
    assert!(!plan.keep_to_destination);
}

/// Every act begun on another villager holds them to hear it (Nov 15, "The other stays to hear
/// it"); no other act holds anyone.
#[test]
fn every_act_on_another_villager_holds_them() {
    let loaded = map_loaded();
    let villager = loaded.world.kind_id("villager").expect("a villager kind");
    let mut held = Vec::new();
    for (_, affordance) in loaded.affordances.offered_by(villager) {
        if affordance.reaches_other() {
            assert!(affordance.holds, "{} holds", affordance.action);
            held.push(affordance.action.as_str());
        }
    }
    assert_eq!(
        held,
        // Buying from one keeping a stall since Nov 19 (routines build 8b).
        [
            "comfort",
            "share_food",
            "quarrel",
            "make_up",
            "mediate",
            "buy_from"
        ]
    );
    let holding = loaded
        .affordances
        .all()
        .iter()
        .filter(|affordance| affordance.holds)
        .count();
    assert_eq!(holding, held.len(), "only acts on a villager hold");
}

/// A quarrel and the wolf's attack are loud: heard to 20 tiles in the open and 12 through walls
/// (decided Nov 15, "Quarrels and the wolf, about 20 tiles"); nothing else is.
#[test]
fn a_quarrel_and_the_wolf_are_loud_and_nothing_else_is() {
    let loaded = map_loaded();
    let mut loud: Vec<&str> = Vec::new();
    for kind in loaded.events.kinds() {
        if let Some(carries) = kind.loud {
            assert_eq!(carries.tiles, 20.0, "{}", kind.name);
            assert_eq!(carries.through_walls, 12.0, "{}", kind.name);
            loud.push(&kind.name);
        }
    }
    loud.sort_unstable();
    assert_eq!(loud, ["saw_quarrel", "wolf_attack"]);
}
