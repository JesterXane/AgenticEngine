//! Depth on the GPU (M4 steps 1, 5 and 6 in `docs/design/g-depth-animation.md`): a perspective
//! diorama of depth groups, billboard Z inside a group, and depth fog, on the pinned software
//! rasterizers (WARP and lavapipe) with exact-hash goldens, each checked first against the
//! positions and colours the geometry predicts.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::fog::{Fog, FogRange};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, gpu};

const SIZE: (u32, u32) = (96, 64);
const VIEWPORT: (f64, f64) = (96.0, 64.0);
const BACKGROUND: [u8; 4] = [30, 30, 40, 255];
const SQUARE: TextureId = TextureId(1);

/// Recorded on Nov 12, 2026 (WARP and lavapipe agree): flat squares at computed places, checked by
/// position before the hash; the demo-checklist review is for M4's demo scene.
const DIORAMA_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x9d9d1320421a9a37),
    (Rasterizer::Lavapipe, 0x9d9d1320421a9a37),
];
/// Recorded on Nov 12, 2026 (WARP and lavapipe agree).
const BILLBOARD_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xb1baa6dd0ec825bc),
    (Rasterizer::Lavapipe, 0xb1baa6dd0ec825bc),
];
/// Recorded on Nov 12, 2026 (WARP and lavapipe agree).
const DEPTH_FOG_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x83db98dd68a98f5a),
    (Rasterizer::Lavapipe, 0x83db98dd68a98f5a),
];

const RED: [u8; 4] = [200, 40, 40, 255];
const GREEN: [u8; 4] = [40, 200, 60, 255];
const BLUE: [u8; 4] = [60, 90, 220, 255];
const BROWN: [u8; 4] = [150, 100, 50, 255];

/// A white 8-texel square, `size` units big, tinted `color`, centred on the node.
fn square(size: f64, color: [u8; 4]) -> Visual {
    let [r, g, b, a] = color;
    Visual::Sprite(Sprite {
        texture: SQUARE,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
        size: (size, size),
        anchor: (0.5, 0.5),
        tint: Color::srgb8(r, g, b, a),
    })
}

fn renderer(gpu: &Gpu, groups: Vec<LayerGroup>) -> Renderer {
    let mut renderer = Renderer::with_samples(gpu, 1).unwrap();
    renderer.set_hdr(gpu, false).unwrap();
    let mut art = AtlasBuilder::default();
    art.add(SQUARE, Image::new((8, 8), vec![255; 8 * 8 * 4]).unwrap());
    renderer.load_atlas(gpu, &art).unwrap();
    renderer.set_groups(groups).unwrap();
    renderer
}

/// A scene viewing (48, 32) at zoom 1 from `distance` in front of the playfield, untoned.
fn scene(distance: f64) -> Scene {
    let mut scene = Scene::new();
    let finish = Finish {
        tone_map: false,
        dither: false,
        ..Finish::DEFAULT
    };
    scene.teleport_finish(finish).unwrap();
    scene.teleport_view(View {
        distance: Some(distance),
        ..View::new((48.0, 32.0), 1.0)
    });
    scene
}

fn render(gpu: &Gpu, renderer: &mut Renderer, scene: &Scene) -> Vec<u8> {
    let [r, g, b, a] = BACKGROUND;
    let target = Target::new(gpu, SIZE);
    let frame = scene.frame(1.0, VIEWPORT);
    renderer.render(gpu, &frame, VIEWPORT, &target, Color::srgb8(r, g, b, a));
    block_on(read_rgba(gpu, &target)).unwrap()
}

fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= 2)
}

fn expect(rgba: &[u8], wanted: &[((u32, u32), [u8; 4], &str)]) -> Result<(), String> {
    for &((x, y), color, what) in wanted {
        let got = pixel(rgba, x, y);
        if !near(got, color) {
            return Err(format!("{what}: ({x}, {y}) is {got:?}, not {color:?}"));
        }
    }
    Ok(())
}

fn deep(layer: i32, depth: f64) -> LayerGroup {
    LayerGroup {
        depth: Some(depth),
        ..LayerGroup::new(layer..=layer)
    }
}

