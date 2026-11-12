//! Z and the painter's sort (`DECISIONS.md`, 2026-11-09, "Track G, ... M4 depth": `Scene::set_z`,
//! inherited and blended; a sort key of Z if set, else an axis; sort roots like Unity's Sorting
//! Group; the sort in `Scene::pass_frame`). M4 step 4 in `docs/design/g-depth-animation.md`.
//!
//! Keys are depths, as Unity's custom sort axis is: a bigger key is farther and draws first. With
//! the engine's y pointing down, a top-down or three-quarter layer sorts along (0, -1), so a node
//! lower on screen draws in front.

use engine_render::backend::RenderBackend;
use engine_render::batch::{Region, batch_gi};
use engine_render::color::Color;
use engine_render::coverage::{CoverageLookup, CoverageSettings, Mask, Triangle, coverage};
use engine_render::image::Image;
use engine_render::scene::{
    DrawItem, MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual,
};
use engine_render::sort::{LayerSort, validate};
use engine_render::transform::{Affine, Transform};
use engine_testkit::render::{RecordingBackend, describe};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (320.0, 180.0);
/// A top-down or three-quarter layer: lower on screen (bigger y) is nearer.
const DOWN_IS_NEAR: (f64, f64) = (0.0, -1.0);

/// An 8-unit sprite of texture `id`, its top-left corner at the node's origin.
fn sprite(id: u32) -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(id),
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

/// The textures of a pass's items, in draw order.
fn order(items: &[DrawItem]) -> Vec<u32> {
    items
        .iter()
        .map(|item| match &item.visual {
            Visual::Sprite(s) => s.texture.0,
            other => panic!("only sprites here, not {other:?}"),
        })
        .collect()
}

fn world(scene: &Scene, alpha: f64) -> Vec<u32> {
    order(&scene.frame(alpha, VIEWPORT).world.items)
}

/// One sort over `layers` along `axis`.
fn sorting(layers: std::ops::RangeInclusive<i32>, axis: (f64, f64)) -> Vec<LayerSort> {
    vec![LayerSort {
        layers,
        axis,
        view_depth: false,
    }]
}

#[test]
fn layers_without_a_sort_setting_keep_tree_order() {
    // The decided order (`DECISIONS.md`, "Render API") is untouched where nothing sorts.
    let mut scene = Scene::new();
    for (id, y) in [(1, 50.0), (2, 10.0), (3, 30.0)] {
        scene.add(Pass::World, None, 0, sprite(id), Transform::at(0.0, y));
    }
    assert!(scene.sorting().is_empty(), "nothing sorts by default");
    assert_eq!(world(&scene, 1.0), [1, 2, 3]);
}

#[test]
fn a_sorted_layer_draws_back_to_front_along_its_axis() {
    let mut scene = Scene::new();
    for (id, y) in [(1, 50.0), (2, 10.0), (3, 30.0)] {
        scene.add(Pass::World, None, 0, sprite(id), Transform::at(0.0, y));
    }
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    // Keys -50, -10, -30: the biggest (farthest, highest on screen) first.
    assert_eq!(world(&scene, 1.0), [2, 3, 1]);
    // Along +y the order turns round.
    scene.set_sorting(sorting(0..=0, (0.0, 1.0))).unwrap();
    assert_eq!(world(&scene, 1.0), [1, 3, 2]);
    // An isometric axis weighs x and y: keys -(x + y).
    let mut iso = Scene::new();
    for (id, x, y) in [(1, 30.0, 0.0), (2, 0.0, 10.0), (3, 5.0, 20.0)] {
        iso.add(Pass::World, None, 0, sprite(id), Transform::at(x, y));
    }
    iso.set_sorting(sorting(0..=0, (-1.0, -1.0))).unwrap();
    assert_eq!(world(&iso, 1.0), [2, 3, 1]);
}

