//! Per-layer fog (`DECISIONS.md`, "Per-group blur and per-layer fog"): fog ranges are checked
//! and ramp across their layers, the scene blends them between steps, and world instances
//! (never screen ones) carry their layer's fog with its heights in viewport pixels.

use engine_render::batch::{Instance, Region, batch};
use engine_render::color::Color;
use engine_render::fog::{Fog, FogRange, fog_at, validate};
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::text::TextLayout;
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn grey(amount: f64) -> Fog {
    Fog::flat(Color::linear(0.5, 0.5, 0.5, 1.0), amount)
}

fn misty() -> Fog {
    Fog {
        color: Color::linear(0.1, 0.2, 0.3, 1.0),
        heights: (40.0, 60.0),
        amounts: (0.2, 0.6),
        desaturate: 0.3,
        densities: (0.0, 0.0),
        ..Fog::NONE
    }
}

#[test]
fn no_fog_is_clear_and_flat_fog_is_the_same_everywhere() {
    assert_eq!(Fog::NONE.amount_at(123.0), 0.0);
    assert_eq!(Fog::NONE.desaturate, 0.0);
    let fog = grey(0.25);
    for y in [-1e6, 0.0, 5.0, 1e6] {
        assert_eq!(fog.amount_at(y), 0.25, "{y}");
    }
}

#[test]
fn the_amount_runs_between_the_heights_and_is_clamped_outside() {
    let fog = Fog {
        heights: (100.0, 200.0),
        amounts: (0.0, 0.8),
        ..grey(0.0)
    };
    for (y, amount) in [
        (50.0, 0.0),
        (100.0, 0.0),
        (150.0, 0.4),
        (200.0, 0.8),
        (300.0, 0.8),
    ] {
        assert_eq!(fog.amount_at(y), amount, "{y}");
    }
    // The first amount is at the first height, whichever is higher.
    let reversed = Fog {
        heights: (200.0, 100.0),
        amounts: (0.8, 0.0),
        ..fog
    };
    for (y, amount) in [(50.0, 0.0), (150.0, 0.4), (300.0, 0.8)] {
        assert_eq!(reversed.amount_at(y), amount, "{y}");
    }
}

#[test]
fn a_range_ramps_from_far_at_its_first_layer_to_near_at_its_last() {
    let range = FogRange {
        layers: -10..=-6,
        near: grey(0.0),
        far: grey(0.8),
    };
    for (layer, amount) in [(-10, 0.8), (-8, 0.4), (-7, 0.2), (-6, 0.0)] {
        assert_eq!(range.at(layer).amounts, (amount, amount), "{layer}");
    }
    let one = FogRange::new(3..=3, misty());
    assert_eq!((one.near, one.far), (misty(), misty()));
    assert_eq!(one.at(3), misty());
}

