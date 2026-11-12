//! Living Minds Phase 0 step 17: the showcase's plan of the village. Living Minds knows which
//! region a villager is in and nothing finer, so the plan gives each region a rectangle, each
//! villager a spot of its own inside one, and a walker a place along its road.

use engine_render::scene::Rect;
use minds_village::plan::{
    FIGURE, MAP, NAME_STRIP, dot_position, link_segments, region_rect, spot,
};
use minds_village::sim::Village;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn inside(point: (f64, f64), rect: Rect, margin: f64) -> bool {
    point.0 >= rect.x + margin
        && point.0 <= rect.x + rect.width - margin
        && point.1 >= rect.y + margin
        && point.1 <= rect.y + rect.height - margin
}

fn rects(village: &Village) -> Vec<Rect> {
    village
        .regions()
        .iter()
        .map(|name| region_rect(name).unwrap_or_else(|| panic!("{name} has no place on the plan")))
        .collect()
}

#[test]
fn every_region_of_the_village_has_a_rectangle_on_the_map() {
    let village = Village::new(1);
    for (name, rect) in village.regions().iter().zip(rects(&village)) {
        assert!(
            rect.width >= 150.0 && rect.height >= 120.0,
            "{name} is too small to read"
        );
        assert!(
            rect.x >= MAP.x
                && rect.y >= MAP.y
                && rect.x + rect.width <= MAP.x + MAP.width
                && rect.y + rect.height <= MAP.y + MAP.height,
            "{name} is off the map"
        );
    }
    assert_eq!(region_rect("atlantis"), None);
}

#[test]
fn no_two_regions_overlap() {
    let village = Village::new(1);
    let rects = rects(&village);
    for (a, first) in rects.iter().enumerate() {
        for (b, second) in rects.iter().enumerate().skip(a + 1) {
            assert!(
                !overlap(*first, *second),
                "{} and {} overlap",
                village.regions()[a],
                village.regions()[b]
            );
        }
    }
}

/// A villager stands at a spot of its own, well inside its region, and the same one every time,
/// so dots don't jump about or pile up.
#[test]
fn a_villager_has_a_spot_of_its_own_inside_its_region() {
    let farm = region_rect("farm").unwrap();
    let spots: Vec<(f64, f64)> = (0..50).map(|villager| spot(farm, villager)).collect();
    for &point in &spots {
        assert!(inside(point, farm, 14.0), "{point:?}");
    }
    assert_eq!(spot(farm, 7), spots[7]);
    // No two of fifty villagers within a dot's width of each other.
    for (a, first) in spots.iter().enumerate() {
        for second in spots.iter().skip(a + 1) {
            let (across, down) = (first.0 - second.0, first.1 - second.1);
            let apart = (across * across + down * down).sqrt();
            assert!(apart >= 8.0, "{first:?} and {second:?}");
        }
    }
}

/// A walker goes from its spot in one region to its spot in the next, in a straight line.
#[test]
fn a_walker_is_on_the_line_between_its_two_spots() {
    let (farm, mill) = (region_rect("farm").unwrap(), region_rect("mill").unwrap());
    let (from, to) = (spot(farm, 3), spot(mill, 3));
    assert_eq!(dot_position(farm, None, 3), from);
    assert_eq!(dot_position(farm, Some((mill, 0.0)), 3), from);
    assert_eq!(dot_position(farm, Some((mill, 1.0)), 3), to);
    let halfway = dot_position(farm, Some((mill, 0.5)), 3);
    assert!((halfway.0 - (from.0 + to.0) / 2.0).abs() < 1.0e-9);
    assert!((halfway.1 - (from.1 + to.1) / 2.0).abs() < 1.0e-9);
}

/// A road is drawn for each link of the geography, between the two regions' centres.
#[test]
fn every_link_of_the_village_is_a_road_on_the_plan() {
    let village = Village::new(1);
    let roads = link_segments(&village);
    assert_eq!(
        roads.len(),
        10,
        "the geography document's ten links, once each"
    );
    let centre = |name: &str| {
        let rect = region_rect(name).unwrap();
        (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
    };
    let (farm, mill) = (centre("farm"), centre("mill"));
    assert!(
        roads
            .iter()
            .any(|road| (road.from == farm && road.to == mill)
                || (road.from == mill && road.to == farm)),
        "{roads:?}"
    );
    for road in &roads {
        assert!(road.length() > 50.0, "{road:?}");
    }
}

/// A region's name is written in a strip along the top of its rectangle, and no villager stands
/// in the strip, so a dot never covers a name.
#[test]
fn nobody_stands_on_a_regions_name() {
    for name in ["farm", "mill", "smithy"] {
        let rect = region_rect(name).unwrap();
        for villager in 0..50 {
            // A spot is where a villager's feet are; its figure stands a figure's height above.
            let (x, y) = spot(rect, villager);
            assert!(
                y - FIGURE.1 >= rect.y + NAME_STRIP,
                "{name}: a head at {}",
                y - FIGURE.1
            );
            assert!(y <= rect.y + rect.height, "{name}: feet at {y}");
            assert!(
                x - FIGURE.0 / 2.0 >= rect.x && x + FIGURE.0 / 2.0 <= rect.x + rect.width,
                "{name}: a figure across {x}"
            );
        }
    }
    const { assert!(NAME_STRIP >= 28.0) };
}