#[test]
fn layers_still_come_first_and_only_sorted_layers_sort() {
    let mut scene = Scene::new();
    // Layer 1 sorts; layers 0 and 2 keep tree order.
    scene.add(Pass::World, None, 2, sprite(20), Transform::at(0.0, 90.0));
    scene.add(Pass::World, None, 2, sprite(21), Transform::at(0.0, 10.0));
    scene.add(Pass::World, None, 1, sprite(10), Transform::at(0.0, 90.0));
    scene.add(Pass::World, None, 1, sprite(11), Transform::at(0.0, 10.0));
    scene.add(Pass::World, None, 0, sprite(1), Transform::at(0.0, 90.0));
    scene.add(Pass::World, None, 0, sprite(2), Transform::at(0.0, 10.0));
    scene.set_sorting(sorting(1..=1, DOWN_IS_NEAR)).unwrap();
    assert_eq!(world(&scene, 1.0), [1, 2, 11, 10, 20, 21]);
}

#[test]
fn equal_keys_keep_tree_order() {
    let mut scene = Scene::new();
    for id in [4, 2, 9, 1] {
        scene.add(
            Pass::World,
            None,
            0,
            sprite(id),
            Transform::at(id as f64, 25.0),
        );
    }
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    assert_eq!(world(&scene, 1.0), [4, 2, 9, 1], "a stable sort");
    // An axis of (0, 0) gives every node key 0: tree order again.
    scene.set_sorting(sorting(0..=0, (0.0, 0.0))).unwrap();
    assert_eq!(world(&scene, 1.0), [4, 2, 9, 1]);
}

#[test]
fn z_is_the_key_where_it_is_set() {
    // A jump: the chef's sprite is high on screen, but Z keeps it at its feet's depth.
    let mut scene = Scene::new();
    let _counter = scene.add(Pass::World, None, 0, sprite(1), Transform::at(0.0, 10.0));
    let chef = scene.add(Pass::World, None, 0, sprite(2), Transform::at(0.0, 5.0));
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    // By the axis: counter -10, chef -5, so the chef is farther and draws first.
    assert_eq!(world(&scene, 1.0), [2, 1]);
    // Z -20 is nearer than the counter's -10.
    assert_eq!(scene.set_z(chef, Some(-20.0)), Ok(true));
    assert_eq!(world(&scene, 1.0), [1, 2]);
    // Clearing Z goes back to the axis.
    assert_eq!(scene.set_z(chef, None), Ok(true));
    assert_eq!(world(&scene, 1.0), [2, 1]);
}

#[test]
fn z_adds_down_the_tree() {
    let mut scene = Scene::new();
    // A root that isn't a sort root, so its children sort one by one, each at its Z plus the
    // root's.
    let shelf = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    assert!(scene.set_sort_root(shelf, false));
    scene.set_z(shelf, Some(-20.0)).unwrap();
    let a = scene.add(Pass::World, Some(shelf), 0, sprite(1), Transform::IDENTITY);
    // The second sets nothing, but inherits the shelf's Z: -20, not the axis.
    scene.add(Pass::World, Some(shelf), 0, sprite(2), Transform::IDENTITY);
    scene.set_z(a, Some(3.0)).unwrap(); // -17
    let _loose = scene.add(Pass::World, None, 0, sprite(3), Transform::at(0.0, 18.0)); // -18
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    assert_eq!(world(&scene, 1.0), [1, 3, 2]);
}

