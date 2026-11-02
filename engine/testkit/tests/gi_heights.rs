//! The height-field GI reference for top-down and isometric scenes (`DECISIONS.md`, "3b-GI M1
//! step 2c"; `docs/design/2d-gi.md`, 6.2): columns from the floor up to their height, lamps as
//! spheres, rays in 3D, direct light only.

use engine_testkit::gi_heights::{HeightScene, Lamp, fluence_at, visibility};
use engine_testkit::gi_scenes::{self as scenes, Shape};
use std::f64::consts::{PI, TAU};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn lamp(center: [f64; 3], radius: f64) -> Lamp {
    Lamp {
        center,
        radius,
        radiance: [1.0, 0.5, 0.25],
    }
}

#[test]
fn a_lamp_lights_a_point_by_the_solid_angle_it_subtends() {
    // Nothing between: the fluence is the radiance times 2π(1 − √(1 − (r/D)²)), within 1%.
    let mut scene = HeightScene::new((96, 96));
    let center = [48.0, 48.0, 16.0];
    scene.lamps.push(lamp(center, 4.0));
    for (dx, dy, dz) in [(16.0, 0.0, 0.0), (0.0, -24.0, 8.0), (20.0, 20.0, -16.0)] {
        let p = [center[0] + dx, center[1] + dy, center[2] + dz];
        let d2: f64 = dx * dx + dy * dy + dz * dz;
        let omega = TAU * (1.0 - (1.0 - 16.0 / d2).sqrt());
        let got = fluence_at(&scene, p, 512, 256);
        for (c, want) in [1.0, 0.5, 0.25].iter().enumerate() {
            let want = want * omega;
            assert!(
                (got[c] / want - 1.0).abs() <= 0.01,
                "({dx}, {dy}, {dz}): {} against {want}",
                got[c]
            );
        }
        assert_eq!(visibility(&scene, p, 0, 256), 1.0);
    }
}

#[test]
fn the_sky_fills_every_direction() {
    let mut scene = HeightScene::new((16, 16));
    assert_eq!(fluence_at(&scene, [8.5, 8.5, 0.0], 64, 32), [0.0; 3]);
    scene.sky = [0.5, 0.25, 0.0];
    let got = fluence_at(&scene, [8.5, 8.5, 0.0], 64, 64);
    for (g, s) in got.iter().zip([0.5, 0.25, 0.0]) {
        assert!(
            (g - s * 4.0 * PI).abs() <= 1e-3 * s * 4.0 * PI + 1e-12,
            "{got:?}"
        );
    }
}

/// A wall 4 texels thick, 40 long, `height` tall, its far face `far` texels right of a lamp of
/// radius 2 at height 16.
fn walled(height: f64, far: f64) -> HeightScene {
    let mut scene = HeightScene::new((160, 96));
    scene.lamps.push(lamp([40.0, 48.0, 16.0], 2.0));
    let wall = Shape::Rect {
        center: (40.0 + far - 2.0, 48.0),
        size: (4.0, 40.0),
        angle: 0.0,
    };
    scene.column(&wall, height);
    scene
}

