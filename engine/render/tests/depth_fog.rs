//! Depth fog (M4 step 6 in `docs/design/g-depth-animation.md`; `DECISIONS.md`, 2026-11-09,
//! "Track G, ... M4 depth": fog per instance by Z). A `Fog` has depth endpoints beside its heights;
//! each instance's fog amount is the larger of its height's and its depth's (its group's depth
//! plus its Z), folded into the instance's existing fog fields on the CPU, so the shaders and the
//! instance layout are unchanged.

use engine_render::batch::{Region, batch};
use engine_render::color::Color;
use engine_render::fog::{Fog, FogRange, validate};
use engine_render::groups::{LayerGroup, split, validate as validate_groups};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

/// Height fog from 0.2 at y 40 to 0.6 at y 60, and depth fog from 0 at depth 100 to 0.8 at 300.
fn deep_mist() -> Fog {
    Fog {
        color: Color::linear(0.1, 0.2, 0.3, 1.0),
        heights: (40.0, 60.0),
        amounts: (0.2, 0.6),
        desaturate: 0.3,
        depths: (100.0, 300.0),
        depth_amounts: (0.0, 0.8),
        ..Fog::NONE
    }
}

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

#[test]
fn fog_has_no_depth_fog_unless_given_some() {
    assert_eq!(Fog::NONE.depths, (0.0, 0.0));
    assert_eq!(Fog::NONE.depth_amounts, (0.0, 0.0));
    let flat = Fog::flat(Color::WHITE, 0.5);
    assert_eq!(flat.depth_amounts, (0.0, 0.0));
    assert_eq!(
        flat.at_depth(1e6),
        flat,
        "no depth fog leaves the fog as it was"
    );
}

#[test]
fn the_depth_amount_runs_between_the_depths_and_is_clamped_outside() {
    let fog = deep_mist();
    for (depth, amount) in [
        (-50.0, 0.0),
        (100.0, 0.0),
        (200.0, 0.4),
        (300.0, 0.8),
        (900.0, 0.8),
    ] {
        assert_eq!(fog.amount_at_depth(depth), amount, "{depth}");
    }
    let everywhere = Fog {
        depths: (50.0, 50.0),
        depth_amounts: (0.3, 0.9),
        ..Fog::NONE
    };
    assert_eq!(
        everywhere.amount_at_depth(-1e6),
        0.3,
        "equal depths: the first amount"
    );
}

#[test]
fn an_instance_takes_the_larger_of_its_heights_and_its_depths_amount() {
    let fog = deep_mist();
    let heights = [0.0, 40.0, 45.0, 50.0, 55.0, 60.0, 90.0];
    for depth in [0.0, 150.0, 175.0, 200.0, 250.0, 400.0] {
        let folded = fog.at_depth(depth);
        for y in heights {
            let wanted = fog.amount_at(y).max(fog.amount_at_depth(depth));
            let got = folded.amount_at(y);
            assert!(
                (got - wanted).abs() < 1e-12,
                "depth {depth}, y {y}: {got} vs {wanted}"
            );
        }
        assert_eq!(folded.color, fog.color);
        assert_eq!(folded.desaturate, fog.desaturate);
    }
    // A falling ramp folds the same way.
    let falling = Fog {
        heights: (40.0, 60.0),
        amounts: (0.7, 0.1),
        ..deep_mist()
    };
    let folded = falling.at_depth(200.0);
    for y in heights {
        let wanted = falling.amount_at(y).max(0.4);
        assert!((folded.amount_at(y) - wanted).abs() < 1e-12, "{y}");
    }
    // Flat height fog: the larger of the two everywhere.
    let flat = Fog {
        heights: (0.0, 0.0),
        amounts: (0.3, 0.3),
        ..deep_mist()
    };
    assert_eq!(flat.at_depth(300.0).amount_at(5.0), 0.8);
    assert_eq!(flat.at_depth(100.0).amount_at(5.0), 0.3);
}

#[test]
fn bad_depth_fog_is_refused() {
    let bad = |fog: Fog| validate(&[FogRange::new(0..=0, fog)]).is_err();
    assert!(bad(Fog {
        depths: (f64::NAN, 1.0),
        ..deep_mist()
    }));
    assert!(bad(Fog {
        depth_amounts: (0.0, 1.5),
        ..deep_mist()
    }));
    assert!(bad(Fog {
        depth_amounts: (-0.1, 0.5),
        ..deep_mist()
    }));
    assert!(!bad(deep_mist()));
}

#[test]
fn depth_fog_blends_between_steps() {
    use engine_core::timeline::Lerp;
    let a = deep_mist();
    let b = Fog {
        depths: (200.0, 400.0),
        depth_amounts: (0.2, 0.4),
        ..a
    };
    let half = Fog::lerp(&a, &b, 0.5);
    assert_eq!(half.depths, (150.0, 350.0));
    let amounts = (f64::lerp(&0.0, &0.2, 0.5), f64::lerp(&0.8, &0.4, 0.5));
    assert_eq!(half.depth_amounts, amounts);
}

/// A scene with the deep mist on layer 0, viewed so world units are viewport pixels.
fn misty_scene() -> Scene {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((100.0, 50.0), 1.0));
    scene
        .teleport_fog(vec![FogRange::new(0..=0, deep_mist())])
        .unwrap();
    scene
}

#[test]
fn an_instance_at_depth_carries_the_folded_fog() {
    let mut scene = misty_scene();
    let far = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.teleport_z(far, Some(300.0)).unwrap();
    let near = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.teleport_z(near, Some(50.0)).unwrap();
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY); // no Z: height fog only
    scene.add(Pass::Screen, None, 0, sprite(), Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, |_, _| None);
    // Depth 300: 0.8, above the whole height ramp, so 0.8 everywhere (equal heights).
    assert_eq!(b.instances[0].fog_ramp[2..], [0.8, 0.8]);
    assert_eq!(b.instances[0].fog_ramp[0], b.instances[0].fog_ramp[1]);
    // Depth 50: no depth fog, so the height ramp as it was.
    assert_eq!(b.instances[1].fog_ramp, [40.0, 60.0, 0.2, 0.6]);
    assert_eq!(b.instances[2].fog_ramp, [40.0, 60.0, 0.2, 0.6]);
    assert_eq!(
        b.instances[3].fog_ramp, [0.0; 4],
        "the screen pass has no fog"
    );
}

#[test]
fn a_groups_depth_counts_toward_its_instances_depth_fog() {
    let mut scene = misty_scene();
    scene.teleport_view(View {
        distance: Some(300.0),
        ..View::new((100.0, 50.0), 1.0)
    });
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    let group = LayerGroup {
        depth: Some(200.0),
        ..LayerGroup::new(0..=0)
    };
    let frame = scene.frame(1.0, VIEWPORT);
    let part = &split(&frame, &validate_groups(&[group]).unwrap(), VIEWPORT)[0];
    let b = batch(&part.frame, region, |_| true, |_, _| None);
    // Depth 200: 0.4, inside the height ramp's 0.2 to 0.6, so the ramp starts where it reaches
    // 0.4: halfway, at world y 50, which the group's view (zoom 300 / 500 about y 50) keeps at 50.
    let ramp = b.instances[0].fog_ramp;
    assert_eq!(ramp[2..], [0.4, 0.6]);
    assert!((ramp[0] - 50.0).abs() < 1e-4, "{ramp:?}");
}