#[test]
fn a_sort_root_sorts_its_whole_subtree_at_its_own_key_in_tree_order() {
    // A character of parts: its root at its feet (y 30), its body and head above.
    let mut scene = Scene::new();
    let chef = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform::at(0.0, 30.0),
    );
    scene.add(
        Pass::World,
        Some(chef),
        0,
        sprite(1),
        Transform::at(0.0, -20.0),
    ); // body
    scene.add(
        Pass::World,
        Some(chef),
        0,
        sprite(2),
        Transform::at(0.0, -28.0),
    ); // head
    // A counter whose front edge is at y 20.
    scene.add(Pass::World, None, 0, sprite(9), Transform::at(0.0, 20.0));
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    // Roots are sort roots by default: the chef sorts at -30 (in front of the counter's -20),
    // its parts together and in tree order, though the body alone (y 10) would be behind.
    assert_eq!(world(&scene, 1.0), [9, 1, 2]);
    // Not a sort root: each part sorts at its own origin (body -10, head -2), behind the counter.
    assert!(scene.set_sort_root(chef, false));
    assert_eq!(world(&scene, 1.0), [2, 1, 9]);
}

#[test]
fn a_marked_child_is_a_sort_root_under_an_unmarked_parent() {
    let mut scene = Scene::new();
    let room = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    assert!(scene.set_sort_root(room, false));
    let chef = scene.add(
        Pass::World,
        Some(room),
        0,
        Visual::Group,
        Transform::at(0.0, 30.0),
    );
    assert!(scene.set_sort_root(chef, true));
    scene.add(
        Pass::World,
        Some(chef),
        0,
        sprite(1),
        Transform::at(0.0, -20.0),
    );
    scene.add(
        Pass::World,
        Some(chef),
        0,
        sprite(2),
        Transform::at(0.0, -28.0),
    );
    scene.add(
        Pass::World,
        Some(room),
        0,
        sprite(9),
        Transform::at(0.0, 20.0),
    );
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    assert_eq!(world(&scene, 1.0), [9, 1, 2]);
}

#[test]
fn a_sort_root_inside_another_keeps_the_outer_roots_tree_order() {
    // The outermost sort root decides: its subtree keeps tree order inside.
    let mut scene = Scene::new();
    let cart = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform::at(0.0, 50.0),
    );
    let back = scene.add(
        Pass::World,
        Some(cart),
        0,
        sprite(1),
        Transform::at(0.0, 10.0),
    );
    assert!(scene.set_sort_root(back, true));
    scene.add(
        Pass::World,
        Some(cart),
        0,
        sprite(2),
        Transform::at(0.0, -40.0),
    );
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    assert_eq!(world(&scene, 1.0), [1, 2]);
}

#[test]
fn a_subtree_on_several_layers_sorts_within_each_layer() {
    let mut scene = Scene::new();
    let chef = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform::at(0.0, 30.0),
    );
    scene.add(Pass::World, Some(chef), 0, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, Some(chef), 1, sprite(11), Transform::IDENTITY); // a hat on layer 1
    scene.add(Pass::World, None, 0, sprite(2), Transform::at(0.0, 40.0));
    scene.add(Pass::World, None, 1, sprite(12), Transform::at(0.0, 20.0));
    scene.set_sorting(sorting(0..=1, DOWN_IS_NEAR)).unwrap();
    // Layer 0: chef -30 then the near node -40. Layer 1: the far node -20, then the hat at -30.
    assert_eq!(world(&scene, 1.0), [1, 2, 12, 11]);
}

#[test]
fn z_blends_between_steps_like_a_transform() {
    let mut scene = Scene::new();
    let _post = scene.add(Pass::World, None, 0, sprite(1), Transform::at(0.0, 5.0)); // -5
    let walker = scene.add(Pass::World, None, 0, sprite(2), Transform::IDENTITY);
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    scene.teleport_z(walker, Some(0.0)).unwrap();
    scene.begin_step();
    scene.set_z(walker, Some(-10.0)).unwrap();
    // At 0.25 the walker's Z is -2.5 (behind the post's -5); at 0.75, -7.5 (in front).
    assert_eq!(world(&scene, 0.25), [2, 1]);
    assert_eq!(world(&scene, 0.75), [1, 2]);
    // The next step starts from -10.
    scene.begin_step();
    assert_eq!(world(&scene, 0.0), [1, 2]);
}

