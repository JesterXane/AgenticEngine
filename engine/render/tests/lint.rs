//! The scene lint (`DECISIONS.md`, "3b-lint, scene lint" through "3b-lint feet"): edge profiles,
//! grounding, crossings, burial, accepted findings, pictures against their solids.

use engine_render::color::Color;
use engine_render::coverage::{CoverageLookup, Mask, Triangle};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::lint::{Check, Edges, LintSettings, LintSpec, Select, Side, lint, pixels};
use engine_render::scene::{
    MeshId, NodeId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual,
};
use engine_render::transform::Transform;
use std::collections::HashMap;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A `w`×`h` image, transparent but for the texels `opaque` lists at the given alpha.
fn image(w: u32, h: u32, opaque: &[(u32, u32, u8)]) -> Image {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for &(x, y, a) in opaque {
        rgba[((y * w + x) * 4 + 3) as usize] = a;
    }
    Image::new((w, h), rgba).unwrap()
}

#[test]
fn edges_are_each_columns_highest_and_lowest_opaque_texel() {
    // Column 0: texels 1 to 3; column 1: one texel at 2; column 2: none; column 3: alpha 127
    // only (under half, so not opaque) and 128 at row 4 (half, so opaque).
    let art = image(
        4,
        5,
        &[
            (0, 1, 255),
            (0, 2, 200),
            (0, 3, 255),
            (1, 2, 128),
            (3, 0, 127),
            (3, 4, 128),
        ],
    );
    let edges = Edges::from_image(&art);
    assert_eq!(edges.size, (4, 5));
    assert_eq!(edges.column(0), Some((1, 3)));
    assert_eq!(edges.column(1), Some((2, 2)));
    assert_eq!(edges.column(2), None);
    assert_eq!(edges.column(3), Some((4, 4)));
    assert_eq!(edges.column(4), None, "past the art");
}

#[test]
fn an_empty_image_has_no_edges() {
    let edges = Edges::from_image(&image(3, 2, &[]));
    assert!((0..3).all(|x| edges.column(x).is_none()));
}

// The checks run on a 192×108 viewport, a tenth of 1080p: world units are viewport pixels, and
// one unit is 10 pixels at 1080p, so the 2 px tolerance is 0.2 units.
const VIEWPORT: (f64, f64) = (192.0, 108.0);
/// Solid art, 2×2.
const GROUND: TextureId = TextureId(1);
/// A table, 4×4: a top two rows deep and a leg at each end.
const TABLE: TextureId = TextureId(2);
/// A post, 1×4, solid.
const POST: TextureId = TextureId(3);
/// Solid blocks, 2×2.
const BLOCK: TextureId = TextureId(4);
/// A solid square mesh, one unit a side, its origin at its bottom middle.
const CRATE: MeshId = MeshId(1);

#[derive(Default)]
struct Lookup {
    masks: HashMap<TextureId, Mask>,
    edges: HashMap<TextureId, Edges>,
    meshes: HashMap<MeshId, Vec<Triangle>>,
}

impl CoverageLookup for Lookup {
    fn mask(&self, id: TextureId) -> Option<&Mask> {
        self.masks.get(&id)
    }
    fn triangles(&self, id: MeshId) -> Option<Vec<Triangle>> {
        self.meshes.get(&id).cloned()
    }
    fn glyph_boxes(&self, _: TextId) -> Option<(Vec<[f64; 4]>, f32)> {
        None
    }
    fn edges(&self, id: TextureId) -> Option<&Edges> {
        self.edges.get(&id)
    }
}

