//! The coverage and overdraw report (`DECISIONS.md`, "Coverage and overdraw report"): what each
//! item contributes to the final image, overdraw, the prune list, masks, meshes, text, layer
//! groups, the readable lines and the heatmap.

use engine_render::color::Color;
use engine_render::coverage::{
    CoverageLookup, CoverageReport, CoverageSettings, FrameCost, Mask, PassCost, Triangle,
    coverage, heat,
};
use engine_render::groups::{LayerGroup, validate};
use engine_render::image::Image;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::transform::Transform;
use std::collections::HashMap;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (40.0, 20.0);
const SOLID: TextureId = TextureId(1);
const CORNERLESS: TextureId = TextureId(2);

/// Every cell at full resolution: 800 cells.
fn full() -> CoverageSettings {
    CoverageSettings {
        scale: 1.0,
        ..CoverageSettings::DEFAULT
    }
}

#[derive(Default)]
struct Lookup {
    masks: HashMap<TextureId, Mask>,
    meshes: HashMap<MeshId, Vec<Triangle>>,
    texts: HashMap<TextId, (Vec<[f64; 4]>, f32)>,
}

impl CoverageLookup for Lookup {
    fn mask(&self, id: TextureId) -> Option<&Mask> {
        self.masks.get(&id)
    }
    fn triangles(&self, id: MeshId) -> Option<Vec<Triangle>> {
        self.meshes.get(&id).cloned()
    }
    fn glyph_boxes(&self, id: TextId) -> Option<(Vec<[f64; 4]>, f32)> {
        self.texts.get(&id).cloned()
    }
}

fn lookup() -> Lookup {
    let mut l = Lookup::default();
    let solid = Image::new((2, 2), vec![255; 16]).unwrap();
    l.masks.insert(SOLID, Mask::from_image(&solid, 64));
    // The top-right texel clear.
    let mut rgba = vec![255; 16];
    rgba[7] = 0;
    l.masks.insert(
        CORNERLESS,
        Mask::from_image(&Image::new((2, 2), rgba).unwrap(), 64),
    );
    l
}

fn square(texture: TextureId, size: f64, tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 2.0,
            height: 2.0,
        },
        size: (size, size),
        anchor: (0.0, 0.0),
        tint,
    })
}

/// A scene viewing world (20, 10) at zoom 1: world units are viewport pixels.
fn scene() -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (20.0, 10.0),
        zoom: 1.0,
    });
    scene
}

fn report(scene: &Scene, groups: &[LayerGroup], settings: CoverageSettings) -> CoverageReport {
    let frame = scene.frame(1.0, VIEWPORT);
    coverage(&frame, groups, VIEWPORT, &settings, &lookup())
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_hidden_item_contributes_nothing_and_both_count_as_overdraw() {
    let mut scene = scene();
    let white = Color::WHITE;
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 10.0, white),
        Transform::IDENTITY,
    );
    scene.add(
        Pass::World,
        None,
        1,
        square(SOLID, 10.0, white),
        Transform::IDENTITY,
    );
    let r = report(&scene, &[], full());
    assert_eq!(r.size, (40, 20));
    assert!(
        close(r.items[0].contribution, 0.0),
        "hidden: {:?}",
        r.items[0]
    );
    assert!(close(r.items[1].contribution, 100.0 / 800.0));
    assert!(close(r.items[0].covered, 100.0 / 800.0));
    assert!(close(r.mean_layers, 200.0 / 800.0));
    assert!(close(r.mean_layers_covered, 2.0));
    assert_eq!(r.peak, 2);
    assert_eq!(r.histogram[0], 700);
    assert_eq!(r.histogram[2], 100);
    assert_eq!(r.histogram.iter().sum::<u32>(), 800);
}

#[test]
fn a_veil_shares_the_pixels_it_covers() {
    let mut scene = scene();
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 10.0, Color::WHITE),
        Transform::IDENTITY,
    );
    let veil = Color::linear(0.0, 0.0, 0.0, 0.5);
    scene.add(
        Pass::World,
        None,
        1,
        square(SOLID, 10.0, veil),
        Transform::IDENTITY,
    );
    let r = report(&scene, &[], full());
    assert!(close(r.items[0].contribution, 50.0 / 800.0));
    assert!(close(r.items[1].contribution, 50.0 / 800.0));
}