#[test]
fn teleporting_z_skips_the_blend_and_a_new_z_starts_where_it_is() {
    let mut scene = Scene::new();
    let _post = scene.add(Pass::World, None, 0, sprite(1), Transform::at(0.0, 5.0)); // -5
    let walker = scene.add(Pass::World, None, 0, sprite(2), Transform::IDENTITY); // axis: 0
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    scene.begin_step();
    // No Z at the previous step: the new Z holds over the whole step, not blending from the axis.
    scene.set_z(walker, Some(-10.0)).unwrap();
    assert_eq!(world(&scene, 0.0), [1, 2]);
    scene.begin_step();
    scene.teleport_z(walker, Some(10.0)).unwrap();
    assert_eq!(world(&scene, 0.0), [2, 1], "no blend from -10");
}

#[test]
fn the_sort_follows_interpolated_positions() {
    let mut scene = Scene::new();
    let _post = scene.add(Pass::World, None, 0, sprite(1), Transform::at(0.0, 5.0));
    let walker = scene.add(Pass::World, None, 0, sprite(2), Transform::IDENTITY);
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    scene.begin_step();
    scene.set_transform(walker, Transform::at(0.0, 10.0));
    assert_eq!(world(&scene, 0.25), [2, 1], "y 2.5: behind the post");
    assert_eq!(world(&scene, 0.75), [1, 2], "y 7.5: in front");
}

#[test]
fn the_screen_pass_never_sorts() {
    // Sorting settings are the world's, like fog and ambient light.
    let mut scene = Scene::new();
    scene.add(Pass::Screen, None, 0, sprite(1), Transform::at(0.0, 50.0));
    scene.add(Pass::Screen, None, 0, sprite(2), Transform::at(0.0, 10.0));
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    assert_eq!(order(&scene.frame(1.0, VIEWPORT).screen.items), [1, 2]);
}

#[test]
fn hidden_subtrees_stay_hidden_when_sorted() {
    let mut scene = Scene::new();
    let chef = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform::at(0.0, 30.0),
    );
    scene.add(Pass::World, Some(chef), 0, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(2), Transform::at(0.0, 10.0));
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    scene.set_visible(chef, false);
    assert_eq!(world(&scene, 1.0), [2]);
}

#[test]
fn bad_z_and_bad_sorting_are_refused() {
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, sprite(1), Transform::IDENTITY);
    assert!(scene.set_z(node, Some(f64::NAN)).is_err());
    assert!(scene.set_z(node, Some(f64::INFINITY)).is_err());
    assert!(scene.teleport_z(node, Some(f64::NEG_INFINITY)).is_err());
    scene.remove(node);
    assert_eq!(scene.set_z(node, Some(1.0)), Ok(false), "a stale handle");
    assert_eq!(scene.teleport_z(node, None), Ok(false));
    assert!(!scene.set_sort_root(node, true));

    #[allow(clippy::reversed_empty_ranges)]
    let empty = LayerSort {
        layers: 3..=2,
        axis: DOWN_IS_NEAR,
        view_depth: false,
    };
    assert!(validate(&[empty]).is_err());
    let bad_axis = LayerSort {
        layers: 0..=0,
        axis: (f64::NAN, 1.0),
        view_depth: false,
    };
    assert!(validate(&[bad_axis]).is_err());
    let overlapping = [
        LayerSort {
            layers: 0..=4,
            axis: DOWN_IS_NEAR,
            view_depth: false,
        },
        LayerSort {
            layers: 4..=6,
            axis: DOWN_IS_NEAR,
            view_depth: false,
        },
    ];
    assert!(validate(&overlapping).is_err());
    // A bad setting leaves the scene's sorting as it was.
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    assert!(scene.set_sorting(overlapping.to_vec()).is_err());
    assert_eq!(scene.sorting(), sorting(0..=0, DOWN_IS_NEAR).as_slice());
}

