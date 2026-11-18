//! Batching on the CPU: instances in draw order, one instanced draw per run of sprites on the
//! same atlas page or of the same mesh at the same zoom bucket, and the quad, UV and tint of
//! each instance.

use engine_render::batch::{
    Batches, Draw, INSTANCE_BYTES, Instance, Region, Source, Stats, TEXT_INSTANCE_BYTES,
    TextInstance, batch, batch_passes,
};
use engine_render::color::Color;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::text::{Font, FontId, Outline, Shadow, TextLayout, TextSpec, layout};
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
        normal: false,
        height: false,
        nearest: false,
    })
}

fn no_meshes(_: MeshId) -> bool {
    false
}

fn no_text(_: TextId, _: f64) -> Option<(&'static TextLayout, u32)> {
    None
}

fn pages(draws: &[Draw]) -> Vec<(u32, u32, u32)> {
    draws
        .iter()
        .map(|d| match d.source {
            Source::Page(page) => (page, d.instances.start, d.instances.end),
            _ => panic!("not a sprite draw: {d:?}"),
        })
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
fn instances_are_184_bytes() {
    // 168 until track O step 5 added the light response (`DECISIONS.md`, 2026-11-18).
    assert_eq!(INSTANCE_BYTES, 184);
    assert_eq!(Instance::default().to_bytes().len(), 184);
}

#[test]
fn consecutive_items_on_one_page_share_a_draw() {
    let scene = screen_scene(&[0, 1, 2, 3]);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert_eq!(pages(&b.draws), [(0, 0, 4)]);
    assert_eq!(
        b.stats,
        Stats {
            draws: 1,
            mesh_draws: 0,
            instances: 4,
            skipped: 0
        }
    );
}

#[test]
fn a_page_change_breaks_the_batch_and_order_is_kept() {
    let scene = screen_scene(&[0, 1, 10, 11, 2, 20]);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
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
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert_eq!(pages(&b.draws), [(1, 0, 1), (0, 1, 3)]);
}

#[test]
fn a_batch_continues_from_the_world_pass_into_the_screen_pass() {
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(2), Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert_eq!(pages(&b.draws), [(0, 0, 2)]);
}

#[test]
fn passes_can_be_batched_on_their_own() {
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(12), Transform::IDENTITY);
    let frame = scene.frame(1.0, VIEWPORT);
    let world = batch_passes(&[&frame.world], region, no_meshes, no_text);
    assert_eq!(pages(&world.draws), [(1, 0, 1)]);
    let both = batch_passes(&[&frame.world, &frame.screen], region, no_meshes, no_text);
    assert_eq!(both, batch(&frame, region, no_meshes, no_text));
}

#[test]
fn appended_batches_keep_their_draws_apart_and_shift_their_instances() {
    let draw = |source, instances| Draw { source, instances };
    let mut all = Batches {
        instances: vec![Instance::default(); 3],
        text_instances: vec![TextInstance::default(); 2],
        draws: vec![draw(Source::Page(0), 0..3), draw(Source::Font(0), 0..2)],
        stats: Stats {
            draws: 2,
            mesh_draws: 0,
            instances: 5,
            skipped: 1,
        },
        ..Batches::default()
    };
    let mesh = Source::Mesh {
        mesh: MeshId(4),
        bucket: 0,
    };
    let more = Batches {
        instances: vec![Instance::default(); 3],
        text_instances: vec![TextInstance::default(); 1],
        draws: vec![
            draw(Source::Page(0), 0..2),
            draw(Source::Font(0), 0..1),
            draw(mesh, 2..3),
        ],
        stats: Stats {
            draws: 3,
            mesh_draws: 1,
            instances: 4,
            skipped: 2,
        },
        ..Batches::default()
    };
    assert_eq!(all.append(more), 2..5);
    assert_eq!(
        all.draws[2..],
        [
            draw(Source::Page(0), 3..5),
            draw(Source::Font(0), 2..3),
            draw(mesh, 5..6),
        ],
        "not merged into the earlier page draw; offsets per instance kind"
    );
    assert_eq!((all.instances.len(), all.text_instances.len()), (6, 3));
    assert_eq!(
        all.stats,
        Stats {
            draws: 5,
            mesh_draws: 1,
            instances: 9,
            skipped: 3,
        }
    );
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
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert_eq!(
        pages(&b.draws),
        [(0, 0, 2)],
        "skipped items do not break it"
    );
    assert_eq!(
        b.stats,
        Stats {
            draws: 1,
            mesh_draws: 0,
            instances: 2,
            skipped: 2
        }
    );
}

