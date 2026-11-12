//! Node trails (`DECISIONS.md`, "3c step 5, ribbons, trails and smears"): a trailed node's
//! recent places, kept by the scene at each step on its clock, and the points a frame draws.

use engine_render::color::Color;
use engine_render::particles::RibbonTexture;
use engine_render::scene::{Clock, Pass, Scene, Visual};
use engine_render::trail::{MAX_TRAIL_SAMPLES, Trail, record, trail_points};
use engine_render::transform::Transform;
use std::collections::VecDeque;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn trail() -> Trail {
    Trail {
        width: (4.0, 0.0),
        fade: 1.0,
        ..Trail::new(1.0, Color::WHITE)
    }
}

#[test]
fn trails_are_checked() {
    assert_eq!(trail().check(), Ok(()));
    let bad = [
        Trail {
            seconds: 0.0,
            ..trail()
        },
        Trail {
            width: (-1.0, 0.0),
            ..trail()
        },
        Trail {
            fade: 2.0,
            ..trail()
        },
        Trail {
            offset: (f64::NAN, 0.0),
            ..trail()
        },
        Trail {
            texture: RibbonTexture::Tile { length: 0.0 },
            ..trail()
        },
    ];
    for t in bad {
        assert!(t.check().is_err(), "{t:?}");
    }
}

#[test]
fn recording_keeps_one_place_a_time_and_forgets_on_a_rewind() {
    let mut h = VecDeque::new();
    record(&mut h, 0.0, (0.0, 0.0));
    record(&mut h, 0.1, (1.0, 0.0));
    // Hitstop: the clock holds, and the newest place replaces the last.
    record(&mut h, 0.1, (2.0, 0.0));
    assert_eq!(h, [(0.0, (0.0, 0.0)), (0.1, (2.0, 0.0))]);
    // Time running back starts again.
    record(&mut h, 0.05, (5.0, 0.0));
    assert_eq!(h, [(0.05, (5.0, 0.0))]);
    for i in 0..200 {
        record(&mut h, 1.0 + i as f64, (0.0, 0.0));
    }
    assert_eq!(h.len(), MAX_TRAIL_SAMPLES, "the oldest go");
}

#[test]
fn a_trail_runs_from_the_head_back_over_its_seconds() {
    // Places 10 units apart every 0.25 s along x; the head at 1.1 s at x 44.
    let mut h = VecDeque::new();
    for i in 0..5 {
        record(&mut h, i as f64 * 0.25, (i as f64 * 10.0, 0.0));
    }
    let points = trail_points(&trail(), &h, 1.1, (44.0, 0.0));
    let xs: Vec<f64> = points.iter().map(|p| p.position.0).collect();
    // The head, then 1.0, 0.75, 0.5 and 0.25 s, then the tail at 0.1 s, between 0 and 0.25.
    assert_eq!(xs.len(), 6, "{xs:?}");
    for (x, want) in xs.iter().zip([44.0, 40.0, 30.0, 20.0, 10.0, 4.0]) {
        assert!(close(*x, want), "{xs:?}");
    }
    // Width and colour taper by age over the trail's seconds; stretched, u is that age too.
    let tail = points.last().unwrap();
    assert!(close(tail.width, 0.0) && close(tail.u, 1.0) && tail.color.a.abs() < 1e-6);
    let at_half = &points[3];
    assert!(
        close(at_half.u, 0.6) && close(at_half.width, 4.0 * 0.4),
        "{at_half:?}"
    );
    assert!((at_half.color.a - 0.4).abs() < 1e-6);
}

#[test]
fn a_tiled_trail_repeats_by_distance_and_a_short_one_draws_nothing() {
    let mut h = VecDeque::new();
    record(&mut h, 0.0, (0.0, 0.0));
    record(&mut h, 0.5, (6.0, 8.0));
    let tiled = Trail {
        texture: RibbonTexture::Tile { length: 5.0 },
        ..trail()
    };
    let points = trail_points(&tiled, &h, 0.5, (6.0, 8.0));
    // The newest place is the head's own time, so the head stands for it.
    assert_eq!(points.len(), 2);
    assert!(close(points[1].u, 2.0), "10 units, a repeat every 5");
    assert!(trail_points(&trail(), &VecDeque::new(), 0.5, (0.0, 0.0)).is_empty());
}

#[test]
fn a_scene_keeps_a_trailed_node_s_places_at_each_step() {
    let mut scene = Scene::new();
    let tip = Trail {
        offset: (5.0, 0.0),
        ..trail()
    };
    let n = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    assert_eq!(scene.set_trail(n, Some(tip)), Ok(true));
    for step in 1..=4 {
        scene.begin_step();
        scene.set_time(step as f64 * 0.1);
        scene.set_transform(n, Transform::at(0.0, step as f64 * 10.0));
    }
    let frame = scene.frame(1.0, (100.0, 100.0));
    let item = frame
        .world
        .items
        .iter()
        .find(|i| i.node == n)
        .expect("a trailed group draws its trail");
    let points = &item.trail.as_ref().unwrap().points;
    // The head at 0.4 s, then the places recorded at 0.3, 0.2, 0.1 and 0 s, at the tip.
    let ys: Vec<f64> = points.iter().map(|p| p.position.1).collect();
    assert_eq!(ys, [40.0, 30.0, 20.0, 10.0, 0.0]);
    assert!(points.iter().all(|p| close(p.position.0, 5.0)));
    // A teleport forgets where it was.
    scene.begin_step();
    scene.teleport(n, Transform::at(100.0, 0.0));
    let frame = scene.frame(1.0, (100.0, 100.0));
    // Fewer than two points: a trailed group has nothing to draw, so no item.
    let item = frame.world.items.iter().find(|i| i.node == n);
    assert!(item.is_none_or(|i| i.trail.as_ref().is_none_or(|t| t.points.len() < 2)));
}

#[test]
fn a_trail_on_real_time_keeps_moving_through_hitstop() {
    let mut scene = Scene::new();
    let n = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    scene.set_trail(n, Some(trail())).unwrap();
    scene.set_clock(n, Some(Clock::Real));
    for step in 1..=4 {
        scene.begin_step();
        // The scaled clock is stopped; the real one runs.
        scene.set_real_time(step as f64 * 0.1);
        scene.set_transform(n, Transform::at(step as f64, 0.0));
    }
    let frame = scene.frame(1.0, (100.0, 100.0));
    let item = frame.world.items.iter().find(|i| i.node == n).unwrap();
    assert_eq!(item.trail.as_ref().unwrap().points.len(), 5);
    // On the scaled clock the same steps leave one place.
    scene.set_clock(n, None);
    scene.set_trail(n, Some(trail())).unwrap();
    for step in 5..=8 {
        scene.begin_step();
        scene.set_transform(n, Transform::at(step as f64, 0.0));
    }
    let frame = scene.frame(1.0, (100.0, 100.0));
    // Fewer than two points: a trailed group has nothing to draw, so no item.
    let item = frame.world.items.iter().find(|i| i.node == n);
    assert!(item.is_none_or(|i| i.trail.as_ref().is_none_or(|t| t.points.len() < 2)));
}