fn lookup() -> Lookup {
    let mut l = Lookup::default();
    let solid = |w: u32, h: u32| {
        let all: Vec<(u32, u32, u8)> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y, 255)))
            .collect();
        image(w, h, &all)
    };
    let mut table = Vec::new();
    for x in 0..4 {
        table.extend([(x, 0, 255), (x, 1, 255)]);
    }
    table.extend([(0, 2, 255), (0, 3, 255), (3, 2, 255), (3, 3, 255)]);
    let art = [
        (GROUND, solid(2, 2)),
        (TABLE, image(4, 4, &table)),
        (POST, solid(1, 4)),
        (BLOCK, solid(2, 2)),
    ];
    for (id, picture) in art {
        l.masks.insert(id, Mask::from_image(&picture, 64));
        l.edges.insert(id, Edges::from_image(&picture));
    }
    let tri = |points| Triangle { points, alpha: 1.0 };
    l.meshes.insert(
        CRATE,
        vec![
            tri([[-0.5, -1.0], [0.5, -1.0], [0.5, 0.0]]),
            tri([[-0.5, -1.0], [0.5, 0.0], [-0.5, 0.0]]),
        ],
    );
    l
}

fn sprite(texture: TextureId, texels: (f64, f64), size: (f64, f64), anchor: (f64, f64)) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: texels.0,
            height: texels.1,
        },
        size,
        anchor,
        tint: Color::WHITE,
    })
}

/// World units are viewport pixels; the ground's top runs along y = 60 across the view.
fn scene() -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((96.0, 54.0), 1.0));
    let ground = sprite(GROUND, (2.0, 2.0), (192.0, 20.0), (0.0, 0.0));
    scene.add(Pass::World, None, 0, ground, Transform::at(0.0, 60.0));
    scene
}

/// A table 20 units a side standing with its legs' bottoms at (x, y).
fn table(scene: &mut Scene, x: f64, y: f64) {
    let visual = sprite(TABLE, (4.0, 4.0), (20.0, 20.0), (0.5, 1.0));
    scene.add(Pass::World, None, 5, visual, Transform::at(x, y));
}

fn settings() -> LintSettings {
    LintSettings {
        scale: 1.0,
        ..LintSettings::DEFAULT
    }
}

fn spec() -> LintSpec {
    LintSpec::new()
        .backdrop(Select::texture(GROUND))
        .surface(Select::texture(GROUND))
        .stands_on(Select::texture(TABLE), Select::texture(GROUND))
        .rooted_in(Select::texture(POST), Select::texture(GROUND))
        .rooted_in(Select::mesh(CRATE), Select::texture(GROUND))
}

/// The failing findings' checks and amounts, rounded to a tenth.
fn failing(scene: &Scene, spec: &LintSpec, groups: &[LayerGroup]) -> Vec<(Check, f64)> {
    let frame = scene.frame(1.0, VIEWPORT);
    let findings = lint(&frame, groups, VIEWPORT, spec, &settings(), &lookup());
    findings
        .failing()
        .map(|f| (f.check, (f.amount * 10.0).round() / 10.0))
        .collect()
}

#[test]
fn a_prop_standing_on_its_surface_passes_and_its_bed_is_not_a_foot() {
    let mut s = scene();
    table(&mut s, 50.0, 60.0);
    // Within the 2 px tolerance: 1 px at 1080p down.
    table(&mut s, 120.0, 60.1);
    assert_eq!(failing(&s, &spec(), &[]), []);
}

#[test]
fn a_prop_floating_or_sunk_beyond_2_px_at_1080p_is_a_finding() {
    let mut s = scene();
    table(&mut s, 50.0, 59.0);
    assert_eq!(failing(&s, &spec(), &[]), [(Check::Floating, 10.0)]);
    let mut s = scene();
    table(&mut s, 50.0, 60.5);
    assert_eq!(failing(&s, &spec(), &[]), [(Check::Sunk, 5.0)]);
}

#[test]
fn a_rooted_prop_may_sink_but_never_float() {
    let post = |_: f64| sprite(POST, (1.0, 4.0), (4.0, 16.0), (0.5, 1.0));
    let mut s = scene();
    s.add(Pass::World, None, -1, post(0.0), Transform::at(30.0, 66.0));
    assert_eq!(failing(&s, &spec(), &[]), []);
    let mut s = scene();
    s.add(Pass::World, None, -1, post(0.0), Transform::at(30.0, 58.0));
    assert_eq!(failing(&s, &spec(), &[]), [(Check::Floating, 20.0)]);
}