#[test]
fn an_empty_frame_has_no_draws() {
    let b = batch(
        &Scene::default().frame(1.0, VIEWPORT),
        region,
        no_meshes,
        no_text,
    );
    assert!(b.draws.is_empty() && b.instances.is_empty());
    assert_eq!(b.stats, Stats::default());
}

#[test]
fn the_instance_maps_the_unit_quad_through_anchor_size_node_and_view() {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((100.0, 50.0), 2.0));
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
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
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
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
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
        fog: [15.0, 16.0, 17.0, 18.0],
        fog_ramp: [19.0, 20.0, 21.0, 22.0],
        light: [23.0, 24.0, 25.0, 26.0],
        sway: [27.0, 28.0, 29.0, 30.0],
        motion: [31.0, 32.0, 33.0, 34.0, 35.0, 36.0],
        gloss: [37.0, 38.0],
        flash: [39.0, 40.0, 41.0, 42.0],
        response: [43.0, 44.0, 45.0, 46.0],
    };
    let bytes = i.to_bytes();
    assert_eq!(bytes.len(), 184);
    for (k, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(f32::from_le_bytes(*chunk), (k + 1) as f32);
    }
}

// Meshes.

fn mesh(id: u32) -> Visual {
    Visual::Mesh {
        mesh: MeshId(id),
        tint: Color::linear(1.0, 1.0, 1.0, 0.5),
    }
}

/// Meshes 0 to 9 are registered.
fn meshes(id: MeshId) -> bool {
    id.0 < 10
}

fn sources(draws: &[Draw]) -> Vec<(Source, u32, u32)> {
    draws
        .iter()
        .map(|d| (d.source, d.instances.start, d.instances.end))
        .collect()
}

fn at(x: f64, scale: f64) -> Transform {
    Transform {
        translation: (x, 0.0),
        rotation: 0.0,
        scale: (scale, scale),
    }
}

#[test]
fn consecutive_items_of_one_mesh_at_one_bucket_share_a_draw() {
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, mesh(1), at(0.0, 1.0));
    scene.add(Pass::Screen, None, 0, mesh(1), at(5.0, 1.0));
    scene.add(Pass::Screen, None, 0, mesh(2), at(9.0, 1.0));
    scene.add(Pass::Screen, None, 0, mesh(2), at(9.0, 3.0));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, meshes, no_text);
    let m = |id, bucket| Source::Mesh {
        mesh: MeshId(id),
        bucket,
    };
    assert_eq!(
        sources(&b.draws),
        [(m(1, 0), 0, 2), (m(2, 0), 2, 3), (m(2, 2), 3, 4)]
    );
    assert_eq!(
        b.stats,
        Stats {
            draws: 3,
            mesh_draws: 3,
            instances: 4,
            skipped: 0
        }
    );
}

#[test]
fn sprites_and_meshes_alternate_in_draw_order() {
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, sprite(0), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, mesh(1), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, sprite(1), Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, meshes, no_text);
    let kinds: Vec<bool> = b
        .draws
        .iter()
        .map(|d| matches!(d.source, Source::Page(_)))
        .collect();
    assert_eq!(kinds, [true, false, true]);
    assert_eq!(b.stats.mesh_draws, 1);
}

#[test]
fn a_mesh_instance_is_its_node_through_the_view_with_its_tint() {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((100.0, 50.0), 2.0));
    scene.add(Pass::World, None, 0, mesh(3), at(110.0, 1.5));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, meshes, no_text);
    let i = b.instances[0];
    // Zoom 2 times scale 1.5. The node is (10, -50) from the view's center, so zoom 2 puts
    // it at (100 + 20, 50 - 100).
    assert_eq!(i.affine, [3.0, 0.0, 0.0, 3.0, 120.0, -50.0]);
    assert_eq!(i.tint, [0.5, 0.5, 0.5, 0.5]);
    assert_eq!(i.uv, [0.0; 4]);
    // A drawn scale of 3 rounds up to the bucket for 4.
    assert_eq!(
        b.draws[0].source,
        Source::Mesh {
            mesh: MeshId(3),
            bucket: 2
        }
    );
}

