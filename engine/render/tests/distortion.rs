//! Distortion and sway (`DECISIONS.md`, "Distortion and sway"): their settings and checks, the
//! CPU references for ring and texture offsets and the haze's edges, the sway's free-end shift
//! and bend, wind blending, and how both reach the batches.

use engine_render::batch::{Region, Source, batch};
use engine_render::color::Color;
use engine_render::distortion::{
    DISTORTION_INSTANCE_BYTES, Distortion, haze_fade, ring_offset, texture_offset,
};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::sway::{FreeEnd, Sway, Wind, bend, shift};
use engine_render::text::TextLayout;
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn sprite(texture: u32) -> Sprite {
    Sprite {
        texture: TextureId(texture),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
        size: (8.0, 16.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    }
}

fn region(_: TextureId) -> Option<Region> {
    Some(Region {
        page: 0,
        origin: (0.0, 0.0),
        page_size: (64.0, 64.0),
        normal: false,
        height: false,
        nearest: false,
    })
}

fn no_text(_: TextId, _: f64) -> Option<(&'static TextLayout, u32)> {
    None
}

// Distortion.

#[test]
fn distortions_are_checked() {
    let ring = Distortion::Ring {
        radius: 10.0,
        width: 4.0,
        strength: 3.0,
    };
    assert!(ring.check().is_ok());
    let bad = |d: Distortion, word: &str| {
        let e = d.check().unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    bad(
        Distortion::Ring {
            radius: -1.0,
            width: 4.0,
            strength: 3.0,
        },
        "radius",
    );
    bad(
        Distortion::Ring {
            radius: 1.0,
            width: 0.0,
            strength: 3.0,
        },
        "width",
    );
    bad(
        Distortion::Haze {
            size: (10.0, 0.0),
            strength: 1.0,
            scale: 1.0,
            speed: 0.0,
        },
        "size",
    );
    bad(
        Distortion::Haze {
            size: (10.0, 10.0),
            strength: f64::NAN,
            scale: 1.0,
            speed: 0.0,
        },
        "strength",
    );
    bad(
        Distortion::Haze {
            size: (10.0, 10.0),
            strength: 1.0,
            scale: 0.0,
            speed: 0.0,
        },
        "scale",
    );
    bad(
        Distortion::Texture {
            sprite: sprite(1),
            strength: f64::INFINITY,
        },
        "strength",
    );
}

#[test]
fn a_ring_pushes_outward_most_on_its_radius() {
    let (radius, width, strength) = (20.0, 8.0, 4.0);
    let on = ring_offset(radius, width, strength, (20.0, 0.0));
    assert!((on.0 - 4.0).abs() < 1e-6 && on.1.abs() < 1e-6, "{on:?}");
    let down = ring_offset(radius, width, strength, (0.0, 20.0));
    assert!(
        down.0.abs() < 1e-6 && (down.1 - 4.0).abs() < 1e-6,
        "outward: {down:?}"
    );
    assert_eq!(
        ring_offset(radius, width, strength, (10.0, 0.0)),
        (0.0, 0.0),
        "inside"
    );
    assert_eq!(
        ring_offset(radius, width, strength, (30.0, 0.0)),
        (0.0, 0.0),
        "outside"
    );
    let half = ring_offset(radius, width, strength, (22.0, 0.0));
    assert!(
        (half.0 - 2.0).abs() < 1e-6,
        "a smoothstep halfway: {half:?}"
    );
    assert_eq!(
        ring_offset(radius, width, strength, (0.0, 0.0)),
        (0.0, 0.0),
        "the center"
    );
}

#[test]
fn texture_offsets_are_signed_with_128_neutral_and_masked_by_alpha() {
    assert_eq!(texture_offset([128, 128, 0, 255], 5.0), (0.0, 0.0));
    assert_eq!(texture_offset([255, 1, 0, 255], 5.0), (5.0, -5.0));
    assert_eq!(
        texture_offset([255, 128, 0, 0], 5.0),
        (0.0, 0.0),
        "clear texels don't bend"
    );
}

#[test]
fn haze_fades_out_at_its_edges() {
    assert_eq!(haze_fade((0.5, 0.5)), 1.0);
    assert_eq!(haze_fade((0.0, 0.5)), 0.0);
    assert_eq!(haze_fade((0.5, 1.0)), 0.0);
    assert!(haze_fade((0.1, 0.5)) > 0.0 && haze_fade((0.1, 0.5)) < 1.0);
}

#[test]
fn distortions_batch_apart_and_never_on_screen() {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((100.0, 50.0), 2.0));
    let ring = Distortion::Ring {
        radius: 10.0,
        width: 4.0,
        strength: 3.0,
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Distortion(ring),
        Transform::at(60.0, 40.0),
    );
    let texture = Distortion::Texture {
        sprite: sprite(1),
        strength: 2.0,
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Distortion(texture),
        Transform::IDENTITY,
    );
    scene.add(
        Pass::Screen,
        None,
        0,
        Visual::Distortion(ring),
        Transform::IDENTITY,
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert!(b.draws.is_empty());
    let sources: Vec<Source> = b.distortion_draws.iter().map(|d| d.source).collect();
    assert_eq!(sources, [Source::Distort, Source::DistortPage(0)]);
    assert_eq!(DISTORTION_INSTANCE_BYTES, 72);
    let r = b.distortion_instances[0];
    // A square over the ring's outer edge (12 world units out), zoomed 2: 48 pixels wide
    // around (20, 30).
    assert_eq!(r.affine, [48.0, 0.0, 0.0, 48.0, -4.0, 6.0]);
    // Kind 2 (ring), 6 pixels strong (zoomed), the radius and width over the half-side.
    assert_eq!(r.params, [2.0, 6.0, 10.0 / 12.0, 4.0 / 12.0]);
    assert_eq!(b.distortion_instances[1].params[..2], [0.0, 4.0]);
    assert_eq!(b.stats.draws, 2);
}

// Sway.

#[test]
fn sway_is_checked() {
    let s = Sway::new(2.0, 0.5, 40.0);
    assert_eq!((s.stiffness, s.segments, s.free), (2.0, 8, FreeEnd::Top));
    assert!(s.check().is_ok());
    let bad = |s: Sway, word: &str| {
        let e = s.check().unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    bad(
        Sway {
            amplitude: f64::NAN,
            ..s
        },
        "amplitude",
    );
    bad(
        Sway {
            frequency: -1.0,
            ..s
        },
        "frequency",
    );
    bad(
        Sway {
            wavelength: 0.0,
            ..s
        },
        "wavelength",
    );
    bad(
        Sway {
            stiffness: 0.5,
            ..s
        },
        "stiffness",
    );
    bad(Sway { segments: 1, ..s }, "segments");
    bad(Sway { segments: 17, ..s }, "segments");
    let wind = Wind {
        strength: -1.0,
        lean: 0.0,
    };
    assert!(wind.check().unwrap_err().contains("strength"));
}

#[test]
fn the_free_end_shifts_by_time_position_and_wind() {
    let s = Sway::new(2.0, 0.5, 40.0);
    let calm = Wind::DEFAULT;
    let at = |t: f64, x: f64, wind: Wind| shift(&s, &wind, t, x);
    assert!(at(0.0, 0.0, calm).abs() < 1e-12);
    // A quarter period later (0.5 Hz), the full amplitude.
    assert!((at(0.5, 0.0, calm) - 2.0).abs() < 1e-12);
    // A quarter wavelength further along, a quarter period behind: back at the middle.
    assert!(at(0.5, 10.0, calm).abs() < 1e-12);
    let gusty = Wind {
        strength: 2.0,
        lean: 0.5,
    };
    assert!((at(0.5, 0.0, gusty) - 2.0 * (2.0 + 0.5)).abs() < 1e-12);
    assert!((at(0.0, 0.0, gusty) - 1.0).abs() < 1e-12, "the lean alone");
}

#[test]
fn the_strip_bends_from_its_anchor() {
    assert_eq!(bend(0.0, 2.0), 0.0);
    assert_eq!(bend(1.0, 2.0), 1.0);
    assert!((bend(0.5, 2.0) - 0.25).abs() < 1e-12);
    assert!((bend(0.5, 1.0) - 0.5).abs() < 1e-12);
}

#[test]
fn the_scene_keeps_sway_and_blends_wind() {
    let mut scene = Scene::default();
    let blade = scene.add(
        Pass::World,
        None,
        0,
        Visual::Sprite(sprite(1)),
        Transform::at(30.0, 0.0),
    );
    assert!(
        scene
            .set_sway(blade, Some(Sway::new(2.0, 0.5, 40.0)))
            .unwrap()
    );
    assert!(
        scene
            .set_sway(
                blade,
                Some(Sway {
                    segments: 0,
                    ..Sway::new(2.0, 0.5, 40.0)
                })
            )
            .is_err()
    );
    assert_eq!(scene.wind(), Wind::DEFAULT);
    scene.begin_step();
    scene
        .set_wind(Wind {
            strength: 3.0,
            lean: 1.0,
        })
        .unwrap();
    let frame = scene.frame(0.5, VIEWPORT);
    assert_eq!(
        frame.world.wind,
        Wind {
            strength: 2.0,
            lean: 0.5
        }
    );
    assert_eq!(frame.world.items[0].sway, Some(Sway::new(2.0, 0.5, 40.0)));
    assert!(
        scene
            .set_wind(Wind {
                strength: f64::NAN,
                lean: 0.0
            })
            .is_err()
    );
}

#[test]
fn swaying_sprites_carry_their_shift_and_draw_apart() {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((100.0, 50.0), 1.0));
    scene.teleport_time(0.5);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Sprite(sprite(1)),
        Transform::IDENTITY,
    );
    let blade = scene.add(
        Pass::World,
        None,
        0,
        Visual::Sprite(sprite(1)),
        Transform::IDENTITY,
    );
    let sway = Sway {
        free: FreeEnd::Bottom,
        segments: 4,
        ..Sway::new(2.0, 0.5, 40.0)
    };
    scene.set_sway(blade, Some(sway)).unwrap();
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    let sources: Vec<Source> = b.draws.iter().map(|d| d.source).collect();
    assert_eq!(sources, [Source::Page(0), Source::SwayPage(0)]);
    assert_eq!(b.instances[0].sway, [0.0; 4], "no sway");
    // The free end shifts 2 world units at t 0.5, over the sprite's 8-unit width; stiffness 2,
    // 4 segments, bottom free.
    assert_eq!(b.instances[1].sway, [0.25, 2.0, 4.0, 0.0]);
}

#[test]
fn a_painted_offset_turns_with_the_world() {
    // `DECISIONS.md`, "3b-C step 5": red along the world's x on screen, green along its up.
    use engine_render::batch::up_on_screen;
    use engine_render::distortion::{texture_offset, texture_offset_on_screen};
    use engine_render::scene::View;
    let texel = [255, 128, 0, 255];
    let level = up_on_screen(&View::new((0.0, 0.0), 1.0).matrix((100.0, 100.0)));
    let up = (level.0 as f32, level.1 as f32);
    assert_eq!(
        texture_offset_on_screen(texel, 4.0, up),
        texture_offset(texel, 4.0)
    );
    // A quarter turn: the world's x shows going up the screen, its y going right.
    let turned = View {
        rotation: std::f64::consts::FRAC_PI_2,
        ..View::new((0.0, 0.0), 1.0)
    };
    let u = up_on_screen(&turned.matrix((100.0, 100.0)));
    let (x, y) = texture_offset_on_screen(texel, 4.0, (u.0 as f32, u.1 as f32));
    assert!(x.abs() < 1e-5 && (y + 4.0).abs() < 1e-5, "({x}, {y})");
}

// Refraction presets (`DECISIONS.md`, "3b-C step 6").

#[test]
fn the_haze_presets_differ_in_cell_size_and_drift_and_all_pass_their_check() {
    use engine_render::distortion::{Distortion, RISING};
    let haze = |d: Distortion| match d {
        Distortion::Haze {
            size,
            strength,
            scale,
            speed,
        } => (size, strength, scale, speed),
        other => panic!("{other:?} isn't a haze"),
    };
    let size = (120.0, 80.0);
    let (shimmer, glass, water) = (
        Distortion::heat_shimmer(size, 2.0),
        Distortion::glass(size, 2.0),
        Distortion::underwater(size, 2.0),
    );
    for d in [shimmer, glass, water] {
        assert_eq!(d.check(), Ok(()));
        let (s, strength, ..) = haze(d);
        assert_eq!((s, strength), (size, 2.0), "the size and strength as given");
    }
    // Fine and fast; broad and still; large and slow.
    let (_, _, cells_shimmer, drift_shimmer) = haze(shimmer);
    let (_, _, cells_glass, drift_glass) = haze(glass);
    let (_, _, cells_water, drift_water) = haze(water);
    assert!(cells_shimmer < cells_glass && cells_glass < cells_water);
    assert_eq!(drift_glass, 0.0);
    assert!(drift_shimmer > drift_water && drift_water > 0.0);
    // Turned by RISING, the node's x points up the screen.
    let up = engine_render::transform::Transform {
        rotation: RISING,
        ..engine_render::transform::Transform::IDENTITY
    };
    let (x, y) = up.matrix().apply((1.0, 0.0));
    assert!(x.abs() < 1e-12 && (y + 1.0).abs() < 1e-12, "({x}, {y})");
}

#[test]
fn a_shockwave_grows_narrows_and_fades_over_its_duration() {
    use engine_render::distortion::Distortion;
    let ring = |age: f64| match Distortion::shockwave(200.0, 8.0, age, 0.5) {
        Some(Distortion::Ring {
            radius,
            width,
            strength,
        }) => (radius, width, strength),
        other => panic!("at {age}: {other:?}"),
    };
    let (r0, w0, s0) = ring(0.0);
    assert_eq!((r0, s0), (0.0, 8.0));
    assert!((w0 - 30.0).abs() < 1e-12);
    let mut last = ring(0.0);
    for k in 1..50 {
        let now = ring(k as f64 * 0.01);
        assert!(
            now.0 > last.0 && now.1 < last.1 && now.2 < last.2,
            "at step {k}"
        );
        assert!(now.0 < 200.0);
        last = now;
    }
    // Easing out: past halfway in time, it is three quarters of the way out.
    assert!((ring(0.25).0 - 150.0).abs() < 1e-9);
    for age in [-0.1, 0.5, 0.7] {
        assert_eq!(
            Distortion::shockwave(200.0, 8.0, age, 0.5),
            None,
            "at {age}"
        );
    }
    assert_eq!(Distortion::shockwave(200.0, 8.0, 0.1, 0.0), None);
    assert_eq!(Distortion::shockwave(0.0, 8.0, 0.1, 0.5), None);
    assert_eq!(
        Distortion::shockwave(200.0, 8.0, 0.1, 0.5).unwrap().check(),
        Ok(())
    );
}