/// From 100 in front: a far group at depth 300 (s 0.25), a middle one at 100 (0.5), the playfield
/// and a near group at -20 (1.25). Each square is 16 world units at an offset from the view's
/// center, so it lands at 48 + s · offset, s · 16 pixels big.
#[test]
fn a_perspective_diorama_puts_each_group_where_its_depth_says() {
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let groups = vec![deep(-3, 300.0), deep(-2, 100.0), deep(1, -20.0)];
        let mut renderer = renderer(&gpu, groups);
        let mut scene = scene(100.0);
        let world = Pass::World;
        scene.add(
            world,
            None,
            -3,
            square(16.0, BLUE),
            Transform::at(8.0, 32.0),
        ); // offset -40
        scene.add(
            world,
            None,
            -2,
            square(16.0, GREEN),
            Transform::at(88.0, 32.0),
        ); // +40
        scene.add(world, None, 0, square(16.0, RED), Transform::at(48.0, 32.0));
        scene.add(
            world,
            None,
            1,
            square(16.0, BROWN),
            Transform::at(48.0, 48.0),
        ); // y +16
        let rgba = render(&gpu, &mut renderer, &scene);
        let wanted = [
            ((2, 2), BACKGROUND, "the background"),
            ((38, 32), BLUE, "the far square at 48 - 10, 4 pixels big"),
            // Left of it: on its right the playfield square (40 to 56) begins.
            ((34, 32), BACKGROUND, "beside the far square, on its left"),
            (
                (68, 32),
                GREEN,
                "the middle square at 48 + 20, 8 pixels big",
            ),
            ((73, 32), BACKGROUND, "beside the middle square"),
            ((48, 30), RED, "the playfield square"),
            ((48, 52), BROWN, "the near square at 32 + 20, 20 pixels big"),
            (
                (48, 43),
                BROWN,
                "the near square's top edge, over the playfield",
            ),
        ];
        expect(&rgba, &wanted).unwrap_or_else(|e| panic!("{rasterizer:?}: {e}"));
        assert_pixels("depth-diorama", rasterizer, SIZE, &rgba, &DIORAMA_GOLDENS);
    }
}

/// A billboard playfield group seen from 100: squares 8 units big at Z 0, 100 and -50 draw at
/// scales 1, 0.5 and 2 about the view's center.
#[test]
fn billboard_z_scales_and_shifts_nodes_inside_one_group() {
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let playfield = LayerGroup {
            billboard: true,
            ..deep(0, 0.0)
        };
        let mut renderer = renderer(&gpu, vec![playfield]);
        let mut scene = scene(100.0);
        let world = Pass::World;
        scene.add(world, None, 0, square(8.0, RED), Transform::at(18.0, 32.0));
        let far = scene.add(
            world,
            None,
            0,
            square(8.0, GREEN),
            Transform::at(78.0, 32.0),
        );
        scene.teleport_z(far, Some(100.0)).unwrap();
        let near = scene.add(world, None, 0, square(8.0, BLUE), Transform::at(48.0, 20.0));
        scene.teleport_z(near, Some(-50.0)).unwrap();
        let rgba = render(&gpu, &mut renderer, &scene);
        let wanted = [
            ((2, 40), BACKGROUND, "the background"),
            ((18, 32), RED, "Z 0: where it stands, 8 pixels"),
            (
                (63, 32),
                GREEN,
                "Z 100: halfway to the center, at x 63, 4 pixels",
            ),
            ((66, 32), BACKGROUND, "beside the far square"),
            (
                (78, 32),
                BACKGROUND,
                "where the far square would be without Z",
            ),
            (
                (48, 8),
                BLUE,
                "Z -50: twice as far from the center, at y 8, 16 pixels",
            ),
            ((41, 1), BLUE, "the near square's corner"),
        ];
        expect(&rgba, &wanted).unwrap_or_else(|e| panic!("{rasterizer:?}: {e}"));
        assert_pixels("billboard-z", rasterizer, SIZE, &rgba, &BILLBOARD_GOLDENS);
    }
}