#[test]
fn the_bucket_follows_the_larger_axis_scale() {
    let mut scene = Scene::default();
    scene.add(
        Pass::Screen,
        None,
        0,
        mesh(1),
        Transform {
            translation: (0.0, 0.0),
            rotation: 0.7,
            scale: (0.5, -6.0),
        },
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, meshes, no_text);
    assert_eq!(
        b.draws[0].source,
        Source::Mesh {
            mesh: MeshId(1),
            bucket: 3
        }
    );
}

#[test]
fn unknown_and_zero_scale_meshes_draw_nothing() {
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, mesh(42), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, mesh(1), at(0.0, 0.0));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, meshes, no_text);
    assert!(b.draws.is_empty());
    assert_eq!(b.stats.skipped, 1, "only the unknown id counts");
}

// Text.

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");

fn text_layout(string: &str, spec: impl FnOnce(&mut TextSpec)) -> TextLayout {
    let font = Font::parse(METRICS).unwrap();
    let mut s = TextSpec::new(FontId(0), string, 24.0);
    spec(&mut s);
    layout(&font, &s).unwrap()
}

fn text(id: u32) -> Visual {
    Visual::Text {
        text: TextId(id),
        tint: Color::linear(1.0, 1.0, 1.0, 0.5),
    }
}

#[test]
fn text_instances_are_152_bytes() {
    assert_eq!(TEXT_INSTANCE_BYTES, 152);
    assert_eq!(TextInstance::default().to_bytes().len(), 152);
}

#[test]
fn each_drawn_glyph_is_one_instance_on_its_fonts_page() {
    let plain = text_layout("I I", |_| {});
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, text(1), Transform::at(10.0, 20.0));
    let lookup = |id: TextId, _| (id == TextId(1)).then_some((&plain, 7));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, lookup);
    assert_eq!(b.text_instances.len(), 2, "the space draws nothing");
    assert!(b.instances.is_empty());
    assert_eq!(sources(&b.draws), [(Source::Font(7), 0, 2)]);
    assert_eq!(b.stats.instances, 2);
    let i = b.text_instances[0];
    let g = plain.glyphs[0];
    // The glyph's rectangle, moved to the node.
    assert_eq!(
        i.affine,
        [
            g.rect[2],
            0.0,
            0.0,
            g.rect[3],
            10.0 + g.rect[0],
            20.0 + g.rect[1]
        ]
    );
    assert_eq!(i.uv, g.uv);
    // White at half alpha, times the tint's half alpha; no outline.
    assert_eq!(i.color, [0.5, 0.5, 0.5, 0.5]);
    assert_eq!(i.outline, [0.0; 4]);
    // Range 8; at scale 1 a unit is 2 texels, so a texel is half a screen pixel.
    assert_eq!(i.params, [8.0, 0.5, 0.0, 0.0]);
}

#[test]
fn shadows_draw_before_the_fills_and_carry_the_outline_width() {
    let styled = text_layout("II", |s| {
        s.outline = Some(Outline {
            width: 1.0,
            color: Color::BLACK,
        });
        s.shadow = Some(Shadow {
            offset: (2.0, 3.0),
            blur: 0.5,
            color: Color::linear(0.0, 0.0, 1.0, 1.0),
        });
    });
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, text(1), Transform::IDENTITY);
    let lookup = |_, _| Some((&styled, 0));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, lookup);
    assert_eq!(b.text_instances.len(), 4);
    assert_eq!(sources(&b.draws), [(Source::Font(0), 0, 4)]);
    let [shadow, _, fill, _] = [0, 1, 2, 3].map(|k| b.text_instances[k]);
    // The shadow: no fill, the shadow color where the outline would be, moved and blurred.
    assert_eq!(shadow.color, [0.0; 4]);
    assert_eq!(shadow.outline, [0.0, 0.0, 0.5, 0.5]);
    assert_eq!(shadow.affine[4] - fill.affine[4], 2.0);
    assert_eq!(shadow.affine[5] - fill.affine[5], 3.0);
    assert_eq!(shadow.params, [8.0, 0.5, 2.0, 1.0]);
    assert_eq!(fill.outline, [0.0, 0.0, 0.0, 0.5]);
    assert_eq!(fill.params, [8.0, 0.5, 2.0, 0.0]);
}