#[test]
fn an_additive_glow_counts_by_its_brightness_and_hides_nothing() {
    let mut scene = scene();
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 10.0, Color::WHITE),
        Transform::IDENTITY,
    );
    let glow = Color::glow(0.25, 0.25, 0.25);
    scene.add(
        Pass::World,
        None,
        1,
        square(SOLID, 10.0, glow),
        Transform::IDENTITY,
    );
    let r = report(&scene, &[], full());
    assert!(
        close(r.items[1].contribution, 0.25 * 100.0 / 800.0),
        "{:?}",
        r.items[1]
    );
    assert!(
        close(r.items[0].contribution, 100.0 / 800.0),
        "nothing hidden under a glow"
    );
    assert_eq!(r.peak, 2, "a glow still draws");
}

#[test]
fn clear_texels_of_a_mask_cover_nothing() {
    let mut scene = scene();
    scene.add(
        Pass::World,
        None,
        0,
        square(CORNERLESS, 10.0, Color::WHITE),
        Transform::IDENTITY,
    );
    let r = report(&scene, &[], full());
    assert!(close(r.items[0].covered, 75.0 / 800.0), "{:?}", r.items[0]);
    assert_eq!(
        r.counts[(2 * 40 + 7) as usize],
        0,
        "the clear corner (top right)"
    );
    assert_eq!(r.counts[(2 * 40 + 2) as usize], 1);
}

#[test]
fn masks_shrink_to_their_largest_side_by_averaging() {
    let mut rgba = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            let a = if x < 2 && y < 2 { 255 } else { 0 };
            rgba.extend([255, 255, 255, a]);
        }
    }
    let mask = Mask::from_image(&Image::new((4, 4), rgba).unwrap(), 2);
    assert_eq!(mask.size, (2, 2));
    assert_eq!(mask.texture_size, (4, 4));
    assert_eq!(mask.alpha, [255, 0, 0, 0]);
    assert_eq!(
        Mask::from_image(&Image::new((4, 4), vec![255; 64]).unwrap(), 64).size,
        (4, 4)
    );
}

#[test]
fn meshes_cover_their_triangles() {
    let mut scene = scene();
    let mut l = lookup();
    l.meshes.insert(
        MeshId(1),
        vec![Triangle {
            points: [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]],
            alpha: 1.0,
        }],
    );
    let mesh = Visual::Mesh {
        mesh: MeshId(1),
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, mesh, Transform::IDENTITY);
    let r = coverage(&scene.frame(1.0, VIEWPORT), &[], VIEWPORT, &full(), &l);
    // Cell centres (i + 0.5, j + 0.5) inside x + y < 10: i + j <= 8.
    assert!(close(r.items[0].covered, 45.0 / 800.0), "{:?}", r.items[0]);
}

#[test]
fn text_covers_its_glyph_boxes_at_its_alpha() {
    let mut scene = scene();
    let mut l = lookup();
    l.texts.insert(
        TextId(1),
        (vec![[0.0, 0.0, 4.0, 5.0], [6.0, 0.0, 4.0, 5.0]], 0.5),
    );
    let text = Visual::Text {
        text: TextId(1),
        tint: Color::WHITE,
    };
    scene.add(Pass::Screen, None, 0, text, Transform::at(10.0, 10.0));
    let r = coverage(&scene.frame(1.0, VIEWPORT), &[], VIEWPORT, &full(), &l);
    assert!(close(r.items[0].covered, 40.0 / 800.0));
    assert!(close(r.items[0].contribution, 20.0 / 800.0));
    assert_eq!(r.items[0].group, None, "the screen pass");
}

#[test]
fn groups_see_through_their_parallax_and_count_apart() {
    let mut scene = scene();
    scene.teleport_view(View {
        center: (30.0, 10.0),
        zoom: 1.0,
    });
    scene.add(
        Pass::World,
        None,
        -5,
        square(SOLID, 4.0, Color::WHITE),
        Transform::at(10.0, 0.0),
    );
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 4.0, Color::WHITE),
        Transform::at(10.0, 0.0),
    );
    let mut far = LayerGroup::new(-10..=-1);
    far.parallax = (0.5, 1.0);
    far.scale = 0.5;
    let groups = validate(&[far]).unwrap();
    let r = report(&scene, &groups, full());
    // The near square is at 0. The far group sees the camera at x 15 (half of 30), so its
    // square, also at world x 10, is drawn at 15.
    let count = |x: u32, y: u32| r.counts[(y * 40 + x) as usize];
    assert_eq!((count(1, 1), count(16, 1), count(11, 1)), (1, 1, 0));
    assert_eq!((r.items[0].group, r.items[1].group), (Some(0), Some(1)));
    assert_eq!(r.groups.len(), 2);
    assert!(close(r.groups[0].1, 16.0 / 800.0) && close(r.groups[1].1, 16.0 / 800.0));
}

