//! Outlines and glows (3b-GI M8; `DECISIONS.md`, "3b-GI M8, shared distance-field effects"):
//! their checks, and how nodes carry them into a frame's items. Headless.

use engine_render::batch::{HALO_INSTANCE_BYTES, HaloInstance, Region, Source, batch};
use engine_render::color::Color;
use engine_render::halo::{Glow, HALO_REACH, Outline};
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, Visual};
use engine_render::text::TextLayout;
use engine_render::transform::Transform;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn sprite() -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size: (10.0, 10.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

#[test]
fn outlines_and_glows_are_checked() {
    let red = Color::linear(1.0, 0.0, 0.0, 1.0);
    assert!(Outline::new(red, 2.0).check().is_ok());
    assert!(Glow::new(red, 12.0).check().is_ok());
    for width in [0.0, -1.0, f64::NAN, HALO_REACH + 1.0] {
        let e = Outline::new(red, width).check().unwrap_err();
        assert!(e.contains("width"), "{width}: {e}");
        let e = Glow::new(red, width).check().unwrap_err();
        assert!(e.contains("radius"), "{width}: {e}");
    }
    assert!(
        Outline::new(red, HALO_REACH).check().is_ok(),
        "the reach is allowed"
    );
    let bad = Color::linear(f32::NAN, 0.0, 0.0, 1.0);
    assert!(
        Outline::new(bad, 2.0)
            .check()
            .unwrap_err()
            .contains("color")
    );
    assert!(Glow::new(bad, 2.0).check().unwrap_err().contains("color"));
}

#[test]
fn nodes_carry_their_outline_and_glow_into_the_frame() {
    let mut scene = Scene::default();
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::at(0.0, 0.0));
    let plain = scene.add(Pass::World, None, 1, sprite(), Transform::at(20.0, 0.0));
    let outline = Outline::new(Color::linear(0.0, 0.0, 0.0, 1.0), 2.0);
    let glow = Glow::new(Color::linear(1.0, 0.8, 0.2, 1.0), 10.0);
    assert_eq!(scene.set_outline(node, Some(outline)), Ok(true));
    assert_eq!(scene.set_glow(node, Some(glow)), Ok(true));
    let frame = scene.frame(1.0, (100.0, 100.0));
    let items = &frame.world.items;
    let item = items.iter().find(|i| i.node == node).unwrap();
    assert_eq!((item.outline, item.glow), (Some(outline), Some(glow)));
    let other = items.iter().find(|i| i.node == plain).unwrap();
    assert_eq!((other.outline, other.glow), (None, None));
    // Cleared, and refused when bad, leaving what was set.
    assert_eq!(scene.set_outline(node, None), Ok(true));
    let bad = Glow::new(Color::WHITE, -1.0);
    assert!(scene.set_glow(node, Some(bad)).is_err());
    let frame = scene.frame(1.0, (100.0, 100.0));
    let item = frame.world.items.iter().find(|i| i.node == node).unwrap();
    assert_eq!((item.outline, item.glow), (None, Some(glow)));
}

#[test]
fn a_stale_handle_sets_nothing() {
    let mut scene = Scene::default();
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::at(0.0, 0.0));
    scene.remove(node);
    let outline = Outline::new(Color::WHITE, 2.0);
    assert_eq!(scene.set_outline(node, Some(outline)), Ok(false));
    assert_eq!(scene.set_glow(node, None), Ok(false));
}

fn region(id: TextureId) -> Option<Region> {
    (id.0 < 10).then_some(Region {
        page: 0,
        origin: (0.0, 0.0),
        page_size: (64.0, 64.0),
        normal: false,
        height: false,
        nearest: false,
    })
}

fn some_meshes(id: MeshId) -> bool {
    id.0 == 5
}

fn no_text(_: TextId, _: f64) -> Option<(&'static TextLayout, u32)> {
    None
}