#[test]
fn a_mesh_props_feet_come_from_its_triangles() {
    let crate_at = |s: &mut Scene, y: f64| {
        let visual = Visual::Mesh {
            mesh: CRATE,
            tint: Color::WHITE,
        };
        let at = Transform {
            translation: (80.0, y),
            rotation: 0.0,
            scale: (10.0, 10.0),
        };
        s.add(Pass::World, None, 5, visual, at);
    };
    let mut s = scene();
    crate_at(&mut s, 62.0);
    assert_eq!(failing(&s, &spec(), &[]), []);
    let mut s = scene();
    crate_at(&mut s, 57.0);
    assert_eq!(failing(&s, &spec(), &[]), [(Check::Floating, 30.0)]);
}

#[test]
fn a_prop_with_no_surface_under_it_floats() {
    let mut s = Scene::default();
    s.teleport_view(View::new((96.0, 54.0), 1.0));
    let ground = sprite(GROUND, (2.0, 2.0), (60.0, 20.0), (0.0, 0.0));
    s.add(Pass::World, None, 0, ground, Transform::at(0.0, 60.0));
    table(&mut s, 150.0, 60.0);
    let found = failing(&s, &spec(), &[]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, Check::Floating);
    assert!(found[0].1.is_infinite(), "{found:?}");
}

#[test]
fn grounding_is_measured_through_a_layer_groups_view() {
    let mut s = scene();
    table(&mut s, 50.0, 60.0);
    s.set_view(View::new((120.0, 54.0), 1.0));
    // Both the ground and the table pan at half speed, together.
    let groups = [LayerGroup {
        parallax: (0.5, 1.0),
        ..LayerGroup::new(-10..=10)
    }];
    assert_eq!(failing(&s, &spec(), &groups), []);
}

fn block(s: &mut Scene, layer: i32, x: f64, y: f64, alpha: f32) {
    let mut visual = sprite(BLOCK, (2.0, 2.0), (10.0, 10.0), (0.0, 0.0));
    if let Visual::Sprite(sprite) = &mut visual {
        sprite.tint = Color::linear(alpha, alpha, alpha, alpha);
    }
    s.add(Pass::World, None, layer, visual, Transform::at(x, y));
}

#[test]
fn props_overlapping_more_than_005_percent_of_the_screen_cross() {
    // 0.05% of 192×108 cells is 10.4 cells: a 2×10 overlap is 20, a 1×10 one is 10.
    let mut s = scene();
    block(&mut s, 1, 100.0, 10.0, 1.0);
    block(&mut s, 2, 108.0, 10.0, 1.0);
    let found = failing(&s, &spec(), &[]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, Check::Crossing);
    assert!((found[0].1 - 0.0).abs() < 0.1, "a share of the screen");

    let mut s = scene();
    block(&mut s, 1, 100.0, 10.0, 1.0);
    block(&mut s, 2, 109.0, 10.0, 1.0);
    assert_eq!(failing(&s, &spec(), &[]), [], "under the threshold");
}

#[test]
fn declared_overlaps_backdrops_and_see_through_items_never_cross() {
    let one = Select::texture(BLOCK).on_layer(1);
    let two = Select::texture(BLOCK).on_layer(2);
    let mut s = scene();
    block(&mut s, 1, 100.0, 10.0, 1.0);
    block(&mut s, 2, 105.0, 10.0, 1.0);
    assert_eq!(failing(&s, &spec().may_overlap(two, one), &[]), []);
    assert_eq!(failing(&s, &spec().backdrop(one), &[]), []);
    // A glow (alpha 0) hides nothing, so it crosses nothing.
    let mut s = scene();
    block(&mut s, 1, 100.0, 10.0, 1.0);
    block(&mut s, 2, 105.0, 10.0, 0.0);
    assert_eq!(failing(&s, &spec(), &[]), []);
}

