//! Water in closed form (`DECISIONS.md`, "Water reflections and refraction" and "Water:
//! placement, ripples and 8-bit"; `docs/spec/water.md`): the CPU reference the mirror and ripple
//! shaders match.

use engine_core::math;
use engine_render::batch::batch;
use engine_render::color::Color;
use engine_render::scene::{Pass, Scene, TextId, Visual};
use engine_render::text::TextLayout;
use engine_render::transform::{Affine, Transform};
use engine_render::water::{
    RIPPLE_DEPTH, RIPPLE_EDGE, RIPPLE_WAVES, Ripples, WATER_INSTANCE_BYTES, Water, gloss_radius,
    mirror_at, reflectance, refraction_at, ripple_offset, shade, water_instance, wave_direction,
    wave_phase, wave_shift, wave_speed,
};
use std::f64::consts::TAU;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn no_text(_: TextId, _: f64) -> Option<(&'static TextLayout, u32)> {
    None
}

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn rippled() -> Ripples {
    Ripples {
        amplitude: 2.0,
        wavelength: 40.0,
        speed: 15.0,
        seed: 7,
    }
}

#[test]
fn water_is_checked() {
    let base = Water::new((200.0, 80.0));
    assert_eq!(base.check(), Ok(()));
    let bad = [
        Water {
            size: (0.0, 80.0),
            ..base
        },
        Water {
            size: (200.0, f64::NAN),
            ..base
        },
        Water {
            strength: 1.5,
            ..base
        },
        Water {
            strength: -0.1,
            ..base
        },
        Water { fade: 0.0, ..base },
        Water {
            fade: f64::NAN,
            ..base
        },
        Water {
            gloss: -1.0,
            ..base
        },
        Water {
            tint: Color::linear(f32::NAN, 1.0, 1.0, 1.0),
            ..base
        },
        Water {
            tint: Color::linear(-0.5, 1.0, 1.0, 1.0),
            ..base
        },
        Water {
            ripples: Ripples {
                amplitude: -1.0,
                ..rippled()
            },
            ..base
        },
        Water {
            ripples: Ripples {
                wavelength: 0.0,
                ..rippled()
            },
            ..base
        },
        Water {
            ripples: Ripples {
                speed: f64::INFINITY,
                ..rippled()
            },
            ..base
        },
    ];
    for water in bad {
        assert!(water.check().is_err(), "{water:?} should fail its check");
    }
    let no_fade = Water {
        fade: f64::INFINITY,
        ..base
    };
    assert_eq!(no_fade.check(), Ok(()));
}

#[test]
fn still_water_has_no_ripples() {
    for (x, depth, t) in [(0.0, 0.0, 0.0), (13.0, 40.0, 2.5), (199.0, 79.0, 100.0)] {
        assert_eq!(ripple_offset(&Ripples::NONE, x, depth, t), (0.0, 0.0));
    }
}

#[test]
fn ripples_stay_within_their_amplitude() {
    let r = rippled();
    let total: f64 = RIPPLE_WAVES.iter().map(|w| w.1).sum::<f64>() * r.amplitude;
    for i in 0..400 {
        let (x, depth, t) = (i as f64 * 1.7, 10.0 + i as f64 * 0.3, i as f64 * 0.11);
        let (dx, dy) = ripple_offset(&r, x, depth, t);
        assert!(dy.abs() <= total + 1e-9, "dy {dy} past {total}");
        assert!(
            dx.abs() <= 0.5 * total + 1e-9,
            "dx {dx} past {}",
            0.5 * total
        );
    }
}

#[test]
fn ripples_move_with_time_and_repeat_exactly() {
    let r = rippled();
    let a = ripple_offset(&r, 30.0, 20.0, 1.0);
    assert_eq!(a, ripple_offset(&r, 30.0, 20.0, 1.0));
    assert_ne!(a, ripple_offset(&r, 30.0, 20.0, 1.3));
    let other = Ripples { seed: 8, ..r };
    assert_ne!(a, ripple_offset(&other, 30.0, 20.0, 1.0));
}

#[test]
fn ripples_fade_in_below_the_mirror_line() {
    let r = rippled();
    // At the line the offset is zero, so the mirror doesn't tear there.
    for x in [0.0, 11.0, 37.0] {
        assert_eq!(ripple_offset(&r, x, 0.0, 0.7), (0.0, 0.0));
    }
    // Partway into the fade the offset is the full waves scaled down; from
    // `RIPPLE_EDGE` amplitudes down it is the full waves.
    let full = |x: f64, depth: f64, t: f64| {
        RIPPLE_WAVES
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(dx, dy), (i, w)| {
                let theta = wave_phase(&r, i, x, depth, t);
                let a = r.amplitude * w.1;
                (dx + 0.5 * a * math::cos(theta), dy + a * math::sin(theta))
            })
    };
    let edge = RIPPLE_EDGE * r.amplitude;
    for depth in [edge, edge + 3.0, 50.0] {
        let (got, want) = (ripple_offset(&r, 5.0, depth, 0.4), full(5.0, depth, 0.4));
        assert!(
            close(got.0, want.0) && close(got.1, want.1),
            "{got:?} vs {want:?}"
        );
    }
    // Halfway through the fade, a smoothstep gives half.
    let (got, want) = (
        ripple_offset(&r, 5.0, edge / 2.0, 0.4),
        full(5.0, edge / 2.0, 0.4),
    );
    assert!(
        close(got.0, 0.5 * want.0) && close(got.1, 0.5 * want.1),
        "{got:?} vs {want:?}"
    );
}

