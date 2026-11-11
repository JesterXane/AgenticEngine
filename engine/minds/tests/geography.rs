//! Living Minds Phase 0 step 6: the geography document. Regions with tags, links written once and
//! holding both ways unless marked one-way, and the one rate place feelings fade at.

use engine_minds::data::DataError;
use engine_minds::geography::{Geography, Link, MAX_REGIONS, RegionId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VILLAGE: &str = r#"{
    "regions": [
        { "name": "mill", "tags": ["work", "river"] },
        { "name": "market", "tags": ["trade"] },
        { "name": "forest_road" },
        { "name": "ford", "tags": ["river"] }
    ],
    "links": [
        { "between": ["mill", "market"], "cost": 3 },
        { "between": ["market", "forest_road"], "cost": 5.5 },
        { "between": ["mill", "ford"], "cost": 2, "one_way": true }
    ],
    "place_feelings": { "half_life_seconds": 259200 }
}"#;

fn village() -> Geography {
    Geography::parse(VILLAGE).unwrap()
}

fn has(errors: &[DataError], path: &str, part_of_message: &str) -> bool {
    errors
        .iter()
        .any(|error| error.path == path && error.message.contains(part_of_message))
}

fn report(errors: &[DataError]) -> Vec<String> {
    errors
        .iter()
        .map(|error| format!("{}: {}", error.path, error.message))
        .collect()
}

#[test]
fn a_region_gets_its_id_from_its_place_in_the_document() {
    let geography = village();
    assert_eq!(geography.regions().len(), 4);
    assert_eq!(geography.region("mill"), Some(RegionId(0)));
    assert_eq!(geography.region("ford"), Some(RegionId(3)));
    assert_eq!(geography.region("castle"), None);
    assert_eq!(geography.get(RegionId(1)).unwrap().name, "market");
    assert!(geography.get(RegionId(4)).is_none());
}

#[test]
fn a_region_has_tags_or_none() {
    let geography = village();
    assert!(geography.has_tag(RegionId(0), "river"));
    assert!(geography.has_tag(RegionId(3), "river"));
    assert!(!geography.has_tag(RegionId(1), "river"));
    assert!(geography.get(RegionId(2)).unwrap().tags.is_empty());
    assert!(!geography.has_tag(RegionId(9), "river"), "no such region");
}

#[test]
fn a_link_written_once_holds_both_ways() {
    let geography = village();
    let (mill, market, road) = (RegionId(0), RegionId(1), RegionId(2));
    assert!(geography.links(mill).contains(&Link {
        to: market,
        cost: 3.0
    }));
    assert!(geography.links(market).contains(&Link {
        to: mill,
        cost: 3.0
    }));
    assert!(geography.links(road).contains(&Link {
        to: market,
        cost: 5.5
    }));
}

#[test]
fn a_one_way_link_holds_from_the_first_region_to_the_second() {
    let geography = village();
    let (mill, ford) = (RegionId(0), RegionId(3));
    assert!(geography.links(mill).contains(&Link {
        to: ford,
        cost: 2.0
    }));
    assert!(geography.links(ford).is_empty());
}

#[test]
fn a_regions_links_are_in_the_order_they_were_written() {
    let geography = village();
    assert_eq!(
        geography.links(RegionId(0)),
        [
            Link {
                to: RegionId(1),
                cost: 3.0
            },
            Link {
                to: RegionId(3),
                cost: 2.0
            }
        ]
    );
    assert!(geography.links(RegionId(9)).is_empty(), "no such region");
}

#[test]
fn place_feelings_fade_at_one_rate_given_either_way() {
    let rate = village().feeling_rate_per_second();
    assert!(
        (rate - std::f64::consts::LN_2 / 259_200.0).abs() < 1e-18,
        "{rate}"
    );

    let by_rate = Geography::parse(
        r#"{ "regions": [ { "name": "a" } ], "links": [], "place_feelings": { "rate_per_second": 0.001 } }"#,
    )
    .unwrap();
    assert_eq!(by_rate.feeling_rate_per_second(), 0.001);
}

