//! Living Minds Phase 0 step 10, travel: routes over the region graph that bend around feared
//! places, and the "go" candidates an NPC has for the regions it knows of.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_minds::affordances::Affordances;
use engine_minds::data::{FeelingsSchema, WorldSchema};
use engine_minds::decisions::{Candidate, Choice, DecisionSettings, Doer};
use engine_minds::feelings::Drives;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities};
use engine_minds::places::{PlaceFeelings, PlaceTime};
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::routes::{Route, Surroundings, Traveller, journeys, route};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const LANE: RegionId = RegionId(1);
const FIELD: RegionId = RegionId(2);
const MARKET: RegionId = RegionId(3);
const ISLAND: RegionId = RegionId(4);
const FORD: RegionId = RegionId(5);

/// Two ways from home to the market: by the lane, 1 + 1, or round by the field, 1.5 + 1.5. An
/// island nothing links to, and a ford that the market leads down to but not back from.
fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [
                { "name": "home" }, { "name": "lane" }, { "name": "field" },
                { "name": "market" }, { "name": "island" }, { "name": "ford" }
            ],
            "links": [
                { "between": ["home", "lane"], "cost": 1 },
                { "between": ["lane", "market"], "cost": 1 },
                { "between": ["home", "field"], "cost": 1.5 },
                { "between": ["field", "market"], "cost": 1.5 },
                { "between": ["market", "ford"], "cost": 2, "one_way": true }
            ],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 10 }, { "name": "stall", "max": 4 } ] }"#,
    )
    .unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ], "moods": [], "traits": [] }"#,
    )
    .unwrap()
}

