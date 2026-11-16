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

/// How far a point is from the straight line through two others.
fn off_the_line(point: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
    ((point.0 - a.0) * ey - (point.1 - a.1) * ex).abs() / (ex * ex + ey * ey).sqrt()
}

/// A walker leaves its spot for the road, walks along the road, and goes to its spot in the
/// next region: between the two rectangles it is on the road's line, wherever its spots are.
/// It used to cut straight from spot to spot, up to a hundred pixels off the road, which the
/// independent review of the stills found (Nov 12).
#[test]
fn a_walker_follows_the_road_between_two_regions() {
    let centre =
        |rect: engine_render::scene::Rect| (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    for (a, b) in [
        ("farm", "mill"),
        ("green", "market"),
        ("farm", "ford"),
        ("market", "smithy"),
    ] {
        let (from_rect, to_rect) = (region_rect(a).unwrap(), region_rect(b).unwrap());
        for villager in [0, 3, 17, 42] {
            let (from, to) = (spot(from_rect, villager), spot(to_rect, villager));
            assert_eq!(dot_position(from_rect, None, villager), from);
            assert_eq!(
                dot_position(from_rect, Some((to_rect, 0.0)), villager),
                from
            );
            let arrived = dot_position(from_rect, Some((to_rect, 1.0)), villager);
            assert!((arrived.0 - to.0).abs() < 1.0e-9 && (arrived.1 - to.1).abs() < 1.0e-9);
            let mut between = 0;
            let mut last = from;
            for step in 1..=200 {
                let at = dot_position(from_rect, Some((to_rect, step as f32 / 200.0)), villager);
                // No jumps: a two-hundredth of the walk is a short step.
                let moved = {
                    let (across, down) = (at.0 - last.0, at.1 - last.1);
                    (across * across + down * down).sqrt()
                };
                assert!(moved < 12.0, "{a} to {b}: a jump of {moved}");
                last = at;
                if !inside(at, from_rect, -0.5) && !inside(at, to_rect, -0.5) {
                    between += 1;
                    let off = off_the_line(at, centre(from_rect), centre(to_rect));
                    assert!(off < 1.0e-6, "{a} to {b}: {off} off the road");
                }
            }
            assert!(
                between > 10,
                "{a} to {b}: the walk crosses the gap between them"
            );
        }
    }
}

/// A road is drawn for each link of the geography, between the two regions' centres.
#[test]
fn every_link_of_the_village_is_a_road_on_the_plan() {
    let village = Village::new(1);
    let roads = link_segments(&village);
    assert_eq!(
        roads.len(),
        14,
        "the geography document's fourteen links (ten, and four to the insides since Nov 16), once each"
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
