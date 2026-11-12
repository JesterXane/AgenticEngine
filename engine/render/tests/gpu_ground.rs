//! The projective ground on the GPU (track G, M5 step 6 in `docs/design/g-controls-fpview.md`;
//! `DECISIONS.md`, 2026-11-12, "Track G, M5's ground and first-person GI": M5-Q7 B1), on the
//! pinned software rasterizers (WARP and lavapipe). Each render is checked against the geometry
//! first: the horizon at the row the eye's pitch predicts (`ground::horizon_row`), and each tile's
//! colour where `ground::hit` puts it.
//!
//! The per-pose goldens are not recorded: by the owner's answer (`DECISIONS.md`, 2026-11-12,
//! "Track G, M5 steps 1 to 5 and 8 as built") per-pose goldens are recorded with the prototype's
//! hunt scene, after the demo checklist and its review. Their hashes here are placeholders, so the
//! pose test fails on its goldens until then; its property checks run first.
//!
//! Written before the code; not yet run.

#![cfg(not(target_arch = "wasm32"))]

#[path = "common/ground.rs"]
mod scenes;

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::ground::{Ground, GroundDetail, GroundTextureId};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, gpu};
use scenes::{BACKGROUND, SIZE, VIEWPORT};

// GOLDEN: record with the hunt scene, after the demo checklist and its review (`DECISIONS.md`,
// 2026-11-12, "Track G, M5 steps 1 to 5 and 8 as built"), one per pose.
const POSE_GOLDENS: [[(Rasterizer, u64); 2]; 4] =
    [[(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)]; 4];

const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [200, 40, 40, 255];

fn renderer(gpu: &Gpu) -> Renderer {
    let mut renderer = Renderer::with_samples(gpu, 1).unwrap();
    renderer.set_hdr(gpu, false).unwrap();
    renderer
}

fn draw(gpu: &Gpu, renderer: &mut Renderer, scene: &Scene) -> Vec<u8> {
    let target = Target::new(gpu, SIZE);
    renderer.render(
        gpu,
        &scene.frame(1.0, VIEWPORT),
        VIEWPORT,
        &target,
        scenes::background(),
    );
    block_on(read_rgba(gpu, &target)).unwrap()
}

/// A white floor reaching far enough that it meets the horizon, under three pitches.
fn horizon_views() -> [View; 3] {
    [
        scenes::eye_view(0.0, 0.0, 0.0, 0.0),
        scenes::eye_view(0.0, 0.0, 0.3, 0.15),
        scenes::eye_view(0.0, 0.0, -0.5, -0.2),
    ]
}

fn white_floor() -> Ground {
    scenes::floor(1.0e5, 1.0e5, 4.0)
}

#[test]
fn ground_textures_are_added_once_and_removed() {
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu);
        let floor = scenes::FLOOR;
        let before = renderer.gpu_memory().atlases;
        renderer
            .add_ground_texture(&gpu, floor, &scenes::quadrants())
            .unwrap();
        // A 64-texel square with every mip level down to 1 texel: about 4/3 of its 16 KiB.
        let added = renderer.gpu_memory().atlases - before;
        assert!(
            added > 64 * 64 * 4 && added < 64 * 64 * 4 * 3 / 2,
            "{added} bytes"
        );
        assert!(
            renderer
                .add_ground_texture(&gpu, floor, &scenes::quadrants())
                .is_err(),
            "the id is taken"
        );
        assert!(renderer.remove_ground_texture(floor));
        assert!(!renderer.remove_ground_texture(floor), "already gone");
        assert_eq!(renderer.gpu_memory().atlases, before);
        // An unknown texture draws nothing, without failing the frame.
        let scene = scenes::scene(horizon_views()[0], white_floor());
        let rgba = draw(&gpu, &mut renderer, &scene);
        assert!(
            rgba.chunks(4).all(|p| p == BACKGROUND),
            "{rasterizer:?}: nothing drawn"
        );
    }
}

#[test]
fn the_ground_s_horizon_lands_on_the_row_the_pitch_predicts() {
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu);
        renderer
            .add_ground_texture(&gpu, scenes::FLOOR, &scenes::solid(WHITE))
            .unwrap();
        for view in horizon_views() {
            let rgba = draw(&gpu, &mut renderer, &scenes::scene(view, white_floor()));
            scenes::check_horizon(&rgba, &view, WHITE, 0)
                .unwrap_or_else(|e| panic!("{rasterizer:?}, {view:?}: {e}"));
        }
        // Rolled, the horizon tilts with the view.
        let rolled = View {
            rotation: 0.1,
            ..horizon_views()[1]
        };
        let rgba = draw(&gpu, &mut renderer, &scenes::scene(rolled, white_floor()));
        scenes::check_horizon(&rgba, &rolled, WHITE, 0)
            .unwrap_or_else(|e| panic!("{rasterizer:?}, rolled: {e}"));
        // In a blurred layer group, whose pass sees past the viewport by its guard band, the
        // horizon stays put (the view's middle is the grown viewport's).
        renderer
            .set_groups(vec![LayerGroup {
                blur: 2.0,
                ..LayerGroup::new(0..=0)
            }])
            .unwrap();
        let view = horizon_views()[1];
        let rgba = draw(&gpu, &mut renderer, &scenes::scene(view, white_floor()));
        scenes::check_horizon(&rgba, &view, WHITE, 4)
            .unwrap_or_else(|e| panic!("{rasterizer:?}, blurred group: {e}"));
    }
}