/// Regions are numbers 0 to 5. NPCs take 6 to 15: bob is 6, at home in the market. Stalls take
/// 16 to 19: the bakery is 16, in the market, and the well 17, in the field.
fn numbers() -> EntityNumbers {
    let (geography, world) = (geography(), world_schema());
    let start = StartState::parse(
        r#"{
            "entities": { "npc": ["bob"], "stall": ["bakery", "well"] },
            "homes": { "bob": "market", "bakery": "market", "well": "field" }
        }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

const BOB: EntityNumber = EntityNumber(6);
const BAKERY: EntityNumber = EntityNumber(16);

/// A stall feeds; greeting an NPC is as appealing as it is liked, and as unappealing as feared.
fn affordances() -> Affordances {
    Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 300, "drives": { "fed": 0.6 } },
            { "action": "greet", "offered_by": "npc", "seconds": 5,
              "appeal": { "affection": 0.5, "fear": -1 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap()
}

fn settings() -> DecisionSettings {
    DecisionSettings {
        need: 1.0,
        idle_score: 0.0,
        idle_seconds: 60.0,
        intent_temperature: 0.5,
        target_temperature: 0.8,
        place: 1.0,
        travel: 0.1,
        fear_detour: 3.0,
        seconds_per_cost: 120.0,
        joining_leaving: None,
        breaking_off: None,
        travel_per_tile: 0.0,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
    }
}

fn now() -> PlaceTime {
    geography().at(0.0)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2.0e-3
}

/// Feelings about places, set at once.
fn feeling_that(feelings: &[(RegionId, f32)]) -> PlaceFeelings {
    let mut places = PlaceFeelings::default();
    for &(region, feeling) in feelings {
        places.set(region, feeling, now());
    }
    places
}

/// A route for an NPC with these feelings, at the test settings' fear detour.
fn route_for(places: &PlaceFeelings, from: RegionId, to: RegionId) -> Option<Route> {
    route(
        &geography(),
        Some(places),
        now(),
        settings().fear_detour,
        from,
        to,
    )
}

fn no_feelings() -> PlaceFeelings {
    PlaceFeelings::default()
}

// --- routes ---

#[test]
fn a_route_is_the_cheapest_way_by_links() {
    let found = route_for(&no_feelings(), HOME, MARKET).unwrap();
    assert_eq!(found.to, MARKET);
    assert_eq!(
        found.next, LANE,
        "by the lane, 1 + 1, not the field, 1.5 + 1.5"
    );
    assert!(close(found.cost, 2.0), "{}", found.cost);
}

#[test]
fn a_route_to_a_neighbour_is_one_link() {
    let found = route_for(&no_feelings(), HOME, FIELD).unwrap();
    assert_eq!(found.next, FIELD);
    assert!(close(found.cost, 1.5), "{}", found.cost);
}

#[test]
fn there_is_no_route_where_no_links_lead() {
    assert_eq!(route_for(&no_feelings(), HOME, ISLAND), None);
    assert_eq!(route_for(&no_feelings(), ISLAND, HOME), None);
}

#[test]
fn a_one_way_link_is_not_a_way_back() {
    let down = route_for(&no_feelings(), HOME, FORD).unwrap();
    assert_eq!(down.next, LANE);
    assert!(close(down.cost, 4.0), "{}", down.cost);
    assert_eq!(route_for(&no_feelings(), FORD, MARKET), None);
}

#[test]
fn staying_put_is_not_a_journey() {
    assert_eq!(route_for(&no_feelings(), HOME, HOME), None);
}

/// The showcase's "paths bend around the mill": entering a feared region costs more, so the
/// longer way round becomes the cheaper one.
#[test]
fn a_route_bends_around_a_feared_region() {
    let afraid_of_the_lane = feeling_that(&[(LANE, -1.0)]);
    let found = route_for(&afraid_of_the_lane, HOME, MARKET).unwrap();
    // By the lane: 1 x (1 + 3 x 1) + 1 = 5. By the field: 3.
    assert_eq!(found.next, FIELD);
    assert!(close(found.cost, 3.0), "{}", found.cost);
}

#[test]
fn a_little_fear_is_not_worth_the_detour() {
    let uneasy_about_the_lane = feeling_that(&[(LANE, -0.2)]);
    let found = route_for(&uneasy_about_the_lane, HOME, MARKET).unwrap();
    // By the lane: 1 x (1 + 3 x 0.2) + 1 = 2.6, still under 3.
    assert_eq!(found.next, LANE);
    assert!(close(found.cost, 2.6), "{}", found.cost);
}

#[test]
fn fear_of_the_destination_itself_adds_to_the_cost() {
    let afraid_of_the_field = feeling_that(&[(FIELD, -0.5)]);
    let found = route_for(&afraid_of_the_field, HOME, FIELD).unwrap();
    // 1.5 x (1 + 3 x 0.5).
    assert!(close(found.cost, 3.75), "{}", found.cost);
}

/// Comfort draws an NPC through the place term of a journey's score, not by cheapening the way.
#[test]
fn comfort_does_not_make_a_region_cheaper_to_enter() {
    let fond_of_the_lane = feeling_that(&[(LANE, 1.0)]);
    assert!(close(
        route_for(&fond_of_the_lane, HOME, MARKET).unwrap().cost,
        2.0
    ));
}

#[test]
fn an_npc_with_no_place_feelings_goes_by_plain_cost() {
    let found = route(&geography(), None, now(), 3.0, HOME, MARKET).unwrap();
    assert_eq!(found.next, LANE);
    assert!(close(found.cost, 2.0));
}

// --- journeys: the "go" candidates ---

struct Marker;
impl Component for Marker {}

/// What an NPC at home knows and feels, for scoring journeys.
struct Mind {
    known: KnownEntities,
    places: PlaceFeelings,
    drives: Drives,
    relationships: Relationships,
}

impl Mind {
    /// Hungry (fed at 0.2), knowing only its home.
    fn new() -> Mind {
        let mut known = KnownEntities::new(&numbers());
        known.learn(EntityNumber(0));
        let mut drives = Drives::default();
        drives.set(0, 0.2);
        Mind {
            known,
            places: PlaceFeelings::default(),
            drives,
            relationships: Relationships::default(),
        }
    }

    fn knowing(mut self, known: &[u32]) -> Mind {
        for &number in known {
            self.known.learn(EntityNumber(number));
        }
        self
    }

    fn feeling(mut self, region: RegionId, feeling: f32) -> Mind {
        self.places.set(region, feeling, now());
        self
    }

    /// The journeys open to this mind from home. `bob` is the entity that is number 6, if any.
    fn journeys(&self, bob: Option<Entity>) -> Vec<Candidate> {
        self.journeys_walking(bob, None, &settings())
    }

    /// The journeys open to this mind from home, with how far it would walk to each place, as on
    /// a map.
    fn journeys_walking(
        &self,
        bob: Option<Entity>,
        walks: Option<&dyn Fn(RegionId) -> Option<f32>>,
        settings: &DecisionSettings,
    ) -> Vec<Candidate> {
        let (geography, numbers, affordances) = (geography(), numbers(), affordances());
        let surroundings = Surroundings {
            geography: &geography,
            numbers: &numbers,
            affordances: &affordances,
            time: now(),
        };
        let traveller = Traveller {
            here: HOME,
            known: &self.known,
            places: Some(&self.places),
            believed: None,
            walks,
            habit: None,
            open: None,
        };
        let doer = Doer {
            drives: Some(&self.drives),
            moods: None,
            traits: None,
            relationships: Some(&self.relationships),
        };
        let entity_of = |number: EntityNumber| (number == BOB).then_some(bob).flatten();
        journeys(&traveller, &doer, &surroundings, &entity_of, settings)
    }
}

fn going_to(candidates: &[Candidate], to: RegionId) -> Option<Candidate> {
    candidates
        .iter()
        .copied()
        .find(|candidate| matches!(candidate.choice, Choice::Go { to: there, .. } if there == to))
}

/// The spec's open question, answered: candidates for distant targets come from what an NPC knows.
#[test]
fn an_npc_may_go_to_any_region_it_knows_of_but_its_own() {
    let mind = Mind::new().knowing(&[3, 2]);
    let candidates = mind.journeys(None);
    let destinations: Vec<Choice> = candidates
        .iter()
        .map(|candidate| candidate.choice)
        .collect();
    assert_eq!(
        destinations,
        [
            Choice::Go {
                to: FIELD,
                next: FIELD
            },
            Choice::Go {
                to: MARKET,
                next: LANE
            }
        ],
        "in region order: the field, then the market by the lane; not home, not the unknown lane"
    );
}

#[test]
fn an_npc_that_knows_only_where_it_is_has_nowhere_to_go() {
    assert!(Mind::new().journeys(None).is_empty());
}

#[test]
fn a_known_region_no_links_lead_to_is_not_a_candidate() {
    let mind = Mind::new().knowing(&[4]);
    assert!(mind.journeys(None).is_empty());
}

/// With nothing known to be there, a journey is worth the feeling about the place less the walk.
#[test]
fn a_journey_is_scored_by_feeling_less_the_cost_of_the_way() {
    let mind = Mind::new().knowing(&[3]).feeling(MARKET, 0.5);
    let to_market = going_to(&mind.journeys(None), MARKET).unwrap();
    // place 1 x 0.5 - travel 0.1 x cost 2.
    assert!(close(to_market.score, 0.3), "{}", to_market.score);
}

/// Hope: the best the NPC would get from the named things it knows of whose home is there. A
/// hungry NPC that knows of the bakery has a reason to go to the market.
#[test]
fn knowing_of_something_useful_there_gives_hope() {
    let knows_the_bakery = Mind::new().knowing(&[3, BAKERY.0]);
    let does_not = Mind::new().knowing(&[3]);
    // Eating would score 0.6 x (1 - 0.2) = 0.48. The walk costs 0.1 x 2.
    let with_hope = going_to(&knows_the_bakery.journeys(None), MARKET).unwrap();
    let without = going_to(&does_not.journeys(None), MARKET).unwrap();
    assert!(close(with_hope.score, 0.28), "{}", with_hope.score);
    assert!(close(without.score, -0.2), "{}", without.score);
}

#[test]
fn hope_is_for_what_is_at_home_in_that_region_only() {
    // The well is in the field, so knowing of it gives no hope of the market.
    let mind = Mind::new().knowing(&[3, 2, 17]);
    let candidates = mind.journeys(None);
    assert!(close(going_to(&candidates, MARKET).unwrap().score, -0.2));
    // The field: hope 0.48, less 0.1 x 1.5.
    assert!(close(going_to(&candidates, FIELD).unwrap().score, 0.33));
}

/// Hope uses the NPC's regard for a named NPC it knows of, and is never below 0: a feared NPC
/// being somewhere isn't a reason to go, and isn't by itself a reason to stay away.
#[test]
fn hope_counts_regard_and_is_never_below_zero() {
    let mut world = World::new();
    let bob = world.spawn(Marker);
    let regard = |affection: f32, fear: f32| Regard {
        trust: 0.0,
        affection,
        fear,
    };

    let mut fond = Mind::new().knowing(&[3, BOB.0]);
    fond.relationships.set(bob, regard(0.8, 0.0));
    // Greeting bob would score 0.5 x 0.8 = 0.4.
    let to_a_friend = going_to(&fond.journeys(Some(bob)), MARKET).unwrap();
    assert!(close(to_a_friend.score, 0.4 - 0.2), "{}", to_a_friend.score);

    let mut afraid = Mind::new().knowing(&[3, BOB.0]);
    afraid.relationships.set(bob, regard(0.0, 0.9));
    let to_a_feared_one = going_to(&afraid.journeys(Some(bob)), MARKET).unwrap();
    assert!(
        close(to_a_feared_one.score, -0.2),
        "{}",
        to_a_feared_one.score
    );

    // With no entity standing for bob, he is a stranger: greeting him scores 0.
    let unseen = going_to(&fond.journeys(None), MARKET).unwrap();
    assert!(close(unseen.score, -0.2), "{}", unseen.score);
}

/// Fear of a destination counts twice: against the place, and in the cost of entering it.
#[test]
fn a_feared_destination_is_put_off_by_feeling_and_by_cost() {
    let mind = Mind::new().knowing(&[2]).feeling(FIELD, -0.5);
    let to_field = going_to(&mind.journeys(None), FIELD).unwrap();
    // place 1 x -0.5 - travel 0.1 x (1.5 x (1 + 3 x 0.5)).
    assert!(close(to_field.score, -0.5 - 0.375), "{}", to_field.score);
}

#[test]
fn a_journey_names_the_next_region_on_a_route_bent_by_fear() {
    let mind = Mind::new().knowing(&[3]).feeling(LANE, -1.0);
    let to_market = going_to(&mind.journeys(None), MARKET).unwrap();
    assert_eq!(
        to_market.choice,
        Choice::Go {
            to: MARKET,
            next: FIELD
        }
    );
    // No feeling about the market itself; the way round costs 3.
    assert!(close(to_market.score, -0.3), "{}", to_market.score);
}

#[test]
fn the_place_and_travel_weights_scale_their_terms() {
    let mind = Mind::new().knowing(&[3]).feeling(MARKET, 0.5);
    let (geography, numbers, affordances) = (geography(), numbers(), affordances());
    let surroundings = Surroundings {
        geography: &geography,
        numbers: &numbers,
        affordances: &affordances,
        time: now(),
    };
    let traveller = Traveller {
        here: HOME,
        known: &mind.known,
        places: Some(&mind.places),
        believed: None,
        walks: None,
        habit: None,
        open: None,
    };
    let doer = Doer {
        drives: Some(&mind.drives),
        moods: None,
        traits: None,
        relationships: None,
    };
    let mut weights = settings();
    weights.place = 2.0;
    weights.travel = 0.5;
    let candidates = journeys(&traveller, &doer, &surroundings, &|_| None, &weights);
    // 2 x 0.5 - 0.5 x 2.
    assert!(close(going_to(&candidates, MARKET).unwrap().score, 0.0));
}

// --- on a map, the walk too (decided Nov 15, `DECISIONS.md`, "what a trip costs on a map":
// the link cost plus a smaller weight per tile walked) ---

#[test]
fn on_a_map_a_trip_costs_its_links_and_its_walk() {
    let mind = Mind::new().knowing(&[1, 2, 3]);
    let walking = DecisionSettings {
        travel_per_tile: 0.01,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
        ..settings()
    };
    // Twenty tiles to the lane, forty to the market, sixty to the field.
    let walks = |region: RegionId| match region {
        LANE => Some(20.0),
        MARKET => Some(40.0),
        FIELD => Some(60.0),
        _ => None,
    };
    let plain = mind.journeys_walking(None, None, &walking);
    let on_map = mind.journeys_walking(None, Some(&walks), &walking);
    for (region, tiles) in [(LANE, 20.0), (MARKET, 40.0), (FIELD, 60.0)] {
        let before = going_to(&plain, region).unwrap().score;
        let after = going_to(&on_map, region).unwrap().score;
        assert!(
            close(before - after, 0.01 * tiles),
            "{region:?}: {before} {after}"
        );
    }
    // Without a weight per tile the walk costs nothing.
    let free = mind.journeys_walking(None, Some(&walks), &settings());
    assert!(close(
        going_to(&free, MARKET).unwrap().score,
        going_to(&plain, MARKET).unwrap().score
    ));
}

#[test]
fn on_a_map_a_place_it_cannot_walk_to_is_not_a_trip() {
    let mind = Mind::new().knowing(&[1, 3]);
    let walks = |region: RegionId| (region == LANE).then_some(5.0);
    let on_map = mind.journeys_walking(None, Some(&walks), &settings());
    assert!(going_to(&on_map, LANE).is_some());
    assert!(going_to(&on_map, MARKET).is_none(), "{on_map:?}");
}

#[test]
fn the_decisions_document_may_weigh_each_tile_walked() {
    let document = |extra: &str| {
        format!(
            r#"{{ "need": 1, "idle_score": 0, "idle_seconds": 60, "intent_temperature": 0.5,
                 "target_temperature": 0.8, "place": 1, "travel": 0.1, "fear_detour": 3,
                 "seconds_per_cost": 100 {extra} }}"#
        )
    };
    let read = DecisionSettings::parse(&document(r#", "travel_per_tile": 0.02"#)).unwrap();
    assert!(close(read.travel_per_tile, 0.02));
    assert_eq!(
        DecisionSettings::parse(&document(""))
            .unwrap()
            .travel_per_tile,
        0.0
    );
    let errors = DecisionSettings::parse(&document(r#", "travel_per_tile": -1"#)).unwrap_err();
    assert!(
        errors.iter().any(|error| error.path == "travel_per_tile"),
        "{errors:#?}"
    );
}