#[test]
fn each_wave_travels_at_its_speed_and_longer_waves_travel_faster() {
    let r = rippled();
    let dt = 0.05;
    for i in 0..RIPPLE_WAVES.len() {
        let (dir, c) = (wave_direction(&r, i), wave_speed(&r, i));
        assert!(dir == 1.0 || dir == -1.0);
        let before = wave_phase(&r, i, 30.0, 12.0, 1.0);
        let after = wave_phase(&r, i, 30.0 + dir * c * dt, 12.0, 1.0 + dt);
        assert!(
            (before - after).abs() < 1e-9,
            "wave {i} doesn't travel at {c}"
        );
    }
    assert!(close(wave_speed(&r, 0), r.speed));
    assert!(wave_speed(&r, 0) > wave_speed(&r, 1));
    assert!(wave_speed(&r, 1) > wave_speed(&r, 2));
}

#[test]
fn reflectance_is_strength_at_the_line_fading_with_depth() {
    let water = Water {
        strength: 0.8,
        fade: 20.0,
        ..Water::new((100.0, 60.0))
    };
    assert!(close(reflectance(&water, 0.0), 0.8));
    assert!(close(reflectance(&water, 20.0), 0.8 * math::exp(-1.0)));
    assert!(reflectance(&water, 10.0) > reflectance(&water, 30.0));
    assert_eq!(reflectance(&water, -1.0), 0.0);
    assert_eq!(reflectance(&water, 60.5), 0.0);
    let no_fade = Water {
        fade: f64::INFINITY,
        ..water
    };
    assert!(close(reflectance(&no_fade, 59.0), 0.8));
}

#[test]
fn gloss_blurs_more_the_further_the_reflected_point_is() {
    let water = Water {
        gloss: 0.1,
        ..Water::new((100.0, 60.0))
    };
    assert_eq!(gloss_radius(&water, 0.0), 0.0);
    assert!(close(gloss_radius(&water, 10.0), 2.0));
    assert!(close(gloss_radius(&water, 25.0), 5.0));
    assert_eq!(gloss_radius(&Water::new((100.0, 60.0)), 25.0), 0.0);
}

#[test]
fn still_water_mirrors_straight_up_about_its_top_edge() {
    let water = Water {
        strength: 0.6,
        ..Water::new((100.0, 60.0))
    };
    let m = mirror_at(&water, (30.0, 12.0), 3.0).expect("inside the water");
    assert_eq!(m.source, (30.0, -12.0));
    assert!(close(m.weight, 0.6));
    assert_eq!(m.blur, 0.0);
    assert!(mirror_at(&water, (30.0, -1.0), 0.0).is_none());
    assert!(mirror_at(&water, (101.0, 10.0), 0.0).is_none());
    assert!(mirror_at(&water, (-0.5, 10.0), 0.0).is_none());
    assert!(mirror_at(&water, (30.0, 61.0), 0.0).is_none());
}

#[test]
fn ripples_bend_the_mirror_but_never_below_the_line() {
    let water = Water {
        ripples: rippled(),
        ..Water::new((200.0, 60.0))
    };
    let mut bent = false;
    for i in 0..300 {
        let p = (i as f64 * 0.6, 0.05 + i as f64 * 0.19);
        let t = i as f64 * 0.07;
        let m = mirror_at(&water, p, t).expect("inside the water");
        let off = ripple_offset(&water.ripples, p.0, p.1, t);
        assert!(close(m.source.0, p.0 + off.0));
        assert!(m.source.1 <= 0.0, "source {:?} below the line", m.source);
        bent |= m.source.1 != -p.1;
    }
    assert!(bent);
}

#[test]
fn refraction_shifts_what_is_seen_through_the_water_by_the_ripples() {
    let water = Water {
        ripples: rippled(),
        ..Water::new((200.0, 60.0))
    };
    let p = (50.0, 20.0);
    assert_eq!(
        refraction_at(&water, p, 1.25),
        Some(ripple_offset(&water.ripples, p.0, p.1, 1.25))
    );
    assert_eq!(
        refraction_at(&Water::new((200.0, 60.0)), p, 1.25),
        Some((0.0, 0.0))
    );
    assert_eq!(refraction_at(&water, (50.0, -3.0), 0.0), None);
}