#[test]
fn the_screen_scale_of_a_texel_follows_the_view_and_node() {
    let plain = text_layout("I", |_| {});
    let mut scene = Scene::default();
    scene.teleport_view(View::new((0.0, 0.0), 2.0));
    let mut node = Transform::IDENTITY;
    node.scale = (3.0, 3.0);
    scene.add(Pass::World, None, 0, text(1), node);
    let seen = std::cell::Cell::new(0.0);
    let b = batch(
        &scene.frame(1.0, VIEWPORT),
        region,
        no_meshes,
        |_, scale| {
            seen.set(scale);
            Some((&plain, 0))
        },
    );
    // Six screen pixels per unit over two texels per unit.
    assert_eq!(b.text_instances[0].params[1], 3.0);
    assert_eq!(
        seen.get(),
        6.0,
        "the lookup gets the drawn scale (runtime text buckets)"
    );
}

#[test]
fn text_breaks_sprite_batches_and_unknown_text_is_skipped() {
    let plain = text_layout("I", |_| {});
    let mut scene = Scene::default();
    scene.add(Pass::Screen, None, 0, sprite(0), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, text(1), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, text(2), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, sprite(1), Transform::IDENTITY);
    let lookup = |id: TextId, _| (id == TextId(1)).then_some((&plain, 0));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, lookup);
    assert_eq!(
        sources(&b.draws),
        [
            (Source::Page(0), 0, 1),
            (Source::Font(0), 0, 1),
            (Source::Page(0), 1, 2)
        ]
    );
    assert_eq!(b.stats.skipped, 1);
    assert_eq!(b.stats.instances, 3);
}

#[test]
fn text_instance_bytes_are_the_fields_in_order() {
    let i = TextInstance {
        affine: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        uv: [7.0, 8.0, 9.0, 10.0],
        color: [11.0, 12.0, 13.0, 14.0],
        outline: [15.0, 16.0, 17.0, 18.0],
        params: [19.0, 20.0, 21.0, 22.0],
        fog: [23.0, 24.0, 25.0, 26.0],
        fog_ramp: [27.0, 28.0, 29.0, 30.0],
        light: [31.0, 32.0, 33.0, 34.0],
        flash: [35.0, 36.0, 37.0, 38.0],
    };
    assert_eq!(i.to_bytes().len(), 152);
    for (k, chunk) in i.to_bytes().as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(f32::from_le_bytes(*chunk), (k + 1) as f32);
    }
}