/// White depth fog from none at depth 0 to all at 200, and no height fog: red squares at Z 0, 100
/// and 200 go from red to white.
#[test]
fn depth_fog_fogs_each_instance_by_its_depth() {
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu, Vec::new());
        let mut scene = scene(100.0);
        let fog = Fog {
            color: Color::WHITE,
            depths: (0.0, 200.0),
            depth_amounts: (0.0, 1.0),
            ..Fog::NONE
        };
        scene.teleport_fog(vec![FogRange::new(0..=0, fog)]).unwrap();
        let world = Pass::World;
        for (k, z) in [0.0, 100.0, 200.0].into_iter().enumerate() {
            let x = 18.0 + 30.0 * k as f64;
            let node = scene.add(world, None, 0, square(16.0, RED), Transform::at(x, 32.0));
            scene.teleport_z(node, Some(z)).unwrap();
        }
        let rgba = render(&gpu, &mut renderer, &scene);
        expect(
            &rgba,
            &[
                ((2, 2), BACKGROUND, "the background"),
                ((18, 32), RED, "depth 0: unfogged"),
                ((78, 32), [255, 255, 255, 255], "depth 200: all fog"),
            ],
        )
        .unwrap_or_else(|e| panic!("{rasterizer:?}: {e}"));
        // Depth 100: half fog, mixed in linear light, so every channel strictly between.
        let half = pixel(&rgba, 48, 32);
        assert!(
            (0..3).all(|c| half[c] > RED[c] && half[c] < 255),
            "{rasterizer:?}: depth 100 is {half:?}, not between red and white"
        );
        assert_pixels("depth-fog", rasterizer, SIZE, &rgba, &DEPTH_FOG_GOLDENS);
    }
}

/// Recorded on Nov 12, 2026 (M4 step 7).
const DEPTH_BLUR_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xa02a7ae07a59b02c),
    (Rasterizer::Lavapipe, 0x2a0aafaecfc359aa),
];

/// M4 step 7: group blur from depth. The camera 100 in front, focused on the playfield (aperture 8):
/// a far group at depth 100 (s 0.5) blurs by 8 · 100 / 200 = 4 pixels, while the playfield stays
/// sharp. The far square (32 units, so 16 pixels, at offset -48: 16 to 32) spills past its edges;
/// the playfield square (16 pixels at offset +24: 64 to 80) keeps a hard edge.
#[test]
fn a_far_group_blurs_by_its_depth_while_the_focus_stays_sharp() {
    use engine_render::groups::DepthBlur;
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu, vec![deep(-1, 100.0)]);
        let mut scene = scene(100.0);
        scene
            .teleport_depth_blur(Some(DepthBlur {
                focus: 0.0,
                aperture: 8.0,
                max: 8.0,
            }))
            .unwrap();
        let world = Pass::World;
        scene.add(
            world,
            None,
            -1,
            square(32.0, BLUE),
            Transform::at(0.0, 32.0),
        );
        scene.add(world, None, 0, square(16.0, RED), Transform::at(72.0, 32.0));
        let rgba = render(&gpu, &mut renderer, &scene);
        let wanted = [
            ((72, 32), RED, "the playfield square's middle"),
            ((64, 32), RED, "its left edge, sharp"),
            ((62, 32), BACKGROUND, "just left of it, untouched"),
            ((24, 32), BLUE, "the far square's middle"),
        ];
        expect(&rgba, &wanted).unwrap_or_else(|e| panic!("{rasterizer:?}: {e}"));
        // Blurred: two pixels past the far square's edge picks up blue, and its own edge pixel
        // is a mix.
        let outside = pixel(&rgba, 14, 32);
        assert!(
            !near(outside, BACKGROUND) && outside[2] > BACKGROUND[2],
            "{rasterizer:?}: {outside:?}"
        );
        let edge = pixel(&rgba, 16, 32);
        assert!(
            !near(edge, BLUE) && !near(edge, BACKGROUND),
            "{rasterizer:?}: {edge:?}"
        );
        assert_pixels("depth-blur", rasterizer, SIZE, &rgba, &DEPTH_BLUR_GOLDENS);
    }
}

