//! The projective ground's GPU scenes (track G, M5 step 6), shared by `tests/gpu_ground.rs`
//! (WARP and lavapipe) and `tests/browser_ground.rs` (headless Chrome), with the checks each
//! render is held to before any golden: where the horizon is, and which tile colour lands where
//! `ground::hit` says.
//!
//! The eye is 16 units above the floor (a 1.6 m eye at 10 cm a unit, as the prototype's hunt has
//! it), with a 50° vertical field of view over 96 logical pixels.

#![allow(
    dead_code,
    reason = "each test file draws its own part of the shared scenes"
)]

use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::first_person::{Eye, focal_for_fov};
use engine_render::ground::{Ground, GroundTextureId, hit, horizon_row};
use engine_render::image::Image;
use engine_render::scene::{Pass, Scene, View, Visual};
use engine_render::transform::Transform;
use std::f64::consts::PI;

pub const SIZE: (u32, u32) = (128, 96);
pub const VIEWPORT: (f64, f64) = (128.0, 96.0);
pub const BACKGROUND: [u8; 4] = [30, 30, 40, 255];
pub const FLOOR: GroundTextureId = GroundTextureId(1);
/// The eye's world y: 16 units up.
pub const EYE_Y: f64 = -16.0;

/// The four quadrants' colours: top-left, top-right, bottom-left, bottom-right.
pub const QUADRANTS: [[u8; 4]; 4] = [
    [200, 60, 50, 255],
    [60, 180, 70, 255],
    [60, 90, 210, 255],
    [220, 200, 60, 255],
];
/// World units one repeat of the quadrant texture covers each way: 16 units a quadrant, two
/// texels a unit.
pub const TILE: f64 = 32.0;

/// A 64-texel square in four solid 32-texel quadrants ([`QUADRANTS`]).
pub fn quadrants() -> Image {
    let mut rgba = Vec::new();
    for y in 0..64 {
        for x in 0..64 {
            rgba.extend(QUADRANTS[(y / 32) * 2 + x / 32]);
        }
    }
    Image::new((64, 64), rgba).unwrap()
}

/// Mid grey: 188 in sRGB is about 0.5 in linear light, which a detail texture's doubling cancels.
pub const MID_GREY: [u8; 4] = [188, 188, 188, 255];

/// A 4-texel square of one colour.
pub fn solid(color: [u8; 4]) -> Image {
    Image::new((4, 4), color.repeat(16)).unwrap()
}

pub fn background() -> Color {
    let [r, g, b, a] = BACKGROUND;
    Color::srgb8(r, g, b, a)
}

pub fn focal() -> f64 {
    focal_for_fov(50.0 * PI / 180.0, VIEWPORT.1)
}

/// The eye at floor `x` and `depth`, turned by `yaw` and looking by `pitch` (radians).
pub fn eye_view(x: f64, depth: f64, yaw: f64, pitch: f64) -> View {
    View {
        eye: Some(Eye {
            yaw,
            pitch,
            ..Eye::new(depth, focal())
        }),
        ..View::new((x, EYE_Y), 1.0)
    }
}

/// The named poses (M5.8's, without the tree): standing at the start, 6 m on, turned 30° right,
/// and looking 12° down.
pub fn poses() -> [(&'static str, View); 4] {
    let degrees = PI / 180.0;
    [
        ("standing", eye_view(0.0, 0.0, 0.0, 0.0)),
        ("walked", eye_view(0.0, 60.0, 0.0, 0.0)),
        ("turned30", eye_view(0.0, 0.0, 30.0 * degrees, 0.0)),
        ("look-down", eye_view(0.0, 0.0, 0.0, -12.0 * degrees)),
    ]
}

/// The floor: over x -`half` to `half` and depth -100 to `far`, `tile` units a repeat.
pub fn floor(half: f64, far: f64, tile: f64) -> Ground {
    Ground::new(FLOOR, (-half, half), (-100.0, far), (tile, tile))
}

/// A scene under `view` (both steps) with `ground` on layer 0, its finish without tone mapping or
/// dither so colours come through exactly.
pub fn scene(view: View, ground: Ground) -> Scene {
    let mut scene = Scene::new();
    scene
        .teleport_finish(Finish {
            tone_map: false,
            dither: false,
            ..Finish::DEFAULT
        })
        .unwrap();
    scene.teleport_view(view);
    let node = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    scene.set_ground(node, Some(ground)).unwrap();
    scene
}

pub fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

pub fn near(a: [u8; 4], b: [u8; 4], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= tolerance)
}