#[test]
fn world_text_carries_its_layers_fog_and_screen_text_none() {
    use engine_render::fog::{Fog, FogRange};
    let laid_out = text_layout("Hi", |_| {});
    let lookup = |_: TextId, _: f64| Some((&laid_out, 0));
    let mut scene = Scene::default();
    scene.teleport_view(View::new((100.0, 50.0), 1.0));
    let fog = Fog {
        color: Color::linear(0.1, 0.2, 0.3, 1.0),
        heights: (10.0, 20.0),
        amounts: (0.25, 0.5),
        desaturate: 0.75,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    scene.teleport_fog(vec![FogRange::new(0..=0, fog)]).unwrap();
    scene.add(Pass::World, None, 0, text(1), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, text(1), Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, lookup);
    let glyphs = laid_out.glyphs.len();
    assert_eq!(b.text_instances.len(), 2 * glyphs);
    for (k, i) in b.text_instances.iter().enumerate() {
        let (fog, ramp) = if k < glyphs {
            ([0.1, 0.2, 0.3, 0.75], [10.0, 20.0, 0.25, 0.5])
        } else {
            ([0.0; 4], [0.0; 4])
        };
        assert_eq!((i.fog, i.fog_ramp), (fog, ramp), "glyph instance {k}");
    }
}

#[test]
fn a_nodes_gloss_reaches_its_instance() {
    // `DECISIONS.md`, "Specular glints": strength and sharpness after the motion; none is 0, 0.
    use engine_render::light::Gloss;
    let mut scene = Scene::new();
    let glossy = scene.add(Pass::World, None, 0, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, None, 1, sprite(1), Transform::at(10.0, 0.0));
    let gloss = Gloss {
        strength: 0.8,
        sharpness: 24.0,
    };
    scene.set_gloss(glossy, Some(gloss)).unwrap();
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert_eq!(b.instances.len(), 2);
    assert_eq!(b.instances[0].gloss, [0.8, 24.0]);
    assert_eq!(b.instances[1].gloss, [0.0, 0.0]);
    let bytes = b.instances[0].to_bytes();
    assert_eq!(f32::from_le_bytes(bytes[144..148].try_into().unwrap()), 0.8);
}

// Pixel art snaps to whole art pixels (`DECISIONS.md`, "3b-C step 2").

#[test]
fn pixel_art_snaps_to_one_world_grid_while_the_camera_moves_by_device_pixels() {
    use engine_render::batch::{Snap, snap_to_art_pixels};
    use engine_render::transform::Affine;
    let at = |camera: f64| Snap {
        view: Affine {
            m: [1.0, 0.0, 0.0, 1.0, camera, 0.0],
        },
        device_scale: 1.0,
    };
    // A 4x4-texel sprite drawn 24 across: art pixels of 6.
    let sprite = |x: f64, y: f64| [24.0, 0.0, 0.0, 24.0, x, y];
    // The grid's origin rounds to a whole device pixel (10.3 to 10); the corner to whole art
    // pixels from it.
    assert_eq!(
        snap_to_art_pixels(sprite(37.9, 5.2), (4.0, 4.0), at(10.3)),
        [24.0, 0.0, 0.0, 24.0, 40.0, 6.0]
    );
    // A second sprite lands on the same grid: whole art pixels apart.
    let other = snap_to_art_pixels(sprite(52.0, 5.2), (4.0, 4.0), at(10.3));
    assert_eq!(other[4] - 40.0, 12.0);
    // The camera moving half a pixel moves the art by a device pixel, not by an art pixel.
    let moved = snap_to_art_pixels(sprite(38.4, 5.2), (4.0, 4.0), at(10.8));
    assert_eq!(moved[4], 41.0);
    // Unknown device scale: the grid's origin isn't rounded.
    let unknown = Snap {
        device_scale: 0.0,
        ..at(10.3)
    };
    assert!((snap_to_art_pixels(sprite(37.9, 5.2), (4.0, 4.0), unknown)[4] - 40.3).abs() < 1e-9);
    // A rotated sprite, or one with no texels, keeps its place.
    let turned = [0.0, 24.0, -24.0, 0.0, 37.9, 5.2];
    assert_eq!(snap_to_art_pixels(turned, (4.0, 4.0), at(10.3)), turned);
    assert_eq!(
        snap_to_art_pixels(sprite(37.9, 5.2), (0.0, 4.0), at(10.3)),
        sprite(37.9, 5.2)
    );
}

#[test]
fn only_sprites_from_nearest_atlases_snap() {
    use engine_render::batch::batch_passes_at;
    let mut scene = Scene::new();
    scene.teleport_view(View::new((0.3, 0.0), 1.0));
    scene.add(Pass::World, None, 0, sprite(1), Transform::at(5.4, 7.0));
    let frame = scene.frame(1.0, VIEWPORT);
    let x = |nearest: bool| {
        let region = |id: TextureId| region(id).map(|r| Region { nearest, ..r });
        let b = batch_passes_at(&[&frame.world], 1.0, region, no_meshes, no_text);
        b.instances[0].affine[4]
    };
    // World x 5.4 lands at 100 - 0.3 + 5.4 = 105.1 in the viewport.
    assert!((x(false) - 105.1).abs() < 1e-4, "{}", x(false));
    // Nearest: the world origin (99.7) rounds to 100, and 5.4 art pixels to 5.
    assert_eq!(x(true), 105.0);
}

#[test]
fn an_emitter_on_the_real_clock_draws_at_the_real_time() {
    // `DECISIONS.md`, "3c step 1b": batching reads each item's own time.
    use engine_render::particles::Emitter;
    use engine_render::scene::Clock;
    let mut scene = Scene::new();
    scene.teleport_time(0.5);
    scene.teleport_real_time(3.0);
    let emitter = Visual::Particles(Emitter::new(1, 10.0, 1.0));
    scene.add(Pass::World, None, 0, emitter, Transform::IDENTITY);
    let real = scene.add(Pass::World, None, 1, emitter, Transform::IDENTITY);
    scene.set_clock(real, Some(Clock::Real));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    let times: Vec<f32> = b.particle_instances.iter().map(|p| p.extra[1]).collect();
    assert_eq!(
        times,
        vec![0.5, 3.0],
        "by layer: the scaled one, then the real one"
    );
}

#[test]
fn a_node_s_flash_reaches_its_sprite_and_mesh_instances() {
    // `DECISIONS.md`, "3c step 2, flash": the colour (straight) and the amount, inherited.
    use engine_render::scene::Flash;
    let mut scene = Scene::new();
    let root = scene.add(Pass::World, None, 0, sprite(1), Transform::IDENTITY);
    let child = scene.add(Pass::World, Some(root), 0, mesh(1), Transform::IDENTITY);
    let flash = Flash {
        color: Color::linear(1.0, 0.5, 0.25, 1.0),
        amount: 0.75,
    };
    assert_eq!(scene.set_flash(root, Some(flash)), Ok(true));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert_eq!(b.instances.len(), 2);
    for i in &b.instances {
        assert_eq!(i.flash, [1.0, 0.5, 0.25, 0.75], "the child inherits it");
    }
    scene.set_flash(child, Some(Flash::white(0.0))).unwrap();
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert_eq!(b.instances[1].flash, [1.0, 1.0, 1.0, 0.0], "its own wins");
    scene.set_flash(root, None).unwrap();
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert_eq!(b.instances[0].flash, [0.0; 4], "none without");
    assert!(scene.set_flash(root, Some(Flash::white(1.5))).is_err());
}

#[test]
fn a_flashed_text_s_glyphs_carry_the_flash() {
    use engine_render::scene::Flash;
    let plain = text_layout("II", |_| {});
    let mut scene = Scene::default();
    let node = scene.add(Pass::Screen, None, 0, text(1), Transform::IDENTITY);
    scene.set_flash(node, Some(Flash::white(0.5))).unwrap();
    let lookup = |id: TextId, _| (id == TextId(1)).then_some((&plain, 7));
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, lookup);
    assert_eq!(b.text_instances.len(), 2);
    for glyph in &b.text_instances {
        assert_eq!(glyph.flash, [1.0, 1.0, 1.0, 0.5]);
    }
}