/// Recorded on Nov 12, 2026 (M4 step 8): (samples, rasterizer, hash).
const DEPTH_PASS_GOLDENS: [(u32, Rasterizer, u64); 4] = [
    (1, Rasterizer::Warp, 0x2d446d330e6d58b5),
    (1, Rasterizer::Lavapipe, 0x2d446d330e6d58b5),
    (4, Rasterizer::Warp, 0x2d446d330e6d58b5),
    (4, Rasterizer::Lavapipe, 0x2d446d330e6d58b5),
];

/// M4 step 8: a pot resting on a counter top. Layer 0 sorts along (0, −1). The counter top (green,
/// 64 by 16, rows 28 to 44) is keyed at its base, row 44, so painter's sort draws it over the pot
/// (red, 8 pixels centred at (40, 40), keyed at row 40) and hides it. Marked lying in a depth-pass
/// group, the counter writes each row's own depth, and the pot shows over the counter's far rows
/// while its bottom stays behind the near ones. At 1 sample (alpha test) and 4 (alpha to coverage).
#[test]
fn a_pot_on_a_lying_counter_shows_with_the_depth_pass() {
    use engine_render::scene::Opaque;
    use engine_render::sort::LayerSort;
    for samples in [1, 4] {
        for rasterizer in engine_testkit::pixels::native_rasterizers() {
            let gpu = gpu(rasterizer).unwrap();
            let draw = |depth_pass: bool| {
                let group = LayerGroup {
                    depth_pass,
                    ..LayerGroup::new(0..=0)
                };
                let mut renderer = renderer(&gpu, vec![group]);
                if samples == 4 {
                    renderer = Renderer::with_samples(&gpu, 4).unwrap();
                    renderer.set_hdr(&gpu, false).unwrap();
                    let mut art = AtlasBuilder::default();
                    art.add(SQUARE, Image::new((8, 8), vec![255; 8 * 8 * 4]).unwrap());
                    renderer.load_atlas(&gpu, &art).unwrap();
                    let group = LayerGroup {
                        depth_pass,
                        ..LayerGroup::new(0..=0)
                    };
                    renderer.set_groups(vec![group]).unwrap();
                }
                let mut scene = scene(100.0);
                scene
                    .set_sorting(vec![LayerSort {
                        layers: 0..=0,
                        axis: (0.0, -1.0),
                        view_depth: false,
                    }])
                    .unwrap();
                let [r, g, b, a] = GREEN;
                let counter = Visual::Sprite(Sprite {
                    texture: SQUARE,
                    source: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 8.0,
                        height: 8.0,
                    },
                    size: (64.0, 16.0),
                    anchor: (0.0, 1.0),
                    tint: Color::srgb8(r, g, b, a),
                });
                let top = scene.add(Pass::World, None, 0, counter, Transform::at(16.0, 44.0));
                scene.set_opaque(top, Some(Opaque::Lying { raised: 0.0 }));
                scene.add(
                    Pass::World,
                    None,
                    0,
                    square(8.0, RED),
                    Transform::at(40.0, 40.0),
                );
                render(&gpu, &mut renderer, &scene)
            };
            let painter = draw(false);
            assert!(
                near(pixel(&painter, 40, 38), GREEN),
                "{rasterizer:?} {samples}: painter's sort hides the pot"
            );
            let rgba = draw(true);
            let wanted = [
                ((40, 38), RED, "the pot over the counter's far rows"),
                (
                    (40, 43),
                    GREEN,
                    "the counter's near rows over the pot's bottom",
                ),
                ((20, 30), GREEN, "the counter"),
                ((2, 2), BACKGROUND, "the background"),
            ];
            expect(&rgba, &wanted).unwrap_or_else(|e| panic!("{rasterizer:?} {samples}: {e}"));
            let goldens: Vec<(Rasterizer, u64)> = DEPTH_PASS_GOLDENS
                .iter()
                .filter(|g| g.0 == samples)
                .map(|g| (g.1, g.2))
                .collect();
            assert_pixels(
                &format!("depth-pass-{samples}"),
                rasterizer,
                SIZE,
                &rgba,
                &goldens,
            );
        }
    }
}
