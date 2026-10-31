//! Sprite batching on the CPU: instances in draw order, one instanced draw per run of items on
//! the same atlas page, and the quad, UV and tint of each instance.

use engine_render::color::Color;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::sprites::{Draw, INSTANCE_BYTES, Instance, Region, Stats, batch};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn sprite(texture: u32) -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(texture),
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

/// Textures 0 to 9 are on page 0, 10 to 19 on page 1, 20 to 29 on page 2; the rest are unknown.
fn region(id: TextureId) -> Option<Region> {
    (id.0 < 30).then_some(Region {
        page: id.0 / 10,
        origin: (16.0, 32.0),
        page_size: (64.0, 128.0),
    })
}

fn pages(draws: &[Draw]) -> Vec<(u32, u32, u32)> {
    draws
        .iter()
        .map(|d| (d.page, d.instances.start, d.instances.end))
        .collect()
}

fn screen_scene(textures: &[u32]) -> Scene {
    let mut scene = Scene::default();
    for (i, &t) in textures.iter().enumerate() {
        scene.add(
            Pass::Screen,
            None,
            0,
            sprite(t),
            Transform::at(i as f64 * 10.0, 0.0),
        );
    }
    scene
}

#[test]
fn instances_are_56_bytes() {
    assert_eq!(INSTANCE_BYTES, 56);
    assert_eq!(Instance::default().to_bytes().len(), 56);
}

#[test]
fn consecutive_items_on_one_page_share_a_draw() {
    let scene = screen_scene(&[0, 1, 2, 3]);
    let b = batch(&scene.frame(1.0, VIEWPORT), region);
    assert_eq!(pages(&b.draws), [(0, 0, 4)]);
    assert_eq!(
        b.stats,
        Stats {
            draws: 1,
            instances: 4,
            skipped: 0
        }
    );
}

#[test]
fn a_page_change_breaks_the_batch_and_order_is_kept() {
    let scene = screen_scene(&[0, 1, 10, 11, 2, 20]);
    let b = batch(&scene.frame(1.0, VIEWPORT), region);
    assert_eq!(
        pages(&b.draws),
        [(0, 0, 2), (1, 2, 4), (0, 4, 5), (2, 5, 6)]
    );
    let xs: Vec<f32> = b.instances.iter().map(|i| i.affine[4]).collect();
    assert_eq!(xs, [0.0, 10.0, 20.0, 30.0, 40.0, 50.0], "tree order kept");
    assert_eq!(b.stats.draws, 4);
    assert_eq!(b.stats.instances, 6);
}

#[test]
fn layers_order_items_before_batching() {
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 1, sprite(0), Transform::at(1.0, 0.0));
    scene.add(Pass::Screen, None, 0, sprite(10), Transform::at(2.0, 0.0));
    scene.add(Pass::Screen, None, 1, sprite(1), Transform::at(3.0, 0.0));
    let b = batch(&scene.frame(1.0, VIEWPORT), region);
    assert_eq!(pages(&b.draws), [(1, 0, 1), (0, 1, 3)]);
}

#[test]
fn a_batch_continues_from_the_world_pass_into_the_screen_pass() {
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(2), Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region);
    assert_eq!(pages(&b.draws), [(0, 0, 2)]);
}

#[test]
fn unknown_textures_and_meshes_draw_nothing_and_are_counted() {
    let mut scene = screen_scene(&[0, 99, 1]);
    scene.add(
        Pass::Screen,
        None,
        0,
        Visual::Mesh {
            mesh: MeshId(0),
            tint: Color::WHITE,
        },
        Transform::IDENTITY,
    );
    scene.add(Pass::Screen, None, 0, Visual::Group, Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region);
    assert_eq!(
        pages(&b.draws),
        [(0, 0, 2)],
        "skipped items do not break it"
    );
    assert_eq!(
        b.stats,
        Stats {
            draws: 1,
            instances: 2,
            skipped: 2
        }
    );
}

#[test]
fn an_empty_frame_has_no_draws() {
    let b = batch(&Scene::default().frame(1.0, VIEWPORT), region);
    assert!(b.draws.is_empty() && b.instances.is_empty());
    assert_eq!(b.stats, Stats::default());
}

#[test]
fn the_instance_maps_the_unit_quad_through_anchor_size_node_and_view() {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (100.0, 50.0),
        zoom: 2.0,
    });
    let s = Sprite {
        texture: TextureId(3),
        source: Rect {
            x: 4.0,
            y: 8.0,
            width: 16.0,
            height: 32.0,
        },
        size: (10.0, 20.0),
        anchor: (0.5, 1.0),
        tint: Color::linear(1.0, 0.5, 0.25, 0.5),
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Sprite(s),
        Transform {
            translation: (110.0, 60.0),
            rotation: 0.0,
            scale: (1.0, -1.0),
        },
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region);
    let i = b.instances[0];
    // Unit x runs 10 wide, times zoom 2. Unit y runs 20 tall, flipped, times 2.
    assert_eq!(i.affine[..4], [20.0, 0.0, 0.0, -40.0]);
    // The quad's corner is (-5, -20) from the node, so (105, 80) after the flip; that is
    // (5, 30) from the view's center, which zoom 2 puts at (100 + 10, 50 + 60).
    assert_eq!(i.affine[4..], [110.0, 110.0]);
    // Texels (16 + 4, 32 + 8) to (36, 72) on a 64x128 page.
    assert_eq!(i.uv, [20.0 / 64.0, 40.0 / 128.0, 36.0 / 64.0, 72.0 / 128.0]);
    assert_eq!(i.tint, [0.5, 0.25, 0.125, 0.5]);
}

#[test]
fn rotation_reaches_the_instance() {
    let mut scene = Scene::default();
    scene.add(
        Pass::Screen,
        None,
        0,
        sprite(0),
        Transform {
            translation: (0.0, 0.0),
            rotation: std::f64::consts::FRAC_PI_2,
            scale: (1.0, 1.0),
        },
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region);
    let [a, b_, c, d, ..] = b.instances[0].affine;
    // A quarter turn clockwise (y down): unit x goes to +y, unit y to -x.
    assert!(a.abs() < 1e-6 && d.abs() < 1e-6, "{:?}", b.instances[0]);
    assert_eq!((b_, c), (8.0, -8.0));
}

#[test]
fn instance_bytes_are_the_fields_in_order_little_endian() {
    let i = Instance {
        affine: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        uv: [7.0, 8.0, 9.0, 10.0],
        tint: [11.0, 12.0, 13.0, 14.0],
    };
    let bytes = i.to_bytes();
    for (k, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(f32::from_le_bytes(*chunk), (k + 1) as f32);
    }
}
