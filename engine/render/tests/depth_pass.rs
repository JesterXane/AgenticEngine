//! The opt-in depth pass (M4 step 8, 3b-D 1; `DECISIONS.md`, "M4 step 8, the opt-in depth pass",
//! "how a marked node's depth runs across it" and "M4 step 8's scope"): marking, the items'
//! keys, and batching's per-instance depth planes.

use engine_render::batch::{Region, batch};
use engine_render::color::Color;
use engine_render::groups::LayerGroup;
use engine_render::scene::{MeshId, Opaque, Pass, Rect, Scene, Sprite, TextId, TextureId, Visual};
use engine_render::sort::LayerSort;
use engine_render::text::TextLayout;
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn sprite(w: f64, h: f64) -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: w,
            height: h,
        },
        size: (w, h),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

fn region(id: TextureId) -> Option<Region> {
    (id.0 < 10).then_some(Region {
        page: 0,
        origin: (0.0, 0.0),
        page_size: (256.0, 256.0),
        normal: false,
        height: false,
        nearest: false,
    })
}

fn no_text(_: TextId, _: f64) -> Option<(&'static TextLayout, u32)> {
    None
}

/// A three-quarter layer 0 sorting along (0, −1): lower on screen is nearer (keys are −y).
fn sorted() -> Scene {
    let mut scene = Scene::new();
    scene
        .set_sorting(vec![LayerSort {
            layers: 0..=0,
            axis: (0.0, -1.0),
            view_depth: false,
        }])
        .unwrap();
    scene
}

#[test]
fn groups_have_no_depth_pass_by_default() {
    assert!(!LayerGroup::new(0..=0).depth_pass);
}

#[test]
fn only_sprites_and_meshes_can_be_marked_opaque() {
    let mut scene = Scene::new();
    let s = scene.add(Pass::World, None, 0, sprite(8.0, 8.0), Transform::IDENTITY);
    let mesh = Visual::Mesh {
        mesh: MeshId(1),
        tint: Color::WHITE,
    };
    let m = scene.add(Pass::World, None, 0, mesh, Transform::IDENTITY);
    let text = Visual::Text {
        text: TextId(1),
        tint: Color::WHITE,
    };
    let t = scene.add(Pass::World, None, 0, text, Transform::IDENTITY);
    let g = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    assert!(scene.set_opaque(s, Some(Opaque::Lying { raised: 0.0 })));
    assert!(scene.set_opaque(m, Some(Opaque::Upright)));
    assert!(
        !scene.set_opaque(t, Some(Opaque::Upright)),
        "text never writes depth"
    );
    assert!(!scene.set_opaque(g, Some(Opaque::Upright)), "nor a group");
    assert!(scene.set_opaque(s, None), "unmarking");
    // Not inherited: a sprite under a marked one isn't marked.
    scene.set_opaque(m, Some(Opaque::Upright));
    let child = scene.add(
        Pass::World,
        Some(m),
        0,
        sprite(8.0, 8.0),
        Transform::IDENTITY,
    );
    let frame = scene.frame(1.0, VIEWPORT);
    let of = |node| {
        frame
            .world
            .items
            .iter()
            .find(|i| i.node == node)
            .unwrap()
            .opaque
    };
    assert_eq!(of(m), Some(Opaque::Upright));
    assert_eq!(of(child), None);
    assert_eq!(of(s), None);
}

#[test]
fn sorted_items_carry_their_key_and_axis() {
    let mut scene = sorted();
    let a = scene.add(
        Pass::World,
        None,
        0,
        sprite(8.0, 8.0),
        Transform::at(10.0, 30.0),
    );
    let b = scene.add(
        Pass::World,
        None,
        1,
        sprite(8.0, 8.0),
        Transform::at(10.0, 30.0),
    );
    let frame = scene.frame(1.0, VIEWPORT);
    let item = |node| frame.world.items.iter().find(|i| i.node == node).unwrap();
    assert_eq!(item(a).sort_key, Some(-30.0));
    assert_eq!(item(a).sort_axis, Some((0.0, -1.0)));
    assert_eq!(
        (item(b).sort_key, item(b).sort_axis),
        (None, None),
        "layer 1 doesn't sort"
    );
}