#[test]
fn the_prune_list_holds_what_barely_contributes_least_first() {
    let mut scene = scene();
    let white = Color::WHITE;
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 10.0, white),
        Transform::IDENTITY,
    );
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 2.0, white),
        Transform::at(20.0, 0.0),
    );
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 1.0, white),
        Transform::at(30.0, 0.0),
    );
    let settings = CoverageSettings {
        prune_below: 0.01,
        ..full()
    };
    let r = report(&scene, &[], settings);
    assert_eq!(r.prune, [2, 1], "1 cell, then 4; the big square stays");
    assert_eq!(CoverageSettings::DEFAULT.prune_below, 0.001);
    assert_eq!(CoverageSettings::DEFAULT.scale, 0.25);
}

#[test]
fn the_default_scale_counts_a_quarter_size_grid() {
    let mut scene = scene();
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 8.0, Color::WHITE),
        Transform::IDENTITY,
    );
    let r = report(&scene, &[], CoverageSettings::DEFAULT);
    assert_eq!(r.size, (10, 5));
    assert!(close(r.items[0].covered, 4.0 / 50.0));
}

#[test]
fn the_report_reads_as_lines() {
    let mut scene = scene();
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 10.0, Color::WHITE),
        Transform::IDENTITY,
    );
    scene.add(
        Pass::World,
        None,
        1,
        square(SOLID, 10.0, Color::WHITE),
        Transform::IDENTITY,
    );
    let lines = report(&scene, &[], full()).lines();
    assert_eq!(
        lines[0],
        "overdraw: 0.25 layers a pixel, 2.00 where covered, peak 2"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "world layer 0 sprite: covers 12.50%, contributes 0.00% (prune)"),
        "{lines:#?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "world layer 1 sprite: covers 12.50%, contributes 12.50%"),
        "{lines:#?}"
    );
}

#[test]
fn the_heatmap_colors_each_cell_by_its_layers() {
    let mut scene = scene();
    scene.add(
        Pass::World,
        None,
        0,
        square(SOLID, 10.0, Color::WHITE),
        Transform::IDENTITY,
    );
    scene.add(
        Pass::World,
        None,
        1,
        square(SOLID, 5.0, Color::WHITE),
        Transform::IDENTITY,
    );
    let image = report(&scene, &[], full()).heatmap();
    assert_eq!(image.size(), (40, 20));
    let pixel = |x: usize, y: usize| {
        let i = (y * 40 + x) * 4;
        [
            image.rgba()[i],
            image.rgba()[i + 1],
            image.rgba()[i + 2],
            image.rgba()[i + 3],
        ]
    };
    assert_eq!(pixel(1, 1), heat(2));
    assert_eq!(pixel(8, 8), heat(1));
    assert_eq!(pixel(30, 15), heat(0));
    assert_eq!(heat(0), [0, 0, 0, 255]);
    assert_eq!(heat(1), [0, 0, 255, 255]);
    assert_eq!(heat(4), [0, 255, 0, 255]);
    assert_eq!(heat(32), [255, 255, 255, 255]);
    assert_eq!(heat(99), heat(32));
    let png = image.encode_png().unwrap();
    assert_eq!(
        Image::decode_png(&png).unwrap(),
        image,
        "the PNG round-trips"
    );
}

#[test]
fn a_frames_cost_adds_up_its_passes_and_reads_as_lines() {
    let passes = vec![
        PassCost::new("layer group", (64, 36)),
        PassCost {
            label: "scene",
            size: (128, 72),
            samples: 1,
            attachments: 2,
        },
        PassCost {
            label: "frame",
            size: (128, 72),
            samples: 4,
            attachments: 1,
        },
    ];
    let cost = FrameCost::new(passes, 3 * 1024 * 1024 / 2);
    assert_eq!(cost.pixels, 64 * 36 + 128 * 72 * 2 + 128 * 72 * 4);
    assert_eq!(
        cost.lines(),
        [
            "3 passes, 57600 pixels written, 1.50 MiB of targets",
            "layer group: 64x36",
            "scene: 128x72, 2 targets",
            "frame: 128x72, 4 samples",
        ]
    );
}