// Particle rows (`DECISIONS.md`, "3c step 3, sub-emitters"): settings move into the data texture,
// with each burst's ancestors and plan.

#[test]
fn particle_instances_are_88_bytes_and_rows_hold_each_emitter_s_settings() {
    use engine_render::batch::{
        EMITTER_TEXELS, PARTICLE_INSTANCE_BYTES, PARTICLE_ROW_TEXELS, ParticleInstance,
        emitter_texels, particle_row,
    };
    use engine_render::particles::{Burst, Emitter, MAX_DEPTH, Spawn, Trigger, plan};
    assert_eq!(PARTICLE_INSTANCE_BYTES, 88);
    let mut bytes = Vec::new();
    ParticleInstance::default().write(&mut bytes);
    assert_eq!(bytes.len(), 88);
    assert_eq!(PARTICLE_ROW_TEXELS, EMITTER_TEXELS * (1 + MAX_DEPTH));
    let mut e = Emitter::new(0xdead_beef, 20.0, 1.5);
    e.spawn = Spawn::Box { size: (6.0, 8.0) };
    e.velocity = (3.0, -4.0);
    e.gi = 2.0;
    let levels = plan(&[e]).unwrap();
    let t = emitter_texels(&e, &levels[0]);
    let f = |w: u32| f32::from_bits(w);
    assert_eq!(f(t[0][0]), 20.0);
    assert_eq!(f(t[0][1]), 1.5);
    assert_eq!(f(t[0][3]), e.slots() as f32);
    assert_eq!((f(t[1][0]), f(t[1][1])), (3.0, -4.0));
    assert_eq!(t[6].map(f), [2.0, 6.0, 8.0, 2.0]);
    assert_eq!(t[7], [0xdead_beef, 1, 0, 0], "the seed, 1 copy, no burst");
    assert_eq!(t[8], [0; 4]);
    // A death burst of 3 under it: its level's slots and copies, and its burst.
    let child = Emitter {
        burst: Some(Burst {
            trigger: Trigger::Death,
            count: 3,
            inherit_velocity: 0.5,
            inherit_color: true,
        }),
        ..Emitter::new(7, 1.0, 0.5)
    };
    let chain = [child, e];
    let levels = plan(&chain).unwrap();
    let row = particle_row(&chain, &levels);
    let c = emitter_texels(&child, &levels[0]);
    assert_eq!(row[..EMITTER_TEXELS], c);
    assert_eq!(f(c[0][3]), levels[0].slots as f32);
    assert_eq!(c[7], [7, levels[0].copies, 2, 3]);
    assert_eq!(c[8], [0.5f32.to_bits(), 1, 0, 0]);
    assert_eq!(row[EMITTER_TEXELS..2 * EMITTER_TEXELS], t);
    assert!(row[2 * EMITTER_TEXELS..].iter().all(|x| *x == [0; 4]));
}