#[test]
fn batching_gives_each_sprite_a_depth_plane() {
    let mut scene = sorted();
    // An upright figure: one key, flat across it.
    let fig = scene.add(
        Pass::World,
        None,
        0,
        sprite(8.0, 16.0),
        Transform::at(20.0, 40.0),
    );
    // A lying counter top 64 by 16 at (0, 30): each row at its own key, −30 at its top to −46 at
    // its bottom.
    let top = scene.add(
        Pass::World,
        None,
        0,
        sprite(64.0, 16.0),
        Transform::at(0.0, 30.0),
    );
    scene.set_opaque(top, Some(Opaque::Lying { raised: 0.0 }));
    scene.set_opaque(fig, Some(Opaque::Upright));
    let frame = scene.frame(1.0, VIEWPORT);
    let b = batch(&frame, region, |_| false, no_text);
    assert_eq!(b.instance_depth.len(), b.instances.len());
    let order: Vec<_> = frame.world.items.iter().map(|i| i.node).collect();
    let at = |node| order.iter().position(|n| *n == node).unwrap();
    // [key at the quad's (0, 0) corner, change across its width, change down its height, flags].
    let [k, du, dv, flags] = b.instance_depth[at(top)];
    assert_eq!((k, du, dv), (-30.0, 0.0, -16.0));
    assert_eq!(flags, 3.0, "keyed (1) and marked (2)");
    let [k, du, dv, flags] = b.instance_depth[at(fig)];
    assert_eq!((k, du, dv, flags), (-40.0, 0.0, 0.0, 3.0));
}

#[test]
fn unkeyed_and_unmarked_items_say_so_and_marks_split_draws() {
    let mut scene = sorted();
    let a = scene.add(
        Pass::World,
        None,
        0,
        sprite(8.0, 8.0),
        Transform::at(0.0, 10.0),
    );
    let b = scene.add(
        Pass::World,
        None,
        0,
        sprite(8.0, 8.0),
        Transform::at(0.0, 20.0),
    );
    let c = scene.add(
        Pass::World,
        None,
        0,
        sprite(8.0, 8.0),
        Transform::at(0.0, 30.0),
    );
    let loose = scene.add(
        Pass::World,
        None,
        1,
        sprite(8.0, 8.0),
        Transform::at(0.0, 0.0),
    );
    scene.set_opaque(b, Some(Opaque::Upright));
    let frame = scene.frame(1.0, VIEWPORT);
    let batches = batch(&frame, region, |_| false, no_text);
    let order: Vec<_> = frame.world.items.iter().map(|i| i.node).collect();
    let flags = |node| batches.instance_depth[order.iter().position(|n| *n == node).unwrap()][3];
    assert_eq!((flags(a), flags(b), flags(c)), (1.0, 3.0, 1.0));
    assert_eq!(flags(loose), 0.0, "no key: drawn at the front");
    // a, b and c share a page, but b is marked, so its draw stands apart: a, then b, then c with
    // the loose sprite (another layer, the same page and unmarked, so it merges).
    let world: Vec<u32> = batches
        .draws
        .iter()
        .map(|d| d.instances.len() as u32)
        .collect();
    assert_eq!(world, [1, 1, 2]);
}

#[test]
fn a_raised_lying_surface_counts_as_the_floor_nearer() {
    // `DECISIONS.md`, "M4 step 8: lying surfaces have a height": a counter top raised 20 along
    // the axis (0, −1) keys each pixel 20 nearer (smaller); its slopes are unchanged.
    let mut scene = sorted();
    let top = scene.add(
        Pass::World,
        None,
        0,
        sprite(64.0, 16.0),
        Transform::at(0.0, 30.0),
    );
    scene.set_opaque(top, Some(Opaque::Lying { raised: 20.0 }));
    let frame = scene.frame(1.0, VIEWPORT);
    let b = batch(&frame, region, |_| false, no_text);
    assert_eq!(b.instance_depth[0], [-50.0, 0.0, -16.0, 3.0]);
}