#[test]
fn an_item_more_than_half_hidden_is_buried_unless_it_may_be() {
    let front = Select::texture(BLOCK).on_layer(2);
    let back = Select::texture(BLOCK).on_layer(1);
    let crossing_ok = |spec: LintSpec| spec.may_overlap(front, back);
    // 6 of the back block's 10 columns hidden.
    let mut s = scene();
    block(&mut s, 1, 100.0, 10.0, 1.0);
    block(&mut s, 2, 104.0, 10.0, 1.0);
    assert_eq!(
        failing(&s, &crossing_ok(spec()), &[]),
        [(Check::Buried, 0.6)]
    );
    // 4 of 10 hidden: fine.
    let mut s = scene();
    block(&mut s, 1, 100.0, 10.0, 1.0);
    block(&mut s, 2, 106.0, 10.0, 1.0);
    assert_eq!(failing(&s, &crossing_ok(spec()), &[]), []);
    // Declared.
    let mut s = scene();
    block(&mut s, 1, 100.0, 10.0, 1.0);
    block(&mut s, 2, 104.0, 10.0, 1.0);
    let spec = crossing_ok(spec()).may_hide(front, back);
    assert_eq!(failing(&s, &spec, &[]), []);
}

#[test]
fn an_accepted_finding_passes_and_prints_its_reason() {
    let mut s = scene();
    table(&mut s, 50.0, 59.0);
    let spec = spec().accept(Check::Floating, Select::texture(TABLE), "a magic table");
    assert_eq!(failing(&s, &spec, &[]), []);
    let frame = s.frame(1.0, VIEWPORT);
    let findings = lint(&frame, &[], VIEWPORT, &spec, &settings(), &lookup());
    let lines = findings.lines().join("\n");
    assert!(lines.contains("floating"), "{lines}");
    assert!(lines.contains("accepted: a magic table"), "{lines}");
}

#[test]
fn a_selector_narrowed_to_a_layer_checks_only_that_layer() {
    let mut s = scene();
    // A floating table on layer 5 (checked) and one on layer 6 (not named by the spec).
    table(&mut s, 50.0, 59.0);
    let visual = sprite(TABLE, (4.0, 4.0), (20.0, 20.0), (0.5, 1.0));
    s.add(Pass::World, None, 6, visual, Transform::at(120.0, 50.0));
    let spec = LintSpec::new()
        .backdrop(Select::texture(GROUND))
        .surface(Select::texture(GROUND))
        .stands_on(Select::texture(TABLE).on_layer(5), Select::texture(GROUND));
    assert_eq!(failing(&s, &spec, &[]), [(Check::Floating, 10.0)]);
}

#[test]
fn findings_carry_the_frames_time() {
    let mut s = scene();
    table(&mut s, 50.0, 59.0);
    s.teleport_time(2.5);
    let frame = s.frame(1.0, VIEWPORT);
    let findings = lint(&frame, &[], VIEWPORT, &spec(), &settings(), &lookup());
    assert_eq!(findings.failing().next().unwrap().time, 2.5);
}

#[test]
#[should_panic(expected = "isn't declared a surface")]
fn grounding_on_an_undeclared_surface_is_a_spec_error() {
    let spec = LintSpec::new().stands_on(Select::texture(TABLE), Select::texture(GROUND));
    let frame = scene().frame(1.0, VIEWPORT);
    lint(&frame, &[], VIEWPORT, &spec, &settings(), &lookup());
}

/// An image twice the viewport's size, each pixel's grey from `grey(x, y)`.
fn rendered(grey: impl Fn(u32, u32) -> u8) -> (Vec<u8>, (u32, u32)) {
    let size = (VIEWPORT.0 as u32 * 2, VIEWPORT.1 as u32 * 2);
    let mut rgba = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let g = grey(x, y);
            rgba.extend([g, g, g, 255]);
        }
    }
    (rgba, size)
}

