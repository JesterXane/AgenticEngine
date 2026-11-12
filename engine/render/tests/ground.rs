//! The projective ground (track G, M5 step 6 in `docs/design/g-controls-fpview.md`; `DECISIONS.md`,
//! 2026-11-12, "Track G, M5's ground and first-person GI": M5-Q7 B1, a textured floor in
//! perspective, one new draw kind inside the world pass).
//!
//! A ground is set on a world node ([`Scene::set_ground`]), so it draws in its layer and tree
//! order (or its sorted layer's key) with the rest of the scene. Its frame item carries the views
//! it is seen through, which a layer group's parallax and zoom factor adjust, and batching turns it
//! into one [`GroundInstance`] on a [`Source::Ground`] draw. The GPU finds each pixel's ray from the
//! eye (`View::ray`'s formulas) and where it meets the plane; [`hit`] and [`horizon_row`] are those
//! formulas on the CPU.
//!
//! Written before the code; not yet run.

use engine_core::math::{cos, sin, tan};
use engine_core::vec::Vec3;
use engine_render::batch::{GROUND_INSTANCE_BYTES, Source, batch};
use engine_render::color::Color;
use engine_render::first_person::Eye;
use engine_render::fog::{Fog, FogRange};
use engine_render::ground::{Ground, GroundDetail, GroundTextureId, hit, horizon_row};
use engine_render::groups::{LayerGroup, split};
use engine_render::light::LightRange;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::sort::LayerSort;
use engine_render::text::TextLayout;
use engine_render::transform::Transform;
use engine_testkit::render::describe;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);
const FLOOR: GroundTextureId = GroundTextureId(7);

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-6, "{what}: {a} against {b}");
}

fn close32(a: f32, b: f64, what: &str) {
    assert!(
        (a as f64 - b).abs() < 1e-4 * b.abs().max(1.0),
        "{what}: {a} against {b}"
    );
}

/// A ground 40 units across and 300 deep, from depth 10, tiled every 4 by 8 units.
fn floor() -> Ground {
    Ground::new(FLOOR, (-20.0, 20.0), (10.0, 310.0), (4.0, 8.0))
}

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