#[test]
fn every_part_of_the_fog_ramps() {
    let near = misty();
    let far = Fog {
        color: Color::linear(0.3, 0.4, 0.5, 1.0),
        heights: (0.0, 20.0),
        amounts: (0.4, 1.0),
        desaturate: 0.5,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    let range = FogRange {
        layers: 0..=2,
        near,
        far,
    };
    let middle = range.at(1);
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let c = middle.color;
    assert!(close(c.r as f64, 0.2) && close(c.g as f64, 0.3) && close(c.b as f64, 0.4));
    assert_eq!(middle.heights, (20.0, 40.0));
    assert!(close(middle.amounts.0, 0.3) && close(middle.amounts.1, 0.8));
    assert!(close(middle.desaturate, 0.4));
}

#[test]
fn ranges_are_checked_and_sorted() {
    let back = FogRange::new(-20..=-11, grey(0.5));
    let front = FogRange::new(-10..=-1, grey(0.2));
    let checked = validate(&[front.clone(), back.clone()]).unwrap();
    assert_eq!(checked, [back, front]);

    let overlap = validate(&[
        FogRange::new(0..=10, grey(0.5)),
        FogRange::new(10..=12, grey(0.5)),
    ]);
    assert!(overlap.unwrap_err().contains("overlap"));
    #[allow(clippy::reversed_empty_ranges)]
    let empty = FogRange::new(5..=1, grey(0.5));
    assert!(validate(&[empty]).unwrap_err().contains("layers"));
    let bad = |fog: Fog, word: &str| {
        let far = FogRange {
            layers: 0..=1,
            near: grey(0.0),
            far: fog,
        };
        let near = FogRange::new(0..=1, fog);
        for range in [far, near] {
            let error = validate(&[range]).unwrap_err();
            assert!(error.contains(word), "{error}");
        }
    };
    for amounts in [(1.5, 0.0), (0.0, -0.1), (f64::NAN, 0.0)] {
        bad(
            Fog {
                amounts,
                ..grey(0.0)
            },
            "amount",
        );
    }
    for desaturate in [1.1, -0.1, f64::NAN] {
        bad(
            Fog {
                desaturate,
                ..grey(0.0)
            },
            "desaturate",
        );
    }
    for color in [
        Color::linear(-0.1, 0.0, 0.0, 1.0),
        Color::linear(f32::INFINITY, 0.0, 0.0, 1.0),
    ] {
        bad(Fog { color, ..grey(0.0) }, "color");
    }
    bad(
        Fog {
            heights: (f64::INFINITY, 0.0),
            ..grey(0.0)
        },
        "heights",
    );
    for densities in [(-0.1, 0.0), (0.0, f64::NAN), (f64::INFINITY, 0.0)] {
        bad(
            Fog {
                densities,
                ..grey(0.0)
            },
            "densities",
        );
    }
    // Light brighter than white is a fine fog color in HDR.
    let glow = Fog::flat(Color::linear(4.0, 2.0, 1.0, 1.0), 0.5);
    assert!(validate(&[FogRange::new(0..=1, glow)]).is_ok());
}

#[test]
fn a_layer_finds_its_ranges_fog_or_none() {
    let ranges = validate(&[
        FogRange::new(-20..=-11, grey(0.5)),
        FogRange::new(-10..=-1, grey(0.2)),
    ])
    .unwrap();
    assert_eq!(fog_at(&ranges, -15), Some(grey(0.5)));
    assert_eq!(fog_at(&ranges, -1), Some(grey(0.2)));
    assert_eq!(fog_at(&ranges, 0), None);
    assert_eq!(fog_at(&ranges, -21), None);
    assert_eq!(fog_at(&[], 0), None);
}

// The scene.

#[test]
fn a_scene_starts_clear_and_rejects_bad_fog() {
    let mut scene = Scene::default();
    assert!(scene.fog().is_empty());
    scene
        .set_fog(vec![FogRange::new(0..=1, grey(0.5))])
        .unwrap();
    let bad = FogRange::new(0..=1, grey(2.0));
    assert!(scene.set_fog(vec![bad.clone()]).is_err());
    assert!(scene.teleport_fog(vec![bad]).is_err());
    assert_eq!(scene.fog(), [FogRange::new(0..=1, grey(0.5))], "unchanged");
}

#[test]
fn frames_blend_fog_between_steps_when_the_ranges_match() {
    let mut scene = Scene::default();
    scene
        .teleport_fog(vec![FogRange::new(0..=5, grey(0.0))])
        .unwrap();
    scene.begin_step();
    scene
        .set_fog(vec![FogRange::new(0..=5, grey(0.8))])
        .unwrap();
    let frame = scene.frame(0.5, VIEWPORT);
    assert_eq!(frame.world.fog, [FogRange::new(0..=5, grey(0.4))]);
    assert!(
        frame.screen.fog.is_empty(),
        "the screen pass is never fogged"
    );
    assert_eq!(
        scene.frame(1.0, VIEWPORT).world.fog,
        [FogRange::new(0..=5, grey(0.8))]
    );
}

#[test]
fn changed_ranges_cut_instead_of_blending() {
    let mut scene = Scene::default();
    scene
        .teleport_fog(vec![FogRange::new(0..=5, grey(0.0))])
        .unwrap();
    scene.begin_step();
    scene
        .set_fog(vec![FogRange::new(0..=6, grey(0.8))])
        .unwrap();
    let frame = scene.frame(0.5, VIEWPORT);
    assert_eq!(frame.world.fog, [FogRange::new(0..=6, grey(0.8))]);
}

#[test]
fn teleported_fog_does_not_blend() {
    let mut scene = Scene::default();
    scene
        .teleport_fog(vec![FogRange::new(0..=5, grey(0.0))])
        .unwrap();
    scene.begin_step();
    scene
        .teleport_fog(vec![FogRange::new(0..=5, grey(0.8))])
        .unwrap();
    let frame = scene.frame(0.5, VIEWPORT);
    assert_eq!(frame.world.fog, [FogRange::new(0..=5, grey(0.8))]);
}

// Batching.

fn sprite() -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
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

#[test]
fn world_instances_carry_their_layers_fog_with_heights_in_viewport_pixels() {
    let mut scene = Scene::default();
    // World y lands on 2 y - 50 in viewport pixels.
    scene.teleport_view(View::new((100.0, 50.0), 2.0));
    scene
        .teleport_fog(vec![FogRange::new(-5..=5, misty())])
        .unwrap();
    let mesh = Visual::Mesh {
        mesh: MeshId(1),
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.add(Pass::World, None, 1, mesh, Transform::IDENTITY);
    scene.add(Pass::World, None, 9, sprite(), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, sprite(), Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    let fogged = |i: &Instance| (i.fog, i.fog_ramp);
    let expected = ([0.1, 0.2, 0.3, 0.3], [30.0, 70.0, 0.2, 0.6]);
    assert_eq!(fogged(&b.instances[0]), expected, "a sprite in the range");
    assert_eq!(fogged(&b.instances[1]), expected, "a mesh in the range");
    assert_eq!(
        fogged(&b.instances[2]),
        ([0.0; 4], [0.0; 4]),
        "outside every range"
    );
    assert_eq!(
        fogged(&b.instances[3]),
        ([0.0; 4], [0.0; 4]),
        "the screen pass"
    );
}

// Fog as a GI medium (M9; `DECISIONS.md`, "3b-GI M9, participating media", fog as a medium).

#[test]
fn fog_has_no_gi_density_unless_given_one_and_it_ramps_as_the_amount() {
    assert_eq!(Fog::NONE.densities, (0.0, 0.0));
    assert!(!Fog::NONE.is_medium());
    assert!(!grey(0.5).is_medium());
    assert!(!misty().is_medium());
    let fog = Fog {
        heights: (100.0, 200.0),
        densities: (0.0, 0.08),
        ..grey(0.0)
    };
    assert!(fog.is_medium());
    for (y, density) in [(50.0, 0.0), (150.0, 0.04), (250.0, 0.08)] {
        assert!((fog.density_at(y) - density).abs() < 1e-12, "{y}");
    }
    let flat = Fog {
        densities: (0.02, 0.5),
        ..grey(0.0)
    };
    assert_eq!(
        flat.density_at(-1e6),
        0.02,
        "equal heights: the first everywhere"
    );
    // Steps blend it as every other field.
    let blended = <Fog as engine_core::timeline::Lerp>::lerp(&grey(0.0), &fog, 0.5);
    assert_eq!(blended.densities, (0.0, 0.04));
    assert!(validate(&[FogRange::new(0..=1, fog)]).is_ok());
}

#[test]
fn fog_that_is_a_medium_says_so_to_the_shaders_only_in_gi_groups() {
    // In a GI group, fog that is also a medium takes GI's light: its instances' desaturation + 2.
    let medium = Fog {
        densities: (0.05, 0.05),
        ..misty()
    };
    for (lit, fog, desaturate) in [
        (false, medium, 0.3),
        (true, medium, 2.3),
        (true, misty(), 0.3),
    ] {
        let mut scene = Scene::default();
        scene.teleport_view(View::new((100.0, 50.0), 1.0));
        scene.teleport_fog(vec![FogRange::new(0..=0, fog)]).unwrap();
        scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
        let mut frame = scene.frame(1.0, VIEWPORT);
        frame.world.gi_lit_fog = lit;
        let b = batch(&frame, region, |_| true, no_text);
        let w = b.instances[0].fog[3];
        assert!((w - desaturate).abs() < 1e-6, "{lit} {fog:?}: {w}");
    }
}

#[test]
fn a_turned_views_fog_heights_run_along_the_worlds_up_on_screen() {
    // `DECISIONS.md`, "3b-C step 5": fog bands stay level in the world. Turned a quarter, the
    // world's up runs along the screen's x, and the heights are distances along it, which the
    // shaders measure the same way (`globals.up`).
    use engine_render::batch::up_on_screen;
    let mut scene = Scene::default();
    let turned = View {
        rotation: std::f64::consts::FRAC_PI_2,
        ..View::new((100.0, 50.0), 2.0)
    };
    scene.teleport_view(turned);
    scene
        .teleport_fog(vec![FogRange::new(-5..=5, misty())])
        .unwrap();
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    let frame = scene.frame(1.0, VIEWPORT);
    let up = up_on_screen(&frame.world.view);
    assert!((up.0 - 1.0).abs() < 1e-9 && up.1.abs() < 1e-9, "{up:?}");
    let b = batch(&frame, region, |_| true, no_text);
    let ramp = b.instances[0].fog_ramp;
    // Heights 40 and 60 at zoom 2, from the turned center 50: 80 and 120 along x.
    assert!(
        (ramp[0] - 80.0).abs() < 1e-4 && (ramp[1] - 120.0).abs() < 1e-4,
        "{ramp:?}"
    );
    assert_eq!([ramp[2], ramp[3]], [0.2, 0.6]);
    // Level, the world's up is the screen's down-going y, as before.
    assert_eq!(
        up_on_screen(&View::new((0.0, 0.0), 3.0).matrix(VIEWPORT)),
        (0.0, 1.0)
    );
}