/// Two blocks 20 units a side meeting at x = 60 (pixel 120), from y = 40 to 60.
fn two_tiles() -> Scene {
    let mut s = scene();
    for x in [40.0, 60.0] {
        let visual = sprite(BLOCK, (2.0, 2.0), (20.0, 20.0), (0.0, 0.0));
        s.add(Pass::World, None, 3, visual, Transform::at(x, 40.0));
    }
    s
}

fn pixel_failing(scene: &Scene, spec: &LintSpec, image: &(Vec<u8>, (u32, u32))) -> Vec<Check> {
    let frame = scene.frame(1.0, VIEWPORT);
    let settings = settings();
    let found = pixels(
        &image.0,
        image.1,
        &frame,
        &[],
        VIEWPORT,
        spec,
        &settings,
        &lookup(),
    );
    found.failing().map(|f| f.check).collect()
}

#[test]
fn a_step_where_tiles_meet_is_a_seam() {
    // A gentle ramp, 1 level a pixel, that jumps 40 levels at the joint.
    let jump = rendered(|x, _| (x / 2) as u8 + if x >= 120 { 40 } else { 0 });
    assert_eq!(pixel_failing(&two_tiles(), &spec(), &jump), [Check::Seam]);
    // The same ramp unbroken.
    let smooth = rendered(|x, _| (x / 2) as u8);
    assert_eq!(pixel_failing(&two_tiles(), &spec(), &smooth), []);
}

#[test]
fn a_joint_no_rougher_than_the_art_inside_it_is_no_seam() {
    // Every pixel steps 30 levels from its neighbour, the joint included.
    let rough = rendered(|x, y| ((x + y) % 2) as u8 * 30 + (y % 7) as u8 + 100);
    assert_eq!(pixel_failing(&two_tiles(), &spec(), &rough), []);
}

#[test]
fn a_seam_on_few_rows_passes_and_on_many_fails() {
    // The joint's rows run from pixel 80 to 120: a jump on 3 of 40 is under 10%, on 8 over.
    let on_rows = |rows: u32| {
        rendered(move |x, y| {
            if x >= 120 && (80..80 + rows).contains(&y) {
                200
            } else {
                100
            }
        })
    };
    assert_eq!(pixel_failing(&two_tiles(), &spec(), &on_rows(3)), []);
    assert_eq!(
        pixel_failing(&two_tiles(), &spec(), &on_rows(8)),
        [Check::Seam]
    );
}

fn posts(xs: &[f64], heights: &[f64]) -> Scene {
    let mut s = scene();
    for (&x, &h) in xs.iter().zip(heights) {
        let visual = sprite(POST, (1.0, 4.0), (4.0, h), (0.5, 1.0));
        s.add(Pass::World, None, -1, visual, Transform::at(x, 66.0));
    }
    s
}

#[test]
fn three_copies_at_one_size_and_spacing_repeat() {
    let flat = rendered(|_, _| 100);
    let same = posts(&[20.0, 40.0, 60.0], &[16.0, 16.0, 16.0]);
    assert_eq!(pixel_failing(&same, &spec(), &flat), [Check::Repetition]);
    // Spacing that varies by 10%, or sizes that do, or only two copies: no finding.
    let spaced = posts(&[20.0, 40.0, 62.0], &[16.0, 16.0, 16.0]);
    assert_eq!(pixel_failing(&spaced, &spec(), &flat), []);
    let sized = posts(&[20.0, 40.0, 60.0], &[16.0, 17.6, 16.0]);
    assert_eq!(pixel_failing(&sized, &spec(), &flat), []);
    let two = posts(&[20.0, 40.0], &[16.0, 16.0]);
    assert_eq!(pixel_failing(&two, &spec(), &flat), []);
}

// The drawn-versus-solid check (`DECISIONS.md`, 2026-11-17, "Track A step 1"): a picture's
// opaque bounds against the solid box it pictures, in world units, 4 units allowed per side.

