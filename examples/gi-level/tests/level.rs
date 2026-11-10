//! The sample level: what's in it is where it should be, its setup is valid, and GI lights it where
//! GI should, on a real (software) rasterizer. It isn't a gate yet, so it holds no goldens.
//! Native only: the test kit's `gpu` and `block_on` don't exist on WebAssembly.

#![cfg(not(target_arch = "wasm32"))]

#![cfg(not(target_arch = "wasm32"))]

use engine_render::color::Color;
use engine_render::gi::{GI_RIM, GiPreset, GiSky};
use engine_render::gpu::{Target, read_rgba};
use engine_render::light::Light;
use engine_render::renderer::Renderer;
use engine_render::scene::Visual;
use engine_testkit::pixels::{Rasterizer, block_on, gpu};
use gi_level::{
    COLUMN_GAP, COLUMNS, CRYSTAL_AT, FIGURE_AT, FIREFLIES, GAP, LANTERN_AT, LEDGE_BOX,
    PALE_WALL_AT, REACH, VIEWPORT, firefly_at, floor_at, gi, groups, level, load, roof_at,
};

#[test]
fn a_boulder_has_a_shape_a_normal_and_a_height() {
    let [art, normal, height] = gi_level::stone_art();
    let side = gi_level::STONE_SIDE as usize;
    for image in [&art, &normal, &height] {
        assert_eq!(image.size(), (side as u32, side as u32));
    }
    let at = |image: &engine_render::image::Image, x: usize, y: usize, c: usize| {
        image.rgba()[4 * (y * side + x) + c]
    };
    assert_eq!(at(&art, 0, 0, 3), 0, "clear in the corner");
    assert_eq!(at(&art, side / 2, side / 2, 3), 255, "solid in the middle");
    assert!(
        at(&height, side / 2, side / 2, 0) > 100,
        "tall in the middle"
    );
    assert_eq!(at(&height, 0, 0, 0), 0, "no height outside");
    // Facing outward at its right and left, as a dome does.
    assert!(
        at(&normal, side * 7 / 8, side / 2, 0) > 150,
        "right side faces right"
    );
    assert!(
        at(&normal, side / 8, side / 2, 0) < 106,
        "left side faces left"
    );
}

#[test]
fn the_rooms_shape_leaves_space_to_stand_in() {
    let mut x = -REACH - 500.0;
    while x < PALE_WALL_AT {
        assert!(roof_at(x) + 200.0 < floor_at(x), "at {x}");
        x += 8.0;
    }
    const {
        assert!(
            GAP.0 < FIGURE_AT && FIGURE_AT < GAP.1,
            "the traveller stands under the opening"
        )
    };
    const { assert!(CRYSTAL_AT < PALE_WALL_AT) };
}

#[test]
fn the_lantern_hangs_in_the_air() {
    assert!(LANTERN_AT.1 > roof_at(LANTERN_AT.0));
    assert!(LANTERN_AT.1 < floor_at(LANTERN_AT.0) - 100.0);
}

#[test]
fn fireflies_stay_between_roof_and_floor_and_keep_moving() {
    for k in 0..FIREFLIES {
        let mut last = firefly_at(k, 0.0);
        let mut moved = 0.0;
        for step in 1..600 {
            let at = firefly_at(k, step as f64 / 60.0);
            assert!(
                at.1 > roof_at(at.0) && at.1 < floor_at(at.0),
                "{k} at {at:?}"
            );
            // A light inside rock lights nothing: they keep clear of the columns and the slab.
            for x in COLUMNS {
                assert!((at.0 - x).abs() > 78.0 || (COLUMN_GAP.0..COLUMN_GAP.1).contains(&at.1));
            }
            let ((x0, x1), (y0, y1)) = LEDGE_BOX;
            assert!(
                !((x0..x1).contains(&at.0) && (y0..y1).contains(&at.1)),
                "{k} at {at:?}"
            );
            moved += (at.0 - last.0).abs() + (at.1 - last.1).abs();
            last = at;
        }
        assert!(moved > 10.0, "firefly {k} moved {moved}");
    }
}

#[test]
fn the_level_has_every_kind_of_light() {
    let frame = level((0.0, 0.0), 1.0, 1.0).frame(1.0, VIEWPORT);
    let mut points = 0;
    let mut rays = 0;
    let mut glows = 0;
    let mut emitters = 0;
    for item in &frame.world.items {
        match item.visual {
            Visual::Light(Light::Point(_)) => points += 1,
            Visual::Ray(_) => rays += 1,
            Visual::Sprite(s) if s.tint.a == 0.0 => glows += 1,
            _ => {}
        }
        if item
            .gi
            .is_some_and(|n| matches!(n.kind, engine_render::gi::GiNodeKind::Emitter(_)))
        {
            emitters += 1;
        }
    }
    assert_eq!(points, 1 + FIREFLIES, "the lantern and the fireflies");
    assert_eq!(rays, 1, "the shaft");
    assert!(glows >= FIREFLIES + 9, "{glows}");
    assert_eq!(emitters, 1, "the crystal");
}