/// A solid-coloured ground's horizon in `rgba` against the row `view`'s pitch predicts, in three
/// columns: two rows above it the background, two rows below it the ground's `color`. `slack`
/// widens both (a blurred group smears the edge).
pub fn check_horizon(rgba: &[u8], view: &View, color: [u8; 4], slack: u32) -> Result<(), String> {
    for column in [8, 64, 120] {
        let row = horizon_row(view, column as f64 + 0.5, VIEWPORT).ok_or("no horizon")?;
        let above = (row.floor() as u32).saturating_sub(2 + slack);
        let below = row.ceil() as u32 + 1 + slack;
        let (up, down) = (pixel(rgba, column, above), pixel(rgba, column, below));
        if !near(up, BACKGROUND, 2) {
            return Err(format!(
                "column {column}: row {above}, above the horizon at {row:.2}, is {up:?}"
            ));
        }
        if !near(down, color, 3) {
            return Err(format!(
                "column {column}: row {below}, below the horizon at {row:.2}, is {down:?}, not {color:?}"
            ));
        }
    }
    Ok(())
}

/// The quadrant colour the floor shows at a hit, or none within 4 units (8 texels) of a quadrant's
/// edge, where filtering mixes two. The quadrants are its detail texture's where it has one (on a
/// mid-grey ground texture, which the detail's doubling cancels), else its own.
pub fn quadrant_at(ground: &Ground, x: f64, depth: f64) -> Option<[u8; 4]> {
    let tile = ground.detail.map_or(ground.tile, |d| d.tile);
    let u = (x - ground.x.0) / tile.0;
    let v = (ground.depth.1 - depth) / tile.1;
    let (fu, fv) = (u - u.floor(), v - v.floor());
    let margin = 4.0 / tile.0;
    let clear = |f: f64| (f - 0.5).abs() > margin && f > margin && f < 1.0 - margin;
    if !(clear(fu) && clear(fv)) {
        return None;
    }
    let column = usize::from(fu >= 0.5);
    let row = usize::from(fv >= 0.5);
    Some(QUADRANTS[row * 2 + column])
}

/// The quadrant floor in `rgba` under `view` against [`ground::hit`]: at each pixel in a grid over
/// the lower screen whose floor point is near (view depth under 80) and clear of a quadrant's
/// edge, the quadrant's colour. At least `wanted` such pixels.
pub fn check_quadrants(
    rgba: &[u8],
    view: &View,
    ground: &Ground,
    wanted: usize,
) -> Result<(), String> {
    let mut checked = 0;
    for y in (50..96).step_by(3) {
        for x in (2..128).step_by(5) {
            let screen = (x as f64 + 0.5, y as f64 + 0.5);
            let Some(h) = hit(view, ground.y, screen, VIEWPORT) else {
                continue;
            };
            if h.view_depth > 80.0 {
                continue;
            }
            let Some(want) = quadrant_at(ground, h.x, h.depth) else {
                continue;
            };
            let got = pixel(rgba, x, y);
            if !near(got, want, 8) {
                return Err(format!(
                    "({x}, {y}): the floor at ({:.2}, {:.2}) is {got:?}, not {want:?}",
                    h.x, h.depth
                ));
            }
            checked += 1;
        }
    }
    if checked < wanted {
        return Err(format!("only {checked} pixels checked, not {wanted}"));
    }
    Ok(())
}