#[test]
fn a_trailed_group_batches_its_points_into_a_particle_row() {
    // `DECISIONS.md`, "3c step 5, ribbons, trails and smears".
    use engine_render::batch::TRAIL_POINT_TEXEL;
    use engine_render::trail::Trail;
    let mut scene = Scene::new();
    let n = scene.add(Pass::World, None, 3, Visual::Group, Transform::IDENTITY);
    let trail = Trail {
        width: (4.0, 2.0),
        fade: 0.5,
        ..Trail::new(1.0, Color::WHITE)
    };
    scene.set_trail(n, Some(trail)).unwrap();
    for step in 1..=3 {
        scene.begin_step();
        scene.set_time(step as f64 * 0.1);
        scene.set_transform(n, Transform::at(step as f64 * 10.0, 0.0));
    }
    let frame = scene.frame(1.0, VIEWPORT);
    let points = frame.world.items[0].trail.clone().unwrap().points;
    assert_eq!(points.len(), 4);
    let b = batch(&frame, region, no_meshes, no_text);
    assert_eq!(
        b.particle_instances.len(),
        1,
        "the trail, and nothing for the group"
    );
    assert_eq!(b.particle_slots, [3], "a quad between each two points");
    assert_eq!(b.particle_instances[0].ids[1], 1);
    let row = &b.particle_rows[0];
    let f = |w: u32| f32::from_bits(w);
    assert_eq!((row[10][2], row[10][3]), (3, 4), "stored points, 4 of them");
    assert_eq!(row[11].map(f)[1..], [4.0, 2.0, 0.5]);
    for (k, p) in points.iter().enumerate() {
        let t = row[TRAIL_POINT_TEXEL + k].map(f);
        assert_eq!(t, [p.position.0, p.position.1, p.f, p.u].map(|v| v as f32));
    }
}

#[test]
fn a_ribbon_goes_in_the_row_and_a_trail_draws_a_quad_a_segment() {
    // `DECISIONS.md`, "3c step 5, ribbons, trails and smears".
    use engine_render::batch::emitter_texels;
    use engine_render::particles::{Emitter, Ribbon, RibbonKind, RibbonTexture, plan};
    let f = |w: u32| f32::from_bits(w);
    let ribbon = Ribbon {
        kind: RibbonKind::Trail {
            seconds: 0.5,
            points: 6,
        },
        width: (4.0, 1.0),
        fade: 0.25,
        texture: RibbonTexture::Tile { length: 3.0 },
    };
    let trail = Emitter {
        ribbon: Some(ribbon),
        ..Emitter::new(1, 2.0, 1.0)
    };
    let levels = plan(&[trail]).unwrap();
    let t = emitter_texels(&trail, &levels[0]);
    assert_eq!((t[10][2], t[10][3]), (1, 6), "a trail of 6 points");
    assert_eq!(t[11].map(f), [0.5, 4.0, 1.0, 0.25]);
    assert_eq!(t[12].map(f), [3.0, 0.0, 0.0, 0.0]);
    let rope = Emitter {
        ribbon: Some(Ribbon {
            kind: RibbonKind::Rope,
            texture: RibbonTexture::Stretch,
            ..ribbon
        }),
        ..trail
    };
    let t = emitter_texels(&rope, &plan(&[rope]).unwrap()[0]);
    assert_eq!((t[10][2], f(t[12][0])), (2, 0.0), "a stretched rope");
    // Batched, the trail draws 5 quads for each of its 2 slots.
    let mut scene = Scene::new();
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Particles(trail),
        Transform::IDENTITY,
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert_eq!(b.particle_slots, [10]);
    assert_eq!(b.particle_instances[0].ids[1], 2, "its slots");
}