#[test]
fn the_level_has_participating_media() {
    // 3b-GI M9 (`DECISIONS.md`, "3b-GI M9, participating media"): natively, mist that is a GI
    // medium on the cavern's layers, the lantern's dusty beam, its smoke as a medium node and a
    // tinted glass pane. On the web the mist and the beam are left out for now.
    use engine_render::gi::{GiNodeKind, Occlusion};
    let frame = level((0.0, 0.0), 1.0, 1.0).frame(1.0, VIEWPORT);
    let native = !cfg!(target_arch = "wasm32");
    let mist = frame
        .world
        .fog
        .iter()
        .filter(|r| r.near.is_medium() || r.far.is_medium())
        .count();
    assert_eq!(mist, usize::from(native), "the mist");
    let beams = frame
        .world
        .items
        .iter()
        .filter(|i| matches!(i.visual, Visual::Light(Light::Ray(r)) if r.density > 0.0))
        .count();
    assert_eq!(beams, usize::from(native), "the lantern's beam");
    let see_through: Vec<_> = frame
        .world
        .items
        .iter()
        .filter_map(|i| i.gi)
        .filter(|n| n.kind == GiNodeKind::Occluder(Occlusion::Transmittance))
        .collect();
    assert_eq!(see_through.len(), 2, "the smoke and the pane");
    assert_eq!(
        see_through.iter().filter(|n| n.albedo.is_some()).count(),
        1,
        "the smoke, a medium with its own colour"
    );
}

/// The linear brightness (mean of a small patch's red, green, blue) at a view's logical point.
fn patch(rgba: &[u8], size: (u32, u32), at: (f64, f64)) -> [f32; 3] {
    let (px, py) = (
        (at.0 / VIEWPORT.0 * size.0 as f64) as i64,
        (at.1 / VIEWPORT.1 * size.1 as f64) as i64,
    );
    let mut sum = [0.0; 3];
    let mut n = 0.0;
    for y in py - 3..=py + 3 {
        for x in px - 3..=px + 3 {
            let i = 4 * (y * size.0 as i64 + x) as usize;
            let c = Color::srgb8(rgba[i], rgba[i + 1], rgba[i + 2], 255);
            sum[0] += c.r;
            sum[1] += c.g;
            sum[2] += c.b;
            n += 1.0;
        }
    }
    sum.map(|v| v / n)
}

/// The world point's place in the logical view of `center` at zoom 1.
fn seen(center: (f64, f64), world: (f64, f64)) -> (f64, f64) {
    (
        world.0 - center.0 + VIEWPORT.0 / 2.0,
        world.1 - center.1 + VIEWPORT.1 / 2.0,
    )
}

#[test]
fn the_level_is_a_cave_whose_sky_comes_from_above_with_rock_dark_inside() {
    let settings = gi(GiPreset::Medium);
    assert_eq!(settings.sky, GiSky::Above);
    assert_eq!(settings.rim, GI_RIM);
}

#[test]
fn gi_lights_the_level_where_it_should() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let size = (480, 270);
    let target = Target::new(&gpu, size);
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    load(&gpu, &mut renderer).unwrap();
    renderer.set_groups(groups()).unwrap();
    renderer.set_gi(Some(gi(GiPreset::Medium))).unwrap();
    let draw = |renderer: &mut Renderer, center: (f64, f64)| {
        let mut last = Vec::new();
        for _ in 0..12 {
            let frame = level(center, 1.0, 2.0).frame(1.0, VIEWPORT);
            renderer.render(&gpu, &frame, VIEWPORT, &target, Color::BLACK);
            last = block_on(read_rgba(&gpu, &target)).unwrap();
        }
        last
    };
    // The lantern's room: warm near it, on the back wall.
    let center = (LANTERN_AT.0, 0.0);
    let rgba = draw(&mut renderer, center);
    let near = patch(
        &rgba,
        size,
        seen(center, (LANTERN_AT.0 + 70.0, LANTERN_AT.1)),
    );
    assert!(near[0] > near[2] && near[0] > 0.1, "lit warm: {near:?}");
    // The pale wall beside the crystal takes its magenta: more red and blue than green.
    let center = (CRYSTAL_AT, 0.0);
    let rgba = draw(&mut renderer, center);
    let wall = patch(
        &rgba,
        size,
        seen(center, (PALE_WALL_AT + 3.0, floor_at(CRYSTAL_AT) - 50.0)),
    );
    assert!(
        wall[0] > 1.2 * wall[1] && wall[2] > 1.1 * wall[1],
        "bled on: {wall:?}"
    );
    // Under the gap the sky comes in: bluer and brighter than deep in the left of the room.
    let center = ((GAP.0 + GAP.1) / 2.0, 0.0);
    let rgba = draw(&mut renderer, center);
    // Rock goes dark inside its lit edge.
    let inside = patch(
        &rgba,
        size,
        seen(
            center,
            (center.0 + 200.0, floor_at(center.0 + 200.0) + 60.0),
        ),
    );
    assert!(inside.iter().all(|v| *v < 0.01), "deep rock: {inside:?}");
    let under = patch(
        &rgba,
        size,
        seen(center, ((GAP.0 + GAP.1) / 2.0 + 200.0, 90.0)),
    );
    assert!(under[2] > 0.02, "the sky's light: {under:?}");
}
