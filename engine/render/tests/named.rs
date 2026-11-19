//! Track P step 3 in engine-render (`DECISIONS.md`, 2026-11-18, "Track P step 3, names at
//! runtime"): atlas images and shapes added by name, numbered from a base in sorted name order,
//! a duplicate refused as it is added and a clash with a numbered id refused at finish.

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::image::Image;
use engine_render::named::{NamedAtlas, NamedShapes};
use engine_render::scene::{MeshId, TextureId};
use engine_render::shapes::{Paint, Part, Path, Shape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn picture(w: u32) -> Image {
    Image::new((w, 2), vec![255; (w * 2 * 4) as usize]).unwrap()
}

fn square() -> Shape {
    Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 1.0, 1.0),
            Paint::Solid(Color::WHITE),
        )],
        pen: None,
    }
}

#[test]
fn named_images_join_the_atlas_numbered_from_the_base() {
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(TextureId(3), picture(1));
    let mut named = NamedAtlas::new(100);
    named
        .add("ui/lantern", "art/lantern.png", picture(2))
        .unwrap();
    named
        .add_lit(
            "prop/bridge",
            "art/bridge.png",
            picture(3),
            [picture(3), picture(3)],
        )
        .unwrap();
    let dup = named
        .add("ui/lantern", "art/other.png", picture(1))
        .unwrap_err()
        .to_string();
    assert!(
        dup.contains("art/lantern.png") && dup.contains("art/other.png"),
        "{dup}"
    );
    let registry = named.finish(&mut atlas).unwrap();
    assert_eq!(registry.get("prop/bridge").unwrap().id(), 100);
    assert_eq!(registry.get("ui/lantern").unwrap().id(), 101);
    assert!(atlas.has(TextureId(3)) && atlas.has(TextureId(100)) && atlas.has(TextureId(101)));
    let layout = atlas.layout().unwrap();
    assert_eq!(layout.places.len(), 3);
}

#[test]
fn a_named_id_that_clashes_with_a_numbered_one_is_refused() {
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(TextureId(101), picture(1));
    let mut named = NamedAtlas::new(100);
    named.add("prop/a", "a.png", picture(1)).unwrap();
    named.add("prop/b", "b.png", picture(1)).unwrap();
    let e = named.finish(&mut atlas).unwrap_err();
    assert!(e.contains("101") && e.contains("prop/b"), "{e}");
    assert!(!atlas.has(TextureId(100)), "nothing added when one clashes");
}

#[test]
fn named_shapes_come_back_numbered_for_the_renderer_to_add() {
    let mut named = NamedShapes::new(10);
    named.add("ui/frame", "code", square()).unwrap();
    named.add("ui/arrow", "code", square()).unwrap();
    let (registry, shapes) = named.finish(|id| id == MeshId(2)).unwrap();
    let ids: Vec<u32> = shapes.iter().map(|(id, _)| id.0).collect();
    assert_eq!(ids, [10, 11]);
    assert_eq!(registry.get("ui/arrow").unwrap().id(), 10);
    let mut clash = NamedShapes::new(2);
    clash.add("ui/x", "code", square()).unwrap();
    let e = clash.finish(|id| id == MeshId(2)).unwrap_err();
    assert!(e.contains("ui/x") && e.contains('2'), "{e}");
}