/// Art 4×4 texels, opaque only in its middle 2×2: a transparent margin a texel wide, as a
/// paper rim or a shadow drawn around a picture's body would be.
const MARGINED: TextureId = TextureId(5);

fn solid_lookup() -> Lookup {
    let mut l = lookup();
    let middle = image(4, 4, &[(1, 1, 255), (2, 1, 255), (1, 2, 255), (2, 2, 255)]);
    l.masks.insert(MARGINED, Mask::from_image(&middle, 64));
    l.edges.insert(MARGINED, Edges::from_image(&middle));
    l
}

fn solid_box(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// The off-solid findings that fail: each side and its gap in world units, to a tenth.
fn off_solid(scene: &Scene, spec: &LintSpec) -> Vec<(Option<Side>, f64)> {
    let frame = scene.frame(1.0, VIEWPORT);
    lint(&frame, &[], VIEWPORT, spec, &settings(), &solid_lookup())
        .failing()
        .filter(|f| f.check == Check::OffSolid)
        .map(|f| (f.side, (f.amount * 10.0).round() / 10.0))
        .collect()
}

/// A paper step's picture, 160 by 40 units of solid art, its anchor at `anchor`, placed at `at`.
fn step(s: &mut Scene, anchor: (f64, f64), at: (f64, f64)) -> NodeId {
    let visual = sprite(BLOCK, (2.0, 2.0), (160.0, 40.0), anchor);
    s.add(Pass::World, None, 5, visual, Transform::at(at.0, at.1))
}

#[test]
fn a_picture_within_4_units_of_its_solid_passes() {
    let mut s = scene();
    // The box runs 0 to 160 across and 10 to 50 down; the picture is drawn 3 right and 4 up.
    let node = step(&mut s, (0.5, 0.5), (83.0, 26.0));
    let spec = spec().pictures(node, solid_box(0.0, 10.0, 160.0, 40.0));
    assert_eq!(off_solid(&s, &spec), []);
}

#[test]
fn the_80_unit_anchor_slip_fails_and_passes_once_fixed() {
    // lanternfold's paper steps before 46856f9: the sprite anchored at its corner but placed
    // from the box's middle, so it was drawn 80 units right of its solid and 20 below.
    let solid = solid_box(0.0, 10.0, 160.0, 40.0);
    let mut s = scene();
    let node = step(&mut s, (0.0, 0.0), (80.0, 30.0));
    assert_eq!(
        off_solid(&s, &spec().pictures(node, solid)),
        [
            (Some(Side::Left), 80.0),
            (Some(Side::Top), 20.0),
            (Some(Side::Right), 80.0),
            (Some(Side::Bottom), 20.0),
        ]
    );
    // Fixed: anchored at its middle, placed from the middle.
    let mut s = scene();
    let node = step(&mut s, (0.5, 0.5), (80.0, 30.0));
    assert_eq!(off_solid(&s, &spec().pictures(node, solid)), []);
}

#[test]
fn a_side_just_past_4_units_fails() {
    let mut s = scene();
    let node = step(&mut s, (0.5, 0.5), (80.0, 30.0));
    // The box's right side is 4.5 units short of the picture's; the rest match.
    let spec = spec().pictures(node, solid_box(0.0, 10.0, 155.5, 40.0));
    assert_eq!(off_solid(&s, &spec), [(Some(Side::Right), 4.5)]);
}

#[test]
fn only_the_pictures_opaque_texels_count() {
    // 40 units square with a transparent margin of 10 all round: its opaque body is 20 square.
    let picture = |s: &mut Scene| {
        let visual = sprite(MARGINED, (4.0, 4.0), (40.0, 40.0), (0.5, 0.5));
        s.add(Pass::World, None, 5, visual, Transform::at(50.0, 30.0))
    };
    let mut s = scene();
    let node = picture(&mut s);
    assert_eq!(
        off_solid(
            &s,
            &spec().pictures(node, solid_box(40.0, 20.0, 20.0, 20.0))
        ),
        []
    );
    // Against a box the size of the whole sprite, every side is 10 units off.
    let found = off_solid(
        &s,
        &spec().pictures(node, solid_box(30.0, 10.0, 40.0, 40.0)),
    );
    assert_eq!(found.len(), 4, "{found:?}");
    assert!(found.iter().all(|&(_, gap)| gap == 10.0), "{found:?}");
}

#[test]
fn a_mesh_picture_is_measured_from_its_triangles() {
    // The crate, scaled 10, its bottom middle at (80, 40): it covers 75 to 85 and 30 to 40.
    let mut s = scene();
    let visual = Visual::Mesh {
        mesh: CRATE,
        tint: Color::WHITE,
    };
    let at = Transform {
        translation: (80.0, 40.0),
        rotation: 0.0,
        scale: (10.0, 10.0),
    };
    let node = s.add(Pass::World, None, 5, visual, at);
    assert_eq!(
        off_solid(
            &s,
            &spec().pictures(node, solid_box(75.0, 30.0, 10.0, 10.0))
        ),
        []
    );
    assert_eq!(
        off_solid(
            &s,
            &spec().pictures(node, solid_box(69.0, 30.0, 16.0, 10.0))
        ),
        [(Some(Side::Left), 6.0)]
    );
}

#[test]
fn the_check_is_in_world_units_whatever_the_view() {
    // Zoomed in twice and panned: the slip is still 80 units, not 160 pixels.
    let solid = solid_box(0.0, 10.0, 160.0, 40.0);
    let mut s = scene();
    s.teleport_view(View::new((120.0, 40.0), 2.0));
    let node = step(&mut s, (0.0, 0.0), (80.0, 30.0));
    let found = off_solid(&s, &spec().pictures(node, solid));
    assert_eq!(found[0], (Some(Side::Left), 80.0), "{found:?}");
}

#[test]
fn a_picture_meant_to_hang_past_its_box_is_accepted_with_its_reason() {
    // The picture runs 10 units below its box, as a fold band hanging under a step might.
    let mut s = scene();
    let node = step(&mut s, (0.5, 0.5), (80.0, 30.0));
    let spec = spec()
        .pictures(node, solid_box(0.0, 10.0, 160.0, 30.0))
        .accept(
            Check::OffSolid,
            Select::texture(BLOCK),
            "the fold band hangs",
        );
    assert_eq!(off_solid(&s, &spec), []);
    let frame = s.frame(1.0, VIEWPORT);
    let lines = lint(&frame, &[], VIEWPORT, &spec, &settings(), &solid_lookup())
        .lines()
        .join("\n");
    assert!(lines.contains("off-solid"), "{lines}");
    assert!(lines.contains("bottom"), "{lines}");
    assert!(lines.contains("10.0 units"), "{lines}");
    assert!(lines.contains("accepted: the fold band hangs"), "{lines}");
}

#[test]
#[should_panic(expected = "isn't drawn")]
fn a_declared_picture_not_drawn_is_a_spec_error() {
    let mut s = scene();
    let node = step(&mut s, (0.5, 0.5), (80.0, 30.0));
    assert!(s.remove(node));
    off_solid(
        &s,
        &spec().pictures(node, solid_box(0.0, 10.0, 160.0, 40.0)),
    );
}

#[test]
fn other_checks_name_no_side() {
    let mut s = scene();
    table(&mut s, 50.0, 59.0);
    let frame = s.frame(1.0, VIEWPORT);
    let findings = lint(&frame, &[], VIEWPORT, &spec(), &settings(), &lookup());
    assert_eq!(findings.failing().next().unwrap().side, None);
}

#[test]
fn the_tolerance_is_a_setting_of_4_units_by_default() {
    assert_eq!(LintSettings::DEFAULT.solid, 4.0);
}