#[test]
fn walls_cast_the_shadow_their_height_gives() {
    // A floor point x texels past the far face sees a lamp point of height h, a texels before
    // that face, over a wall of height H while h·x / (a + x) > H. Fully shadowed while even the
    // lamp's highest, nearest point is hidden; fully lit while even its lowest, farthest is seen;
    // between, the penumbra brightens with distance.
    let (h, r, a) = (16.0, 2.0, 14.0);
    for height in [8.0, 10.0] {
        let scene = walled(height, a);
        let hidden = |x: f64| (h + r) * x / (a - r + x) < height;
        let seen = |x: f64| (h - r) * x / (a + r + x) > height;
        let (mut shadowed, mut lit, mut last) = (0, 0, 0.0);
        for x in (1..90).map(|x| x as f64 + 0.5) {
            let p = [40.0 + a + x, 48.5, 0.0];
            let v = visibility(&scene, p, 0, 256);
            if hidden(x) {
                assert_eq!(v, 0.0, "height {height}, {x} past the wall");
                shadowed += 1;
            } else if seen(x) {
                assert_eq!(v, 1.0, "height {height}, {x} past the wall");
                lit += 1;
            }
            assert!(v >= last, "the penumbra darkens at {x}: {v} after {last}");
            last = v;
        }
        assert!(shadowed >= 4 && lit >= 4, "{shadowed} shadowed, {lit} lit");
    }
    // A wall as tall as the lamp shadows the floor behind it as far as the grid goes; a
    // receiver high enough sees over it.
    let tall = walled(16.0, a);
    assert_eq!(visibility(&tall, [40.0 + a + 40.5, 48.5, 0.0], 0, 256), 0.0);
    assert_eq!(
        visibility(&tall, [40.0 + a + 10.5, 48.5, 60.0], 0, 256),
        1.0
    );
    // The fluence agrees: none in full shadow.
    let shade = fluence_at(&tall, [40.0 + a + 40.5, 48.5, 0.0], 256, 128);
    assert_eq!(shade, [0.0; 3]);
}

#[test]
fn the_floor_neither_occludes_nor_lights() {
    // A lamp below the floor (behind the art) is seen past a column standing on the floor:
    // the line between passes under the column.
    let mut scene = HeightScene::new((96, 96));
    scene.lamps.push(lamp([20.0, 48.0, -12.0], 2.0));
    let post = Shape::Rect {
        center: (40.0, 48.0),
        size: (6.0, 6.0),
        angle: 0.0,
    };
    scene.column(&post, 30.0);
    let p = [60.5, 48.5, 0.0];
    assert_eq!(visibility(&scene, p, 0, 256), 1.0);
    // With the lamp above the floor at the same distance, the post hides it.
    scene.lamps[0].center[2] = 12.0;
    assert_eq!(visibility(&scene, p, 0, 256), 0.0);
}

#[test]
fn the_heights_scene_holds_its_walls_and_lamp() {
    let scene = scenes::height_walls();
    assert_eq!(scene.size, (128, 128));
    assert_eq!(scene.lamps.len(), 1);
    assert_eq!(scene.lamps[0].center, [64.0, 64.0, 16.0]);
    for (texel, height) in scenes::HEIGHT_WALLS {
        assert_eq!(scene.heights[scene.index(texel.0, texel.1)], height);
    }
    // The room's walls are taller than anything inside; the floor between is clear.
    assert_eq!(scene.heights[scene.index(0, 64)], 64.0);
    assert_eq!(scene.heights[scene.index(64, 64)], 0.0);
    // Behind the low wall the floor sees the lamp again; behind the others it doesn't.
    assert_eq!(visibility(&scene, [110.5, 64.5, 0.0], 0, 256), 1.0);
    assert_eq!(visibility(&scene, [30.5, 64.5, 0.0], 0, 256), 0.0);
    assert_eq!(visibility(&scene, [64.5, 100.5, 0.0], 0, 256), 0.0);
}

#[test]
fn a_far_small_lamp_is_exact_with_few_rays() {
    // `DECISIONS.md`, "3b-GI M1, after the first reference run": a lamp's direct light is
    // integrated over its own cone, so an unblocked lamp gives exactly L·Ω however small it
    // looks, even with a coarse grid of directions (which only clips a far lamp's edge).
    let mut scene = HeightScene::new((160, 160));
    scene.lamps.push(lamp([20.0, 20.0, 16.0], 2.0));
    for p in [[140.5, 130.5, 0.0], [80.5, 20.5, 16.0]] {
        let d2: f64 = (0..3)
            .map(|k| (p[k] - scene.lamps[0].center[k]) * (p[k] - scene.lamps[0].center[k]))
            .sum();
        let omega = TAU * (1.0 - (1.0 - 4.0 / d2).sqrt());
        let got = fluence_at(&scene, p, 32, 32);
        for (c, l) in [1.0, 0.5, 0.25].iter().enumerate() {
            assert!((got[c] / (l * omega) - 1.0).abs() <= 1e-9, "{p:?}: {got:?}");
        }
    }
}
