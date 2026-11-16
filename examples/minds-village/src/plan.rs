//! The plan of the village: where things are drawn. Living Minds knows which region a villager is
//! in and nothing finer (real positions are M13's), so the showcase gives each region a rectangle
//! on a map, each villager a spot of its own inside one, and a walker a place along its road.
//!
//! One world unit is one logical pixel. Everything here is the showcase's own, and none of it
//! reaches the simulation.

use engine_render::scene::Rect;

use crate::sim::Village;

/// The logical view.
pub const VIEWPORT: (f64, f64) = (1920.0, 1080.0);

/// The part of the view the map has. The inspector's panel and the buttons are to its right.
pub const MAP: Rect = Rect {
    x: 20.0,
    y: 70.0,
    width: 1320.0,
    height: 990.0,
};

/// How far inside a region's edge a villager's spot stays.
const SPOT_MARGIN: f64 = 18.0;

/// The strip along the top of a region's rectangle that holds its name. Nobody stands in it, and
/// no road crosses it, since roads run under the rectangles.
pub const NAME_STRIP: f64 = 32.0;

/// How big a villager's figure is drawn, across and up. A spot is where its feet are.
pub const FIGURE: (f64, f64) = (32.0, 48.0);

/// Each region's rectangle, laid out as the roads run: the mill between the farm and the market,
/// and the ford the long way round above them. The four insides (the walkable village, map build
/// 5; Nov 16) sit beside the places their buildings stand in: the taproom under the green, the
/// kitchen under the farm, the hall under the chapel and the workshop beside the smithy (mine).
const REGIONS: [(&str, Rect); 13] = [
    ("wood", rect(40.0, 110.0, 230.0, 160.0)),
    ("ford", rect(360.0, 110.0, 230.0, 160.0)),
    ("green", rect(720.0, 100.0, 270.0, 200.0)),
    ("chapel", rect(1070.0, 110.0, 230.0, 160.0)),
    ("farm", rect(90.0, 440.0, 300.0, 230.0)),
    ("mill", rect(500.0, 460.0, 230.0, 190.0)),
    ("market", rect(840.0, 440.0, 290.0, 230.0)),
    ("smithy", rect(1090.0, 780.0, 220.0, 160.0)),
    ("orchard", rect(130.0, 800.0, 250.0, 170.0)),
    ("taproom", rect(760.0, 312.0, 190.0, 120.0)),
    ("kitchen", rect(130.0, 676.0, 200.0, 120.0)),
    ("hall", rect(1090.0, 284.0, 190.0, 120.0)),
    ("workshop", rect(880.0, 786.0, 190.0, 120.0)),
];

const fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// The regions on the plan, in the plan's own order.
pub fn region_names() -> impl Iterator<Item = &'static str> {
    REGIONS.iter().map(|(name, _)| *name)
}

/// A region's rectangle on the map, by name. Nothing for a name the plan doesn't have.
pub fn region_rect(name: &str) -> Option<Rect> {
    REGIONS
        .iter()
        .find(|(region, _)| *region == name)
        .map(|(_, rect)| *rect)
}

/// A rectangle's middle.
pub fn centre(rect: Rect) -> (f64, f64) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

/// Where a villager stands in a region: a spot of its own, the same every time, well inside the
/// rectangle. `villager` is its place in the start document's list.
///
/// The spots follow a low-discrepancy sequence (Roberts' R2, built on the plastic number), which
/// spreads any number of points evenly with none close together.
pub fn spot(region: Rect, villager: usize) -> (f64, f64) {
    // The reciprocals of the plastic number and of its square.
    const ALONG: f64 = 0.754_877_666_246_693;
    const DOWN: f64 = 0.569_840_290_998_053;
    let count = villager as f64 + 1.0;
    let (u, v) = ((count * ALONG).fract(), (count * DOWN).fract());
    (
        region.x + SPOT_MARGIN + u * (region.width - 2.0 * SPOT_MARGIN),
        // Feet low enough that the whole figure stands below the name strip.
        region.y
            + NAME_STRIP
            + FIGURE.1
            + v * (region.height - NAME_STRIP - FIGURE.1 - SPOT_MARGIN),
    )
}

/// Where a villager's dot is drawn: at its spot in the region it is in, or, if it is walking,
/// that far along the straight line to its spot in the region it is walking to.
pub fn dot_position(region: Rect, toward: Option<(Rect, f32)>, villager: usize) -> (f64, f64) {
    let from = spot(region, villager);
    let Some((next, along)) = toward else {
        return from;
    };
    // From its spot to where the road leaves this region, along the road, and on to its spot
    // in the next: four points, walked at an even pace.
    let to = spot(next, villager);
    let path = [
        from,
        road_end(region, centre(next)),
        road_end(next, centre(region)),
        to,
    ];
    let length = |a: (f64, f64), b: (f64, f64)| {
        let (across, down) = (b.0 - a.0, b.1 - a.1);
        (across * across + down * down).sqrt()
    };
    let legs = [
        length(path[0], path[1]),
        length(path[1], path[2]),
        length(path[2], path[3]),
    ];
    let whole: f64 = legs.iter().sum();
    let mut left = f64::from(along.clamp(0.0, 1.0)) * whole;
    for (leg, &long) in legs.iter().enumerate() {
        if left <= long || leg == legs.len() - 1 {
            let share = if long > 0.0 {
                (left / long).min(1.0)
            } else {
                1.0
            };
            let (a, b) = (path[leg], path[leg + 1]);
            return (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share);
        }
        left -= long;
    }
    to
}

/// Where the road from a region's middle toward `toward` crosses the region's edge.
fn road_end(region: Rect, toward: (f64, f64)) -> (f64, f64) {
    let middle = centre(region);
    let (across, down) = (toward.0 - middle.0, toward.1 - middle.1);
    // How far along the line the edge is: the nearer of the side it meets and the top or bottom.
    let by_side = if across == 0.0 {
        f64::INFINITY
    } else {
        (region.width / 2.0) / across.abs()
    };
    let by_end = if down == 0.0 {
        f64::INFINITY
    } else {
        (region.height / 2.0) / down.abs()
    };
    let reach = by_side.min(by_end);
    if reach.is_finite() {
        (middle.0 + across * reach, middle.1 + down * reach)
    } else {
        middle
    }
}

/// A road on the plan: a straight line between two regions' middles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Road {
    pub from: (f64, f64),
    pub to: (f64, f64),
}

impl Road {
    pub fn length(&self) -> f64 {
        let (across, down) = (self.to.0 - self.from.0, self.to.1 - self.from.1);
        (across * across + down * down).sqrt()
    }
}

/// A road for each link of the village's geography, once each.
pub fn link_segments(village: &Village) -> Vec<Road> {
    let regions = village.regions();
    village
        .roads()
        .into_iter()
        .filter_map(|(from, to)| {
            let from = region_rect(&regions[usize::from(from.0)])?;
            let to = region_rect(&regions[usize::from(to.0)])?;
            Some(Road {
                from: centre(from),
                to: centre(to),
            })
        })
        .collect()
}
