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
fn instances_are_152_bytes() {
    assert_eq!(INSTANCE_BYTES, 152);
    assert_eq!(Instance::default().to_bytes().len(), 152);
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
    let world = batch_passes(&[&frame.world], frame.time, region, no_meshes, no_text);
    assert_eq!(pages(&world.draws), [(1, 0, 1)]);
    let both = batch_passes(
        &[&frame.world, &frame.screen],
        frame.time,
        region,
        no_meshes,
        no_text,
    );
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
    };
    let bytes = i.to_bytes();
    assert_eq!(bytes.len(), 152);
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
fn text_instances_are_136_bytes() {
    assert_eq!(TEXT_INSTANCE_BYTES, 136);
    assert_eq!(TextInstance::default().to_bytes().len(), 136);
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
    };
    assert_eq!(i.to_bytes().len(), 136);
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