#[test]
fn sorting_ranges_come_back_in_layer_order() {
    let ranges = [
        LayerSort {
            layers: 5..=6,
            axis: (0.0, 1.0),
            view_depth: false,
        },
        LayerSort {
            layers: -2..=0,
            axis: DOWN_IS_NEAR,
            view_depth: false,
        },
    ];
    let checked = validate(&ranges).unwrap();
    assert_eq!(checked[0].layers, -2..=0);
    assert_eq!(checked[1].layers, 5..=6);
}

#[test]
fn the_recording_backend_sees_the_sorted_order() {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((160.0, 90.0), 1.0));
    scene.add(Pass::World, None, 0, sprite(1), Transform::at(0.0, 50.0));
    scene.add(Pass::World, None, 0, sprite(2), Transform::at(0.0, 10.0));
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, VIEWPORT));
    assert_eq!(
        describe(&backend.frames[0]),
        [
            "world layer 0: sprite texture 2 at (0.00, 10.00)",
            "world layer 0: sprite texture 1 at (0.00, 50.00)",
        ]
    );
}

struct Solid(Mask);

impl CoverageLookup for Solid {
    fn mask(&self, _: TextureId) -> Option<&Mask> {
        Some(&self.0)
    }
    fn triangles(&self, _: MeshId) -> Option<Vec<Triangle>> {
        None
    }
    fn glyph_boxes(&self, _: TextId) -> Option<(Vec<[f64; 4]>, f32)> {
        None
    }
}

#[test]
fn the_coverage_report_follows_the_sorted_order() {
    // The report walks items front to back in draw order, so who decides an overlap follows the
    // sort: the nearer of two overlapping opaque squares contributes, the farther is hidden.
    let viewport = (40.0, 20.0);
    let mut scene = Scene::new();
    scene.teleport_view(View::new((20.0, 10.0), 1.0));
    let near = scene.add(Pass::World, None, 0, sprite(1), Transform::at(4.0, 6.0));
    let far = scene.add(Pass::World, None, 0, sprite(2), Transform::at(4.0, 5.0));
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    let solid = Solid(Mask::from_image(
        &Image::new((2, 2), vec![255; 16]).unwrap(),
        64,
    ));
    let settings = CoverageSettings {
        scale: 1.0,
        ..CoverageSettings::DEFAULT
    };
    let frame = scene.frame(1.0, viewport);
    let report = coverage(&frame, &[], viewport, &settings, &solid);
    let nodes: Vec<_> = report.items.iter().map(|i| i.node).collect();
    assert_eq!(nodes, [far, near], "draw order: far, then near");
    // The near square decides all of its cells; the far one only the row showing above it.
    assert!(report.items[1].contribution > report.items[0].contribution);
}

fn region(_: TextureId) -> Option<Region> {
    Some(Region {
        page: 0,
        origin: (0.0, 0.0),
        page_size: (64.0, 64.0),
        normal: false,
        height: false,
        nearest: false,
    })
}

#[test]
fn gi_batching_follows_the_sorted_order() {
    // GI's inject pass blends albedo "over" in batch order (`docs/spec/gi.md`), so it must see the
    // sorted order too: back to front.
    let mut scene = Scene::new();
    for (id, y) in [(1, 50.0), (2, 10.0), (3, 30.0)] {
        scene.add(Pass::World, None, 0, sprite(id), Transform::at(0.0, y));
    }
    scene.set_sorting(sorting(0..=0, DOWN_IS_NEAR)).unwrap();
    let frame = scene.frame(1.0, VIEWPORT);
    let b = batch_gi(
        &frame.world,
        Affine::IDENTITY,
        region,
        |_| true,
        |_, _| None,
    );
    let ys: Vec<f32> = b.instances.iter().map(|i| i.affine[5]).collect();
    assert_eq!(ys, [10.0, 30.0, 50.0]);
}