#[test]
fn a_halo_draws_just_before_its_node_and_its_silhouette_goes_in_the_mask() {
    let mut scene = Scene::default();
    scene.add(Pass::World, None, 0, sprite(), Transform::at(0.0, 0.0));
    let outlined = scene.add(Pass::World, None, 1, sprite(), Transform::at(20.0, 0.0));
    scene.add(Pass::World, None, 2, sprite(), Transform::at(40.0, 0.0));
    let red = Color::linear(1.0, 0.0, 0.0, 1.0);
    let gold = Color::linear(1.0, 0.8, 0.2, 1.0);
    scene
        .set_outline(outlined, Some(Outline::new(red, 2.0)))
        .unwrap();
    scene
        .set_glow(outlined, Some(Glow::new(gold, 12.0)))
        .unwrap();
    let b = batch(
        &scene.frame(1.0, (100.0, 100.0)),
        region,
        some_meshes,
        no_text,
    );
    let sources: Vec<Source> = b.draws.iter().map(|d| d.source).collect();
    assert_eq!(
        sources,
        [Source::Page(0), Source::Halo, Source::Page(0)],
        "the halo breaks the run, just before its node"
    );
    assert_eq!(b.draws[1].instances, 0..1);
    assert_eq!(b.draws[2].instances, 1..3, "its node starts the next run");
    let halo = b.halo_instances[0];
    let node = b.instances[1];
    assert_eq!(halo.affine, node.affine, "drawn over its node's quad");
    assert_eq!(halo.bounds, [0.0, 0.0, 1.0, 1.0], "a sprite's unit quad");
    assert_eq!(halo.outline, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(halo.glow, [1.0, 0.8, 0.2, 1.0]);
    assert_eq!(halo.params, [1.0, 2.0, 12.0, 0.0], "id 1, width, radius");
    assert_eq!(b.halo_meshes, [None]);
    // The mask draws the node's silhouette with its halo's id in its tint.
    assert_eq!(b.mask_instances.len(), 1);
    assert_eq!(b.mask_instances[0].affine, node.affine);
    assert_eq!(b.mask_instances[0].uv, node.uv);
    assert_eq!(b.mask_instances[0].tint, [1.0, 0.0, 0.0, 1.0]);
    let masks: Vec<Source> = b.mask_draws.iter().map(|d| d.source).collect();
    assert_eq!(masks, [Source::Page(0)]);
    assert_eq!(
        HALO_INSTANCE_BYTES,
        std::mem::size_of::<HaloInstance>() as u64
    );
}

#[test]
fn a_mesh_takes_a_halo_and_text_and_lights_do_not() {
    let mut scene = Scene::default();
    let mesh = Visual::Mesh {
        mesh: MeshId(5),
        tint: Color::WHITE,
    };
    let node = scene.add(Pass::World, None, 0, mesh, Transform::at(0.0, 0.0));
    let outline = Outline::new(Color::WHITE, 1.0);
    scene.set_outline(node, Some(outline)).unwrap();
    let glow_only = scene.add(Pass::World, None, 1, sprite(), Transform::at(9.0, 0.0));
    scene
        .set_glow(glow_only, Some(Glow::new(Color::WHITE, 4.0)))
        .unwrap();
    let b = batch(
        &scene.frame(1.0, (100.0, 100.0)),
        region,
        some_meshes,
        no_text,
    );
    assert_eq!(b.halo_instances.len(), 2);
    assert_eq!(b.halo_instances[0].params[0], 1.0);
    assert_eq!(
        b.halo_instances[1].params,
        [2.0, 0.0, 4.0, 0.0],
        "no outline"
    );
    assert_eq!(b.halo_instances[1].outline, [0.0; 4]);
    let bucket = match b.mask_draws[0].source {
        Source::Mesh { mesh, bucket } => {
            assert_eq!(mesh, MeshId(5));
            bucket
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(
        b.halo_meshes,
        [Some((MeshId(5), bucket)), None],
        "the renderer fills a mesh's bounds"
    );
}