#[test]
fn a_plane_and_a_hit_burst_go_in_the_row() {
    // `DECISIONS.md`, "3c step 4, collision and splats".
    use engine_render::batch::{EMITTER_TEXELS, emitter_texels};
    use engine_render::particles::{Burst, Collide, Emitter, Response, Trigger, plan};
    assert_eq!(EMITTER_TEXELS, 13);
    let f = |w: u32| f32::from_bits(w);
    let plain = Emitter::new(1, 2.0, 1.0);
    let t = emitter_texels(&plain, &plan(&[plain]).unwrap()[0]);
    assert_eq!(t[8..], [[0; 4]; 5], "no plane, no ribbon");
    let bouncer = Emitter {
        collide: Some(Collide {
            point: (3.0, 4.0),
            normal: (0.0, -2.0),
            response: Response::Bounce {
                restitution: 0.5,
                friction: 0.25,
            },
            splat: 0.1,
        }),
        ..plain
    };
    let t = emitter_texels(&bouncer, &plan(&[bouncer]).unwrap()[0]);
    assert_eq!((t[8][2], f(t[8][3])), (2, 0.1));
    assert_eq!(
        t[9].map(f),
        [3.0, 4.0, 0.0, -1.0],
        "the normal made unit length"
    );
    assert_eq!(t[10].map(f), [0.5, 0.25, 0.0, 0.0]);
    let stop = Emitter {
        collide: Some(Collide::floor(5.0)),
        ..plain
    };
    let t = emitter_texels(&stop, &plan(&[stop]).unwrap()[0]);
    assert_eq!(t[8][2], 1);
    let splash = Emitter {
        burst: Some(Burst {
            trigger: Trigger::Hit,
            count: 2,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ..plain
    };
    let chain = [splash, stop];
    let levels = plan(&chain).unwrap();
    assert_eq!(
        emitter_texels(&splash, &levels[0])[7][2],
        3,
        "a hit trigger"
    );
}

#[test]
fn particle_rows_stay_beside_their_instances_when_batches_append() {
    use engine_render::batch::emitter_texels;
    use engine_render::particles::{Emitter, plan};
    let one = |seed: u32| {
        let mut scene = Scene::new();
        let e = Emitter::new(seed, 10.0, 1.0);
        scene.add(
            Pass::World,
            None,
            0,
            Visual::Particles(e),
            Transform::IDENTITY,
        );
        batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text)
    };
    let mut b = one(1);
    b.append(one(2));
    assert_eq!(b.particle_instances.len(), 2);
    assert_eq!(b.particle_rows.len(), 2);
    for (row, seed) in b.particle_rows.iter().zip([1, 2]) {
        let e = Emitter::new(seed, 10.0, 1.0);
        assert_eq!(
            row[..engine_render::batch::EMITTER_TEXELS],
            emitter_texels(&e, &plan(&[e]).unwrap()[0])
        );
    }
}

#[test]
fn a_burst_node_batches_with_its_ancestors_in_its_parent_s_space() {
    use engine_render::particles::{Burst, Emitter, Trigger, plan};
    let shell = Emitter {
        velocity: (10.0, 0.0),
        ..Emitter::new(11, 2.0, 1.0)
    };
    let spark = Emitter {
        burst: Some(Burst {
            trigger: Trigger::Death,
            count: 4,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ..Emitter::new(22, 1.0, 0.5)
    };
    let mut scene = Scene::new();
    let parent = scene.add(
        Pass::World,
        None,
        0,
        Visual::Particles(shell),
        Transform::at(5.0, 6.0),
    );
    // Its own offset is ignored: it draws in its parent's space.
    let child = scene.add(
        Pass::World,
        Some(parent),
        0,
        Visual::Particles(spark),
        Transform::at(100.0, 0.0),
    );
    let frame = scene.frame(1.0, VIEWPORT);
    let item = frame.world.items.iter().find(|i| i.node == child).unwrap();
    assert_eq!(item.ancestors, vec![shell]);
    let parent_item = frame.world.items.iter().find(|i| i.node == parent).unwrap();
    assert_eq!(item.transform, parent_item.transform);
    assert!(parent_item.ancestors.is_empty());
    let b = batch(&frame, region, no_meshes, no_text);
    let levels = plan(&[spark, shell]).unwrap();
    assert_eq!(b.particle_slots, vec![shell.slots(), levels[0].slots]);
    assert_eq!(b.particle_instances[1].ids[1], levels[0].slots);
    // A burst with no emitter above it draws nothing, counted as skipped.
    let mut lone = Scene::new();
    lone.add(
        Pass::World,
        None,
        0,
        Visual::Particles(spark),
        Transform::IDENTITY,
    );
    let b = batch(&lone.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert!(b.particle_instances.is_empty());
    assert_eq!(b.stats.skipped, 1);
}