#[test]
fn a_world_of_one_region_needs_no_links() {
    let geography = Geography::parse(
        r#"{ "regions": [ { "name": "kitchen" } ], "links": [], "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap();
    assert!(geography.links(RegionId(0)).is_empty());
}

#[test]
fn every_problem_in_a_geography_is_reported_at_once() {
    let errors = Geography::parse(
        r#"{
            "regions": [
                { "name": "mill", "tags": ["river", "river", 7] },
                { "name": "mill" },
                { "name": "market", "tag": "trade" }
            ],
            "links": [
                { "between": ["mill", "castle"], "cost": 3 },
                { "between": ["mill", "mill"], "cost": 1 },
                { "between": ["mill"], "cost": 1 },
                { "between": ["mill", "market"], "cost": 0 },
                { "between": ["market", "mill"], "cost": 2, "one_way": "yes" }
            ],
            "place_feelings": { "half_life_seconds": 60, "rate_per_second": 1 }
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "regions[0].tags[1]", "twice"), "{errors:?}");
    assert!(has(&errors, "regions[0].tags[2]", "string"), "{errors:?}");
    assert!(has(&errors, "regions[1].name", "already"), "{errors:?}");
    assert!(has(&errors, "regions[2].tag", "unknown"), "{errors:?}");
    assert!(
        has(&errors, "links[0].between[1]", "isn't a region"),
        "{errors:?}"
    );
    assert!(has(&errors, "links[1].between", "itself"), "{errors:?}");
    assert!(
        has(&errors, "links[2].between", "two region names"),
        "{errors:?}"
    );
    assert!(has(&errors, "links[3].cost", "above 0"), "{errors:?}");
    assert!(
        has(&errors, "links[4].one_way", "true or false"),
        "{errors:?}"
    );
    assert!(has(&errors, "place_feelings", "both"), "{errors:?}");
    assert_eq!(errors.len(), 10, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "geography"));
}

#[test]
fn the_same_link_twice_is_an_error() {
    let errors = Geography::parse(
        r#"{
            "regions": [ { "name": "a" }, { "name": "b" } ],
            "links": [
                { "between": ["a", "b"], "cost": 1 },
                { "between": ["b", "a"], "cost": 2 }
            ],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "links[1]", "links[0] already"), "{errors:?}");
    assert_eq!(errors.len(), 1, "{:#?}", report(&errors));
}

/// Two one-way links, one each way, are how a road costs more uphill than down.
#[test]
fn two_one_way_links_may_run_opposite_ways_at_different_costs() {
    let geography = Geography::parse(
        r#"{
            "regions": [ { "name": "valley" }, { "name": "hill" } ],
            "links": [
                { "between": ["valley", "hill"], "cost": 4, "one_way": true },
                { "between": ["hill", "valley"], "cost": 1, "one_way": true }
            ],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap();
    assert_eq!(
        geography.links(RegionId(0)),
        [Link {
            to: RegionId(1),
            cost: 4.0
        }]
    );
    assert_eq!(
        geography.links(RegionId(1)),
        [Link {
            to: RegionId(0),
            cost: 1.0
        }]
    );
}

#[test]
fn a_mind_holds_feelings_for_at_most_256_regions() {
    assert_eq!(MAX_REGIONS, 256);
    let regions = |count: usize| -> String {
        (0..count)
            .map(|i| format!(r#"{{ "name": "r{i}" }}"#))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let document = |count: usize| -> String {
        format!(
            r#"{{ "regions": [{}], "links": [], "place_feelings": {{ "rate_per_second": 0 }} }}"#,
            regions(count)
        )
    };
    let full = Geography::parse(&document(256)).unwrap();
    assert_eq!(full.region("r255"), Some(RegionId(255)));
    let errors = Geography::parse(&document(257)).unwrap_err();
    assert!(has(&errors, "regions", "at most 256"), "{errors:?}");
}

#[test]
fn a_geography_needs_its_three_sections_and_a_region() {
    let errors = Geography::parse("{}").unwrap_err();
    assert!(has(&errors, "regions", "missing"), "{errors:?}");
    assert!(has(&errors, "links", "missing"), "{errors:?}");
    assert!(has(&errors, "place_feelings", "missing"), "{errors:?}");

    let errors = Geography::parse(
        r#"{ "regions": [], "links": [], "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "regions", "at least one"), "{errors:?}");
}