#[test]
fn shading_mixes_the_tinted_reflection_over_what_is_behind() {
    let behind = Color::linear(0.2, 0.4, 0.6, 1.0);
    let reflected = Color::linear(1.0, 0.5, 0.0, 1.0);
    let tint = Color::linear(0.5, 1.0, 1.0, 1.0);
    assert_eq!(shade(behind, reflected, 0.0, tint), behind);
    let full = shade(behind, reflected, 1.0, tint);
    assert!((full.r - 0.5).abs() < 1e-6 && (full.g - 0.5).abs() < 1e-6 && full.b.abs() < 1e-6);
    let half = shade(behind, reflected, 0.5, tint);
    assert!((half.r - 0.35).abs() < 1e-6);
    assert!((half.g - 0.45).abs() < 1e-6);
    assert!((half.b - 0.3).abs() < 1e-6);
    assert!((half.a - 1.0).abs() < 1e-6);
}

#[test]
fn a_wave_shift_is_its_phase_at_the_origin_negated_and_wrapped() {
    let r = rippled();
    for t in [0.0, 1.5, 1e5] {
        for (i, wave) in RIPPLE_WAVES.iter().enumerate() {
            let s = wave_shift(&r, i, t);
            assert!((0.0..TAU).contains(&s));
            // Phase at x = k·x − shift + depth term, to within whole turns.
            let k = TAU / (r.wavelength * wave.0);
            let (x, depth) = (17.0, 9.0);
            let ours = k * x - s + RIPPLE_DEPTH * k * depth;
            let turns = (wave_phase(&r, i, x, depth, t) - ours) / TAU;
            assert!(
                (turns - turns.round()).abs() < 1e-6,
                "wave {i} at {t}: {turns}"
            );
        }
    }
}

#[test]
fn a_water_instance_carries_its_quad_waves_and_look_in_viewport_pixels() {
    let water = Water {
        strength: 0.7,
        fade: 25.0,
        gloss: 0.05,
        tint: Color::linear(0.6, 0.8, 1.0, 1.0),
        ripples: rippled(),
        ..Water::new((120.0, 40.0))
    };
    // Drawn at twice scale, moved to (300, 200).
    let node = Affine {
        m: [2.0, 0.0, 0.0, 2.0, 300.0, 200.0],
    };
    let w = water_instance(&water, node, 3.0);
    assert_eq!(w.affine, [240.0, 0.0, 0.0, 80.0, 300.0, 200.0]);
    assert_eq!(w.node, [2.0, 0.0, 0.0, 2.0]);
    assert_eq!(w.size, [120.0, 40.0, 0.0, 0.0]);
    assert!((w.look[0] - 0.7).abs() < 1e-6);
    assert!((w.look[1] - 1.0 / 25.0).abs() < 1e-6);
    assert!((w.look[2] - 0.05 * 2.0 * 2.0).abs() < 1e-6);
    assert!((w.look[3] - (RIPPLE_EDGE * 2.0) as f32).abs() < 1e-6);
    assert_eq!(w.tint, [0.6, 0.8, 1.0, 0.0]);
    for (i, wave) in w.waves.iter().enumerate() {
        let k = TAU / (40.0 * RIPPLE_WAVES[i].0);
        assert!((wave[0] as f64 - k).abs() < 1e-6);
        assert!((wave[1] as f64 - wave_shift(&water.ripples, i, 3.0)).abs() < 1e-5);
        assert!((wave[2] as f64 - 2.0 * RIPPLE_WAVES[i].1).abs() < 1e-6);
    }
    assert_eq!(w.to_bytes().len() as u64, WATER_INSTANCE_BYTES);
    // Unfaded, still water: no inverse fade and no waves.
    let still = water_instance(&Water::new((10.0, 10.0)), node, 3.0);
    assert_eq!(still.look[1], 0.0);
    assert_eq!(still.look[3], 0.0);
    assert_eq!(still.waves, [[0.0; 4]; 3]);
}

#[test]
fn water_nodes_batch_as_water_instances_and_draw_nothing_themselves() {
    let mut scene = Scene::new();
    let water = Water::new((50.0, 20.0));
    let world = Visual::Water(water);
    scene.add(Pass::World, None, 0, world, Transform::at(10.0, 30.0));
    let bad = Water {
        strength: 2.0,
        ..water
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Water(bad),
        Transform::IDENTITY,
    );
    // World pass only: the screen pass's water is left out.
    scene.add(Pass::Screen, None, 0, world, Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), |_| None, |_| true, no_text);
    assert!(b.draws.is_empty());
    assert_eq!(b.water_instances.len(), 1);
    assert_eq!(b.stats.skipped, 1);
    let w = b.water_instances[0];
    assert_eq!(w.size, [50.0, 20.0, 0.0, 0.0]);
    // The quad is the water's size through the view.
    assert!((w.affine[0] / w.affine[3] - 50.0 / 20.0).abs() < 1e-6);
    assert_eq!(w.affine[1], 0.0);
    assert_eq!(w.affine[2], 0.0);
}
