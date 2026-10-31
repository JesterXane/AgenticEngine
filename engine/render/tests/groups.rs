//! Layer groups: validation, which group each world layer draws in (implicit groups fill the
//! gaps, keeping layer order), and each group's view with its parallax and zoom.

use engine_render::color::Color;
use engine_render::groups::{GroupFrame, LayerGroup, split, validate};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn sprite() -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
        size: (8.0, 8.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

/// One world sprite on each of `layers`, plus a screen sprite.
fn scene(layers: &[i32]) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (40.0, 20.0),
        zoom: 2.0,
    });
    for &layer in layers {
        scene.add(
            Pass::World,
            None,
            layer,
            sprite(),
            Transform::at(layer as f64, 0.0),
        );
    }
    scene.add(Pass::Screen, None, 0, sprite(), Transform::IDENTITY);
    scene
}

fn layers_of(group: &GroupFrame) -> Vec<i32> {
    group.frame.world.items.iter().map(|i| i.layer).collect()
}

#[test]
fn a_new_group_has_full_scale_and_no_parallax_or_zoom() {
    let g = LayerGroup::new(-5..=5);
    assert_eq!(g.layers, -5..=5);
    assert_eq!((g.scale, g.parallax, g.zoom), (1.0, (1.0, 1.0), 1.0));
}

#[test]
fn groups_are_checked_sorted_and_their_scale_rounded() {
    let mut far = LayerGroup::new(-100..=-10);
    far.scale = 0.53;
    let near = LayerGroup::new(10..=20);
    let checked = validate(&[near.clone(), far]).unwrap();
    assert_eq!(checked[0].layers, -100..=-10, "sorted back to front");
    assert_eq!(checked[0].scale, 0.5, "rounded to 1/16");
    assert_eq!(checked[1], near);
}

#[test]
fn bad_groups_are_errors() {
    let overlap = validate(&[LayerGroup::new(0..=10), LayerGroup::new(5..=15)]);
    assert!(overlap.unwrap_err().contains("overlap"));
    for scale in [0.2, 1.5, f64::NAN] {
        let mut g = LayerGroup::new(0..=1);
        g.scale = scale;
        assert!(validate(&[g]).unwrap_err().contains("scale"), "{scale}");
    }
    let mut g = LayerGroup::new(0..=1);
    g.zoom = 0.0;
    assert!(validate(&[g]).unwrap_err().contains("zoom"));
    let mut g = LayerGroup::new(0..=1);
    g.parallax = (f64::INFINITY, 1.0);
    assert!(validate(&[g]).unwrap_err().contains("parallax"));
    #[allow(clippy::reversed_empty_ranges)]
    let empty = LayerGroup::new(5..=1);
    assert!(validate(&[empty]).unwrap_err().contains("layers"));
}

#[test]
fn without_groups_the_whole_world_is_one_implicit_group() {
    let frame = scene(&[-3, 0, 7]).frame(1.0, VIEWPORT);
    let groups = split(&frame, &[], VIEWPORT);
    assert_eq!(groups.len(), 1);
    assert!(groups[0].implicit);
    assert_eq!(
        groups[0].frame.world, frame.world,
        "the same items and view"
    );
    assert!(
        groups[0].frame.screen.items.is_empty(),
        "the screen pass is drawn apart"
    );
}

#[test]
fn layers_go_to_their_groups_and_gaps_to_implicit_groups_in_order() {
    let frame = scene(&[-50, -20, -5, 0, 4, 12, 30]).frame(1.0, VIEWPORT);
    let groups = validate(&[LayerGroup::new(-60..=-10), LayerGroup::new(10..=20)]).unwrap();
    let split = split(&frame, &groups, VIEWPORT);
    let summary: Vec<(bool, Vec<i32>)> = split.iter().map(|g| (g.implicit, layers_of(g))).collect();
    assert_eq!(
        summary,
        [
            (false, vec![-50, -20]),
            (true, vec![-5, 0, 4]),
            (false, vec![12]),
            (true, vec![30]),
        ]
    );
    assert_eq!(
        split[1].group.layers,
        -5..=4,
        "an implicit group spans its layers"
    );
    assert_eq!(split[2].group.layers, 10..=20, "a group keeps its range");
}

#[test]
fn groups_with_nothing_to_draw_are_left_out() {
    let frame = scene(&[0]).frame(1.0, VIEWPORT);
    let groups = validate(&[LayerGroup::new(-60..=-10), LayerGroup::new(10..=20)]).unwrap();
    let split = split(&frame, &groups, VIEWPORT);
    assert_eq!(split.len(), 1);
    assert_eq!(layers_of(&split[0]), [0]);
}

#[test]
fn a_group_sees_the_view_through_its_parallax_and_zoom() {
    let frame = scene(&[-20, 0]).frame(1.0, VIEWPORT);
    assert_eq!(
        frame.view,
        View {
            center: (40.0, 20.0),
            zoom: 2.0
        }
    );
    let mut far = LayerGroup::new(-60..=-10);
    far.parallax = (0.5, 0.25);
    far.zoom = 0.5;
    let split = split(&frame, &validate(&[far]).unwrap(), VIEWPORT);
    let far_view = split[0].frame.world.view;
    // Center (20, 5) at zoom 1 lands mid-viewport.
    assert_eq!(far_view.apply((20.0, 5.0)), (100.0, 50.0));
    assert_eq!(far_view.m[0], 1.0);
    // The implicit playfield group keeps the camera's view.
    assert_eq!(split[1].frame.world.view, frame.world.view);
}

#[test]
fn the_frame_carries_the_interpolated_view() {
    let mut scene = scene(&[0]);
    scene.begin_step();
    scene.set_view(View {
        center: (60.0, 20.0),
        zoom: 2.0,
    });
    let frame = scene.frame(0.5, VIEWPORT);
    assert_eq!(frame.view.center, (50.0, 20.0));
}