#[test]
fn the_ground_s_near_edge_is_where_projection_puts_it() {
    // Level, a floor from depth 40: its near edge is f · 16 / 40 below the middle.
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu);
        renderer
            .add_ground_texture(&gpu, scenes::FLOOR, &scenes::solid(WHITE))
            .unwrap();
        let view = horizon_views()[0];
        let ground = Ground {
            depth: (40.0, 1.0e5),
            ..white_floor()
        };
        let rgba = draw(&gpu, &mut renderer, &scenes::scene(view, ground));
        let edge = VIEWPORT.1 / 2.0 + scenes::focal() * 16.0 / 40.0;
        let (inside, outside) = (edge.floor() as u32 - 2, edge.ceil() as u32 + 1);
        assert!(
            scenes::near(scenes::pixel(&rgba, 64, inside), WHITE, 3),
            "{rasterizer:?}: row {inside}, above the near edge at {edge:.2}"
        );
        assert_eq!(
            scenes::pixel(&rgba, 64, outside),
            BACKGROUND,
            "{rasterizer:?}: row {outside}, below it"
        );
    }
}

#[test]
fn the_ground_draws_in_draw_order_with_the_scene() {
    // A red square on a later layer draws over the floor; one on an earlier layer is covered.
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu);
        renderer
            .add_ground_texture(&gpu, scenes::FLOOR, &scenes::solid(WHITE))
            .unwrap();
        let mut art = AtlasBuilder::default();
        let square = TextureId(1);
        art.add(square, Image::new((8, 8), RED.repeat(64)).unwrap());
        renderer.load_atlas(&gpu, &art).unwrap();
        let view = horizon_views()[0];
        let mut scene = scenes::scene(view, white_floor());
        // The ground is on layer 0: one square on layer 1 (over it), one on layer -1 (under it),
        // both where the floor is, in the flat world the camera's own map shows.
        let sprite = Visual::Sprite(Sprite {
            texture: square,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 8.0,
                height: 8.0,
            },
            size: (10.0, 10.0),
            anchor: (0.5, 0.5),
            tint: Color::WHITE,
        });
        let map = view.matrix(VIEWPORT);
        let place = |screen: (f64, f64)| {
            // The world point the camera's map draws at `screen`: the map is a scale and shift.
            let m = map.m;
            ((screen.0 - m[4]) / m[0], (screen.1 - m[5]) / m[3])
        };
        let (over, under) = ((32.0, 80.0), (96.0, 80.0));
        let at = place(over);
        scene.add(Pass::World, None, 1, sprite, Transform::at(at.0, at.1));
        let at = place(under);
        scene.add(Pass::World, None, -1, sprite, Transform::at(at.0, at.1));
        let rgba = draw(&gpu, &mut renderer, &scene);
        assert!(
            scenes::near(scenes::pixel(&rgba, 32, 80), RED, 3),
            "{rasterizer:?}: the square over the floor"
        );
        assert!(
            scenes::near(scenes::pixel(&rgba, 96, 80), WHITE, 3),
            "{rasterizer:?}: the floor over the square"
        );
    }
}

#[test]
fn the_ground_at_the_named_poses() {
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu);
        renderer
            .add_ground_texture(&gpu, scenes::FLOOR, &scenes::quadrants())
            .unwrap();
        let ground = scenes::floor(400.0, 2000.0, scenes::TILE);
        for (i, (name, view)) in scenes::poses().into_iter().enumerate() {
            let rgba = draw(&gpu, &mut renderer, &scenes::scene(view, ground));
            scenes::check_quadrants(&rgba, &view, &ground, 40)
                .unwrap_or_else(|e| panic!("{rasterizer:?}, {name}: {e}"));
            assert_pixels(
                &format!("ground-{name}"),
                rasterizer,
                SIZE,
                &rgba,
                &POSE_GOLDENS[i],
            );
        }
    }
}

#[test]
fn a_ground_on_a_texture_that_isn_t_added_draws_nothing() {
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu);
        renderer
            .add_ground_texture(&gpu, GroundTextureId(2), &scenes::solid(WHITE))
            .unwrap();
        let rgba = draw(
            &gpu,
            &mut renderer,
            &scenes::scene(horizon_views()[0], white_floor()),
        );
        assert!(rgba.chunks(4).all(|p| p == BACKGROUND), "{rasterizer:?}");
    }
}

#[test]
fn a_detail_texture_multiplies_the_ground_s_own_twice_over() {
    // A mid-grey ground (about 0.5 in linear light) times twice the quadrant detail shows the
    // quadrants' own colours, where the detail tile puts them.
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = renderer(&gpu);
        renderer
            .add_ground_texture(&gpu, scenes::FLOOR, &scenes::solid(scenes::MID_GREY))
            .unwrap();
        let detail = GroundTextureId(2);
        renderer
            .add_ground_texture(&gpu, detail, &scenes::quadrants())
            .unwrap();
        let ground = Ground {
            detail: Some(GroundDetail {
                texture: detail,
                tile: (scenes::TILE, scenes::TILE),
            }),
            ..scenes::floor(400.0, 2000.0, 100.0)
        };
        for (name, view) in scenes::poses() {
            let rgba = draw(&gpu, &mut renderer, &scenes::scene(view, ground));
            scenes::check_quadrants(&rgba, &view, &ground, 40)
                .unwrap_or_else(|e| panic!("{rasterizer:?}, {name}: {e}"));
        }
        // Without its detail texture added, the ground draws without detail: its own mid grey.
        assert!(renderer.remove_ground_texture(detail));
        let view = scenes::poses()[0].1;
        let rgba = draw(&gpu, &mut renderer, &scenes::scene(view, ground));
        assert!(
            scenes::near(scenes::pixel(&rgba, 64, 90), scenes::MID_GREY, 3),
            "{rasterizer:?}: {:?}",
            scenes::pixel(&rgba, 64, 90)
        );
    }
}