/// Every sprite texture is on page 0; no meshes or texts.
fn region(_: TextureId) -> Option<engine_render::batch::Region> {
    Some(engine_render::batch::Region {
        page: 0,
        origin: (0.0, 0.0),
        page_size: (64.0, 64.0),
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

/// The eye 16 units up (world y -16) at x 2 and depth 0, focal length 100, turned and pitched.
fn eye_view(yaw: f64, pitch: f64) -> View {
    View {
        eye: Some(Eye {
            yaw,
            pitch,
            ..Eye::new(0.0, 100.0)
        }),
        ..View::new((2.0, -16.0), 1.0)
    }
}

/// A scene with the ground on layer 0 under `view` (teleported, so both steps are the same).
fn grounded(view: View) -> (Scene, engine_render::scene::NodeId) {
    let mut scene = Scene::new();
    scene.teleport_view(view);
    let node = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    assert_eq!(scene.set_ground(node, Some(floor())), Ok(true));
    (scene, node)
}

#[test]
fn a_ground_needs_an_area_a_finite_plane_and_a_tile_above_0() {
    assert_eq!(floor().check(), Ok(()));
    assert_eq!(floor().y, 0.0, "the floor at height 0 by default");
    assert_eq!(floor().tint, Color::WHITE);
    let bad = [
        Ground {
            x: (5.0, 5.0),
            ..floor()
        },
        Ground {
            x: (5.0, -5.0),
            ..floor()
        },
        Ground {
            depth: (10.0, f64::INFINITY),
            ..floor()
        },
        Ground {
            depth: (f64::NAN, 10.0),
            ..floor()
        },
        Ground {
            y: f64::NAN,
            ..floor()
        },
        Ground {
            tile: (0.0, 8.0),
            ..floor()
        },
        Ground {
            tile: (4.0, -1.0),
            ..floor()
        },
        Ground {
            tile: (f64::INFINITY, 8.0),
            ..floor()
        },
        Ground {
            tint: Color {
                r: f32::NAN,
                ..Color::WHITE
            },
            ..floor()
        },
    ];
    for ground in bad {
        assert!(ground.check().is_err(), "{ground:?} is refused");
    }
}

#[test]
fn a_ground_is_set_on_a_world_node_and_refused_on_a_screen_node() {
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    assert_eq!(scene.set_ground(node, Some(floor())), Ok(true));
    // A bad ground is refused and leaves the ground as it was.
    let bad = Ground {
        tile: (0.0, 1.0),
        ..floor()
    };
    assert!(scene.set_ground(node, Some(bad)).is_err());
    let item = &scene.frame(1.0, VIEWPORT).world.items[0];
    assert_eq!(item.ground.as_ref().map(|g| g.ground), Some(floor()));
    // A screen node can't hold one: the screen pass has no eye.
    let ui = scene.add(Pass::Screen, None, 0, Visual::Group, Transform::IDENTITY);
    assert!(scene.set_ground(ui, Some(floor())).is_err());
    assert_eq!(scene.set_ground(ui, None), Ok(true), "clearing is fine");
    // Clearing it leaves a plain group, which draws nothing.
    assert_eq!(scene.set_ground(node, None), Ok(true));
    assert!(scene.frame(1.0, VIEWPORT).world.items.is_empty());
    // A stale node.
    scene.remove(node);
    assert_eq!(scene.set_ground(node, Some(floor())), Ok(false));
}

#[test]
fn a_ground_draws_in_its_layer_and_tree_order_with_the_scene() {
    let mut scene = Scene::new();
    scene.teleport_view(eye_view(0.0, 0.0));
    let at = Transform::IDENTITY;
    let before = scene.add(Pass::World, None, 1, sprite(1), at);
    let ground = scene.add(Pass::World, None, 1, Visual::Group, at);
    scene.set_ground(ground, Some(floor())).unwrap();
    let after = scene.add(Pass::World, None, 1, sprite(2), at);
    let behind = scene.add(Pass::World, None, 0, sprite(3), at);
    let front = scene.add(Pass::World, None, 2, sprite(4), at);
    let frame = scene.frame(1.0, VIEWPORT);
    let order: Vec<_> = frame.world.items.iter().map(|i| i.node).collect();
    assert_eq!(order, [behind, before, ground, after, front]);
    let item = &frame.world.items[2];
    assert_eq!(item.visual, Visual::Group, "it draws nothing else");
    // It is seen through the frame's view, and the views at both steps (for its motion).
    let draw = item.ground.as_ref().expect("the ground's draw");
    assert_eq!(draw.ground, floor());
    assert_eq!(draw.views, [frame.view, frame.views.0, frame.views.1]);
    // Every other item has none.
    assert!(
        frame
            .world
            .items
            .iter()
            .filter(|i| i.node != ground)
            .all(|i| i.ground.is_none())
    );
    // A hidden ground draws nothing.
    scene.set_visible(ground, false);
    assert!(
        scene
            .frame(1.0, VIEWPORT)
            .world
            .items
            .iter()
            .all(|i| i.node != ground)
    );
}

#[test]
fn a_ground_sorts_by_its_key_in_a_sorted_layer() {
    // A view-depth layer: the ground's Z puts it farthest, so it draws first.
    let mut scene = Scene::new();
    scene.teleport_view(eye_view(0.0, 0.0));
    scene
        .set_sorting(vec![LayerSort {
            layers: 0..=0,
            axis: (0.0, 0.0),
            view_depth: true,
        }])
        .unwrap();
    let at = Transform::IDENTITY;
    let near = scene.add(Pass::World, None, 0, sprite(1), at);
    scene.set_z(near, Some(20.0)).unwrap();
    let ground = scene.add(Pass::World, None, 0, Visual::Group, at);
    scene.set_ground(ground, Some(floor())).unwrap();
    scene.teleport_z(ground, Some(1.0e6)).unwrap();
    let order: Vec<_> = scene
        .frame(1.0, VIEWPORT)
        .world
        .items
        .iter()
        .map(|i| i.node)
        .collect();
    assert_eq!(order, [ground, near]);
}

#[test]
fn the_recording_backend_describes_a_ground() {
    let (scene, _) = grounded(eye_view(0.0, 0.0));
    assert_eq!(
        describe(&scene.frame(1.0, VIEWPORT)),
        [
            "world layer 0: ground texture 7 over x -20.00 to 20.00, depth 10.00 to 310.00 at y 0.00, tiles 4.00 by 8.00"
        ]
    );
}

#[test]
fn batching_a_ground_gives_one_ground_draw_through_the_eye() {
    let (yaw, pitch) = (0.3, -0.1);
    let (scene, _) = grounded(eye_view(yaw, pitch));
    let batches = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert_eq!(batches.draws.len(), 1);
    assert_eq!(
        batches.draws[0].source,
        Source::Ground {
            texture: FLOOR,
            detail: None
        }
    );
    assert_eq!(batches.draws[0].instances, 0..1);
    assert_eq!(batches.ground_instances.len(), 1);
    assert!(
        batches.instances.is_empty(),
        "nothing in the sprite instances"
    );
    assert_eq!((batches.stats.draws, batches.stats.instances), (1, 1));
    assert_eq!(batches.stats.skipped, 0);
    let g = &batches.ground_instances[0];
    close32(g.eye[0], 2.0, "the eye's x");
    close32(g.eye[1], -16.0, "the eye's y");
    close32(g.eye[2], 0.0, "the eye's depth");
    close32(g.eye[3], 100.0, "the focal length");
    close32(g.look[0], sin(yaw), "sin yaw");
    close32(g.look[1], cos(yaw), "cos yaw");
    close32(g.look[2], tan(pitch), "tan pitch");
    close32(g.look[3], 0.0, "the plane's y");
    assert_eq!(g.roll, [1.0, 0.0, 0.0, 0.0], "level, no fog");
    assert_eq!(g.area, [-20.0, 10.0, 20.0, 310.0]);
    assert_eq!(g.tile, [4.0, 8.0]);
    assert_eq!(g.detail, [0.0, 0.0], "no detail texture");
    assert_eq!(g.tint, [1.0; 4]);
    assert_eq!(
        (g.fog, g.fog_depth, g.light),
        ([0.0; 4], [0.0; 4], [0.0; 4])
    );
    // A still camera: both steps' eyes are the drawn one.
    assert_eq!(g.previous.eye, g.eye);
    assert_eq!(g.current.eye, g.eye);
    assert_eq!(g.previous.look[..3], g.look[..3]);
    assert_eq!((g.current.look[3], g.current.roll_sin), (1.0, 0.0));
    assert_eq!(g.to_bytes().len() as u64, GROUND_INSTANCE_BYTES);
    assert_eq!(
        GROUND_INSTANCE_BYTES, 224,
        "14 vec4 attributes, under WebGL2's 16"
    );
}

#[test]
fn grounds_on_one_texture_share_a_draw_and_anything_between_breaks_it() {
    let mut scene = Scene::new();
    scene.teleport_view(eye_view(0.0, 0.0));
    let at = Transform::IDENTITY;
    let add_ground = |scene: &mut Scene, texture| {
        let node = scene.add(Pass::World, None, 0, Visual::Group, at);
        let ground = Ground {
            texture: GroundTextureId(texture),
            ..floor()
        };
        scene.set_ground(node, Some(ground)).unwrap();
    };
    add_ground(&mut scene, 7);
    add_ground(&mut scene, 7);
    scene.add(Pass::World, None, 0, sprite(1), at);
    add_ground(&mut scene, 7);
    add_ground(&mut scene, 8);
    let batches = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    let draws: Vec<_> = batches
        .draws
        .iter()
        .map(|d| (d.source, d.instances.clone()))
        .collect();
    assert_eq!(
        draws,
        [
            (
                Source::Ground {
                    texture: GroundTextureId(7),
                    detail: None,
                },
                0..2
            ),
            (Source::Page(0), 0..1),
            (
                Source::Ground {
                    texture: GroundTextureId(7),
                    detail: None,
                },
                2..3
            ),
            (
                Source::Ground {
                    texture: GroundTextureId(8),
                    detail: None,
                },
                3..4
            ),
        ]
    );
    assert_eq!(batches.ground_instances.len(), 4);
}

#[test]
fn a_ground_under_a_flat_view_draws_nothing() {
    let (scene, _) = grounded(View::new((0.0, -16.0), 1.0));
    let batches = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert!(batches.draws.is_empty());
    assert!(batches.ground_instances.is_empty());
    assert_eq!(
        batches.stats.skipped, 0,
        "nothing is wrong with it: there is no horizon"
    );
}

#[test]
fn a_ground_under_m4_s_distance_draws_through_its_eye_form() {
    // Distance D and zoom z: the eye at depth -D with focal length z · D, looking straight ahead.
    let view = View {
        distance: Some(50.0),
        ..View::new((3.0, -10.0), 2.0)
    };
    let (scene, _) = grounded(view);
    let batches = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    let g = &batches.ground_instances[0];
    assert_eq!(g.eye, [3.0, -10.0, -50.0, 100.0]);
    assert_eq!(g.look[..3], [0.0, 1.0, 0.0]);
    // Depth fog by absolute depth there, as M4's items have it: a pixel's view depth plus the
    // eye's depth.
    assert_eq!(g.roll[2], -50.0);
}

#[test]
fn a_ground_s_fog_is_its_layer_s_at_its_plane_with_the_depth_ramp_per_pixel() {
    let (mut scene, node) = grounded(eye_view(0.0, 0.0));
    let ground = Ground { y: -4.0, ..floor() };
    scene.set_ground(node, Some(ground)).unwrap();
    let fog = Fog {
        heights: (-20.0, 0.0),
        amounts: (0.0, 0.5),
        desaturate: 0.25,
        depths: (40.0, 240.0),
        depth_amounts: (0.1, 0.9),
        ..Fog::flat(Color::linear(0.5, 0.6, 0.7, 1.0), 0.0)
    };
    scene.teleport_fog(vec![FogRange::new(0..=0, fog)]).unwrap();
    let batches = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    let g = &batches.ground_instances[0];
    assert_eq!(g.fog, [0.5, 0.6, 0.7, 0.25]);
    assert_eq!(g.fog_depth, [40.0, 240.0, 0.1, 0.9]);
    // The height ramp at the plane's own height: y -4 is 0.8 of the way from -20 to 0.
    close32(g.roll[3], fog.amount_at(-4.0), "the fog at the plane");
    close32(g.roll[3], 0.4, "the fog at the plane, by hand");
    close32(g.look[3], -4.0, "the plane's y");
    assert_eq!(g.roll[2], 0.0, "depth fog by view depth under an eye");
}

#[test]
fn a_ground_is_lit_by_its_layer_s_ambient_and_its_lit_amount() {
    let (mut scene, node) = grounded(eye_view(0.0, 0.0));
    scene
        .teleport_lighting(vec![LightRange::new(
            0..=0,
            Color::linear(0.2, 0.3, 0.4, 1.0),
        )])
        .unwrap();
    scene.set_lit(node, 0.5);
    let ground = Ground {
        tint: Color::linear(0.5, 0.25, 1.0, 1.0),
        ..floor()
    };
    scene.set_ground(node, Some(ground)).unwrap();
    let batches = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    let g = &batches.ground_instances[0];
    assert_eq!(g.light, [0.2, 0.3, 0.4, 0.5]);
    assert_eq!(g.tint, [0.5, 0.25, 1.0, 1.0]);
}

#[test]
fn a_turn_gives_the_ground_its_eyes_at_both_steps_and_object_only_motion_none() {
    let mut scene = Scene::new();
    scene.teleport_view(eye_view(0.0, 0.0));
    let node = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    scene.set_ground(node, Some(floor())).unwrap();
    scene.begin_step();
    let turned = View {
        center: (2.0, -16.0),
        ..eye_view(0.4, 0.1)
    };
    scene.set_view(turned);
    let g = batch(&scene.frame(0.5, VIEWPORT), region, no_meshes, no_text).ground_instances[0];
    close32(g.previous.look[0], 0.0, "the previous step looks ahead");
    close32(g.current.look[0], sin(0.4), "the current step is turned");
    close32(g.current.look[2], tan(0.1), "and pitched");
    close32(g.look[0], sin(0.2), "drawn half way");
    // With object-only motion the camera's turn gives the ground none: both steps' eyes are the
    // current one.
    scene.set_object_motion_only(true);
    let g = batch(&scene.frame(0.5, VIEWPORT), region, no_meshes, no_text).ground_instances[0];
    assert_eq!(
        (g.previous.eye, g.previous.look),
        (g.current.eye, g.current.look)
    );
}

#[test]
fn a_ground_in_a_layer_group_sees_the_eye_through_the_group_s_parallax_and_zoom() {
    let view = eye_view(0.2, 0.0);
    let (scene, _) = grounded(view);
    let group = LayerGroup {
        parallax: (0.5, 1.0),
        zoom: 2.0,
        ..LayerGroup::new(0..=0)
    };
    let frame = scene.frame(1.0, VIEWPORT);
    let split = split(&frame, std::slice::from_ref(&group), VIEWPORT);
    let item = &split[0].frame.world.items[0];
    let seen = item.ground.as_ref().unwrap().views[0];
    assert_eq!(seen.center, (1.0, -16.0), "the eye's x times the parallax");
    let eye = seen.eye.unwrap();
    assert_eq!((eye.focal, eye.yaw, eye.depth), (200.0, 0.2, 0.0));
    // As billboards are placed: the same centre and focal length (`first_person::place`).
    let batches =
        engine_render::batch::batch_passes(&[&split[0].frame.world], region, no_meshes, no_text);
    let g = &batches.ground_instances[0];
    assert_eq!((g.eye[0], g.eye[3]), (1.0, 200.0));
}

#[test]
fn a_ground_in_a_depth_group_behind_the_eye_still_draws() {
    // A flat depth group at the eye, and a billboard group behind it: their own items are
    // dropped, the ground isn't (it is its own geometry, not on the group's plane).
    let view = View {
        eye: Some(Eye {
            near: (2.0, 4.0),
            ..Eye::new(50.0, 100.0)
        }),
        ..View::new((0.0, -16.0), 1.0)
    };
    for billboard in [false, true] {
        let mut scene = Scene::new();
        scene.teleport_view(view);
        let ground = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
        scene.set_ground(ground, Some(floor())).unwrap();
        scene.add(Pass::World, None, 0, sprite(1), Transform::IDENTITY);
        let group = LayerGroup {
            depth: Some(40.0),
            billboard,
            ..LayerGroup::new(0..=0)
        };
        let frame = scene.frame(1.0, VIEWPORT);
        let split = split(&frame, std::slice::from_ref(&group), VIEWPORT);
        let nodes: Vec<_> = split
            .iter()
            .flat_map(|g| g.frame.world.items.iter().map(|i| i.node))
            .collect();
        assert_eq!(nodes, [ground], "billboard {billboard}");
        let item = &split[0].frame.world.items[0];
        assert_eq!(item.visual, Visual::Group, "not faded or moved");
        assert_eq!(item.ground.as_ref().unwrap().views[0].eye, view.eye);
    }
}

/// The views the horizon is checked at: level, pitched both ways, turned, and rolled.
fn views() -> Vec<View> {
    vec![
        eye_view(0.0, 0.0),
        eye_view(0.0, 0.2),
        eye_view(0.0, -0.3),
        eye_view(0.7, 0.1),
        View {
            rotation: 0.15,
            ..eye_view(-0.4, -0.2)
        },
    ]
}

#[test]
fn the_horizon_lands_at_the_row_the_eye_s_pitch_predicts() {
    let f = 100.0;
    for pitch in [0.0, 0.2, -0.3] {
        let view = eye_view(0.5, pitch);
        let row = horizon_row(&view, VIEWPORT.0 / 2.0, VIEWPORT).unwrap();
        // Level, the middle row; looking up moves it down by f · tan(pitch).
        close(row, VIEWPORT.1 / 2.0 + f * tan(pitch), "the horizon row");
        // Whatever the column, when level.
        let edge = horizon_row(&view, 0.0, VIEWPORT).unwrap();
        close(edge, row, "level across the screen");
        // Just below it the ray meets the floor, far away; just above it doesn't.
        let below = hit(&view, 0.0, (VIEWPORT.0 / 2.0, row + 0.01), VIEWPORT).unwrap();
        assert!(below.view_depth > 1.0e4, "pitch {pitch}: {below:?}");
        assert_eq!(
            hit(&view, 0.0, (VIEWPORT.0 / 2.0, row - 0.01), VIEWPORT),
            None
        );
    }
    // Rolled, the horizon tilts with the roll.
    let rolled = View {
        rotation: 0.15,
        ..eye_view(0.0, 0.1)
    };
    let left = horizon_row(&rolled, 0.0, VIEWPORT).unwrap();
    let right = horizon_row(&rolled, VIEWPORT.0, VIEWPORT).unwrap();
    close(
        (right - left) / VIEWPORT.0,
        -tan(0.15),
        "the horizon's slope",
    );
    // A flat view has none.
    assert_eq!(
        horizon_row(&View::new((0.0, 0.0), 1.0), 0.0, VIEWPORT),
        None
    );
}

#[test]
fn a_pixel_s_hit_on_the_ground_projects_back_to_the_pixel() {
    for view in views() {
        for screen in [(100.0, 90.0), (10.0, 99.0), (190.0, 80.0), (60.0, 70.0)] {
            let Some(h) = hit(&view, 0.0, screen, VIEWPORT) else {
                continue;
            };
            let point = Vec3::new(h.x, 0.0, h.depth);
            let (back, ahead) = view.project(point, VIEWPORT).expect("in front of the eye");
            close(back.0, screen.0, "x");
            close(back.1, screen.1, "y");
            close(ahead, h.view_depth, "its view depth");
        }
    }
    // Straight down the middle, level, the floor 16 below the eye at focal length 100: the row
    // 10 below the middle meets it 160 ahead.
    let level = eye_view(0.0, 0.0);
    let h = hit(&level, 0.0, (100.0, 60.0), VIEWPORT).unwrap();
    close(h.view_depth, 160.0, "view depth");
    close(h.x, 2.0, "x");
    close(h.depth, 160.0, "depth");
    // A plane above the eye (a ceiling) is met by rays going up.
    let ceiling = hit(&level, -30.0, (100.0, 40.0), VIEWPORT).unwrap();
    close(
        ceiling.view_depth,
        140.0,
        "the ceiling 14 above, 10 rows up",
    );
    assert_eq!(hit(&level, -30.0, (100.0, 60.0), VIEWPORT), None);
}

/// The floor with a detail texture repeating every 0.5 by 2 units.
fn detailed() -> Ground {
    Ground {
        detail: Some(GroundDetail {
            texture: GroundTextureId(9),
            tile: (0.5, 2.0),
        }),
        ..floor()
    }
}

#[test]
fn a_detail_texture_needs_a_tile_above_0() {
    assert_eq!(floor().detail, None, "none by default");
    assert_eq!(detailed().check(), Ok(()));
    for tile in [
        (0.0, 1.0),
        (1.0, -2.0),
        (f64::NAN, 1.0),
        (1.0, f64::INFINITY),
    ] {
        let ground = Ground {
            detail: Some(GroundDetail {
                texture: GroundTextureId(9),
                tile,
            }),
            ..floor()
        };
        assert!(ground.check().is_err(), "{tile:?} is refused");
    }
}

#[test]
fn a_detail_texture_rides_on_the_ground_s_draw_and_instance() {
    let (mut scene, node) = grounded(eye_view(0.0, 0.0));
    scene.set_ground(node, Some(detailed())).unwrap();
    let batches = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    assert_eq!(
        batches.draws[0].source,
        Source::Ground {
            texture: FLOOR,
            detail: Some(GroundTextureId(9)),
        }
    );
    // How many detail repeats one of the ground's own: 4 / 0.5 across and 8 / 2 in depth, from the
    // same far-left corner.
    let g = &batches.ground_instances[0];
    assert_eq!(g.detail, [8.0, 4.0]);
    assert_eq!(g.tile, [4.0, 8.0]);
    // The recording backend names it.
    assert_eq!(
        describe(&scene.frame(1.0, VIEWPORT)),
        [
            "world layer 0: ground texture 7 over x -20.00 to 20.00, depth 10.00 to 310.00 at y 0.00, tiles 4.00 by 8.00, detail texture 9 tiles 0.50 by 2.00"
        ]
    );
}

#[test]
fn grounds_with_different_detail_textures_draw_apart() {
    let mut scene = Scene::new();
    scene.teleport_view(eye_view(0.0, 0.0));
    for ground in [floor(), detailed(), detailed(), floor()] {
        let node = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
        scene.set_ground(node, Some(ground)).unwrap();
    }
    let batches = batch(&scene.frame(1.0, VIEWPORT), region, no_meshes, no_text);
    let runs: Vec<_> = batches.draws.iter().map(|d| d.instances.clone()).collect();
    assert_eq!(runs, [0..1, 1..3, 3..4]);
}
