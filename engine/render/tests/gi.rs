//! 3b-GI's settings, per-layer ranges and per-node overrides, and which items occlude or emit
//! (`DECISIONS.md`, "3b-GI M2" rows; `docs/design/2d-gi.md`, sections 2.2 and 7).

use engine_render::batch::{Region, Source, batch_gi};
use engine_render::color::Color;
use engine_render::gi::internal::{
    Emission, Role, cascades, domain, domain_view, kind_at, role, validate,
};
use engine_render::gi::{
    Gi, GiDomain, GiLayerKind, GiLayers, GiNode, GiPreset, GiQuality, GiSky, Occlusion,
};
use engine_render::light::{Light, PointLight, Ray};
use engine_render::scene::{
    DrawItem, MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual,
};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (320.0, 180.0);

fn sprite(tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 16.0,
            height: 16.0,
        },
        size: (16.0, 16.0),
        anchor: (0.5, 0.5),
        tint,
    })
}

fn gi(preset: GiPreset) -> Gi {
    Gi {
        preset,
        domains: vec![GiDomain::group(1..=3)],
        bounce: 1.0,
        rim: engine_render::gi::GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    }
}

#[test]
fn presets_carry_the_decided_scales_and_spacings() {
    // `DECISIONS.md`, "3b-GI, the cost spike": Low 1/4, Medium 1/2 with probe spacing 2, High 1/2 with
    // probes 1 apart; Low and High
    // space probes 1 apart; every domain is the view plus 25% each side.
    let q = |scale, spacing| GiQuality {
        scale,
        spacing,
        margin: 0.25,
        rays: 1,
        fix_under: engine_render::gi::GI_FIX_UNDER,
    };
    assert_eq!(GiPreset::Low.quality(), q(0.25, 1));
    assert_eq!(GiPreset::Medium.quality(), q(0.5, 2));
    assert_eq!(GiPreset::High.quality(), q(0.5, 1));
    let custom = q(0.75, 3);
    assert_eq!(GiPreset::Custom(custom).quality(), custom);
}

#[test]
fn gi_elevation_is_checked() {
    use engine_render::gi::{GI_DISC_BUDGET, GI_ELEVATION, GI_RIM, Gi, GiDomain, GiPreset, GiSky};
    let gi = |elevation| Gi {
        preset: GiPreset::Medium,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: GI_RIM,
        disc_budget: GI_DISC_BUDGET,
        elevation,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    };
    assert_eq!(gi(GI_ELEVATION).check(), Ok(()));
    assert!(gi(0.0).check().is_ok() && gi(90.0).check().is_ok());
    for bad in [-1.0, 90.5, f32::NAN] {
        assert!(gi(bad).check().unwrap_err().contains("elevation"), "{bad}");
    }
    for bad in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        let settings = Gi {
            height_scale: bad,
            ..gi(GI_ELEVATION)
        };
        assert!(settings.check().unwrap_err().contains("height"), "{bad}");
    }
}

#[test]
fn settings_are_checked() {
    assert_eq!(gi(GiPreset::Medium).check(), Ok(()));
    let bad = |change: fn(&mut Gi)| {
        let mut g = gi(GiPreset::Medium);
        change(&mut g);
        g.check().is_err()
    };
    assert!(bad(|g| g.bounce = -0.5));
    assert!(bad(|g| g.bounce = f32::NAN));
    assert!(bad(|g| g.domains.clear()), "no domain");
    assert!(bad(
        |g| g.domains = vec![GiDomain::group(1..=3), GiDomain::group(3..=4)]
    ));
    #[allow(clippy::reversed_empty_ranges)]
    {
        assert!(bad(|g| g.domains = vec![GiDomain::group(2..=1)]));
    }
    let custom = |scale, spacing, margin| {
        GiPreset::Custom(GiQuality {
            scale,
            spacing,
            margin,
            rays: 1,
            fix_under: engine_render::gi::GI_FIX_UNDER,
        })
    };
    assert!(gi(custom(0.0, 1, 0.25)).check().is_err(), "scale above 0");
    assert!(gi(custom(4.5, 1, 0.25)).check().is_err(), "scale at most 4");
    assert!(
        gi(custom(1.5, 1, 0.25)).check().is_ok(),
        "above the output is allowed"
    );
    assert!(
        gi(custom(0.5, 0, 0.25)).check().is_err(),
        "spacing at least 1"
    );
    assert!(
        gi(custom(0.5, 1, -0.1)).check().is_err(),
        "margin at least 0"
    );
    assert!(gi(custom(0.5, 1, f32::INFINITY)).check().is_err());
    assert_eq!(gi(custom(0.5, 2, 0.0)).check(), Ok(()));
}

#[test]
fn a_domains_light_changes_when_switched_not_when_moved() {
    // "3b-GI's cost", settle-aware: a domain's emitted light is its emitting instances' colour ×
    // area (a sprite's quad, a mesh's own area through its transform) and its lights' colour;
    // moving them keeps it, switching one changes it by over 1%.
    use engine_render::batch::{Batches, Draw, Instance, LightInstance, Source};
    use engine_render::gi::internal::{gi_light_changed, gi_light_power};
    use engine_render::scene::MeshId;
    let glow = |x: f32, mode: f32, color: [f32; 3]| Instance {
        affine: [4.0, 0.0, 0.0, 2.0, x, 3.0],
        uv: [0.0; 4],
        tint: [1.0, 0.5, 0.25, 1.0],
        fog: [0.0, 0.0, mode, 0.0],
        fog_ramp: [color[0], color[1], color[2], 0.0],
        light: [0.0; 4],
        sway: [0.0; 4],
        motion: [0.0; 6],
        gloss: [0.0; 2],
    };
    let one = |source: Source, instance: Instance| Batches {
        instances: vec![instance],
        draws: vec![Draw {
            source,
            instances: 0..1,
        }],
        ..Default::default()
    };
    let sprite = |instance| one(Source::Page(0), instance);
    let none = |_: MeshId| None;
    let lamp = |x: f32, on: f32| LightInstance {
        center: [x, 0.0],
        radius: 40.0,
        core: 4.0,
        color: [2.0 * on, 1.0 * on, 0.5 * on, 0.0],
        cone: [0.0, 0.0, -2.0, -1.0],
    };
    // A mode-2 emitter: area 8 × (1 + 2 + 3); art (mode 1) takes its tint; plain art gives nothing.
    let power = |b: &Batches| gi_light_power(b, none, &[]);
    assert_eq!(power(&sprite(glow(0.0, 2.0, [1.0, 2.0, 3.0]))), 48.0);
    assert_eq!(power(&sprite(glow(0.0, 1.0, [0.0; 3]))), 14.0);
    assert_eq!(power(&sprite(glow(0.0, 0.0, [9.0; 3]))), 0.0);
    // Injected art (mode 3): its strength × its tint.
    assert_eq!(power(&sprite(glow(0.0, 3.0, [0.5, 0.0, 0.0]))), 7.0);
    // A mesh: its own area (here 10) × its transform's, 8.
    let mesh = one(
        Source::Mesh {
            mesh: MeshId(3),
            bucket: 0,
        },
        glow(0.0, 2.0, [1.0, 2.0, 3.0]),
    );
    assert_eq!(gi_light_power(&mesh, |_| Some(10.0), &[]), 480.0);
    let at = |x: f32, on: f32| {
        gi_light_power(&sprite(glow(x, 2.0, [1.0, 1.0, 1.0])), none, &[lamp(x, on)])
    };
    assert!(!gi_light_changed(at(0.0, 1.0), at(25.0, 1.0)), "moved");
    assert!(gi_light_changed(at(0.0, 1.0), at(0.0, 0.0)), "switched off");
    assert!(gi_light_changed(at(0.0, 0.0), at(0.0, 1.0)), "switched on");
    assert!(!gi_light_changed(100.0, 100.5) && gi_light_changed(100.0, 101.5));
}

#[test]
fn a_group_can_skip_its_cascades_when_only_faint_art_reaches_it() {
    // "3b-GI's cost": a per-group threshold, replaced when set again, checked like the rest.
    let d = GiDomain::group(0..=1)
        .inject_at(1, 0, 1.0, 40.0)
        .skip_faint(0, 0.1)
        .skip_faint(0, 0.05);
    assert_eq!(d.skips, vec![(0, 0.05)]);
    assert_eq!(d.skip_below(0), Some(0.05));
    assert_eq!(d.skip_below(1), None);
    let with = |d: GiDomain| Gi {
        domains: vec![d],
        ..gi(GiPreset::High)
    };
    assert_eq!(with(d).check(), Ok(()));
    for bad in [
        GiDomain::group(0..=1).skip_faint(2, 0.05),
        GiDomain::group(0..=1).skip_faint(0, -0.1),
        GiDomain::group(0..=1).skip_faint(0, f32::NAN),
    ] {
        assert!(with(bad.clone()).check().is_err(), "{bad:?}");
    }
}

#[test]
fn a_groups_domain_can_run_below_the_games_preset() {
    // "3b-GI's cost": a cap makes a group's own domain no finer than a preset, knob by knob, and
    // keeps the game's margin; other groups run at the game's quality.
    let d = GiDomain::group(0..=2).at_most(0, GiPreset::Low);
    let high = GiPreset::High.quality();
    let low = GiPreset::Low.quality();
    let capped = d.quality(0, high);
    assert_eq!(capped.scale, low.scale.min(high.scale));
    assert_eq!(capped.spacing, low.spacing.max(high.spacing));
    assert_eq!(capped.rays, 1);
    assert_eq!(capped.margin, high.margin);
    assert_eq!(d.quality(1, high), high, "uncapped groups take the game's");
    // A cap never raises a coarser game quality.
    assert_eq!(d.quality(0, low), low);
    let medium_under_high = GiDomain::group(0..=1)
        .at_most(1, GiPreset::Medium)
        .quality(1, high);
    assert_eq!(
        (medium_under_high.scale, medium_under_high.spacing),
        (0.5, 2)
    );
    // Capping a group again replaces its cap.
    let again = GiDomain::group(0..=1)
        .at_most(1, GiPreset::Low)
        .at_most(1, GiPreset::Medium);
    assert_eq!(again.caps, vec![(1, GiPreset::Medium)]);
    let with = |d: GiDomain| Gi {
        domains: vec![d],
        ..gi(GiPreset::High)
    };
    assert_eq!(with(d).check(), Ok(()));
    for bad in [
        GiDomain::group(0..=1).at_most(2, GiPreset::Low),
        GiDomain::group(0..=1).at_most(0, GiPreset::Auto),
        GiDomain::group(0..=1).at_most(
            0,
            GiPreset::Custom(GiQuality {
                scale: 0.0,
                ..GiPreset::Low.quality()
            }),
        ),
    ] {
        assert!(with(bad.clone()).check().is_err(), "{bad:?}");
    }
}

#[test]
fn light_crosses_groups_only_within_a_domain() {
    // M11 (`DECISIONS.md`, "3b-GI M11, light across layer groups"): a domain's groups each alone by
    // default, or with injections between two of its own groups at a finite strength of at least 0,
    // across a finite gap of at least 0 (D with depth).
    let plain = GiDomain::group(0..=2);
    assert!(plain.injections.is_empty());
    assert!(plain.has(0) && plain.has(2) && !plain.has(3));
    let with = |d: GiDomain| Gi {
        domains: vec![d],
        ..gi(GiPreset::Medium)
    };
    let d = GiDomain::group(0..=2).inject(1, 0, 0.25).inject(1, 2, 0.0);
    assert_eq!(d.injections.len(), 2);
    assert_eq!(
        (
            d.injections[0].from,
            d.injections[0].to,
            d.injections[0].strength
        ),
        (1, 0, 0.25)
    );
    // On the plane unless a gap is given (D with depth).
    assert_eq!(d.injections[0].gap, 0.0);
    // Art on the plane takes the lights' strength unless set apart, on the last injection only
    // ("3b-GI M11, an injection's art strength"); with no injection, setting it does nothing.
    assert_eq!(d.injections[0].art, 0.25);
    let apart = GiDomain::group(0..=2)
        .inject_at(1, 0, 0.9, 40.0)
        .inject(1, 2, 0.5)
        .art(0.02);
    assert_eq!(
        (apart.injections[0].strength, apart.injections[0].art),
        (0.9, 0.9)
    );
    assert_eq!(
        (apart.injections[1].strength, apart.injections[1].art),
        (0.5, 0.02)
    );
    assert_eq!(with(apart).check(), Ok(()));
    assert_eq!(GiDomain::group(0..=2).art(0.3), GiDomain::group(0..=2));
    let deep = GiDomain::group(0..=2).inject_at(1, 0, 1.0, 59.0);
    assert_eq!(deep.injections[0].gap, 59.0);
    assert_eq!(with(deep).check(), Ok(()));
    assert_eq!(with(d).check(), Ok(()));
    for bad in [
        GiDomain::group(0..=2).inject(1, 3, 1.0),
        GiDomain::group(0..=2).inject(4, 0, 1.0),
        GiDomain::group(0..=2).inject(1, 1, 1.0),
        GiDomain::group(0..=2).inject(1, 0, -0.5),
        GiDomain::group(0..=2).inject(1, 0, f32::NAN),
        GiDomain::group(0..=2).inject_at(1, 0, 1.0, -2.0),
        GiDomain::group(0..=2).inject_at(1, 0, 1.0, f32::INFINITY),
        GiDomain::group(0..=2).inject(1, 0, 1.0).art(-0.1),
        GiDomain::group(0..=2).inject(1, 0, 1.0).art(f32::NAN),
    ] {
        assert!(with(bad.clone()).check().is_err(), "{bad:?}");
    }
}

#[test]
fn light_crossing_groups_lands_where_it_appears_on_screen() {
    // M11: one group's world into another's through their views, so a point keeps its place on
    // screen. A playfield view and a background at parallax 0.5 (half the shift).
    use engine_render::gi::internal::gi_across;
    use engine_render::transform::Affine;
    let playfield = Affine {
        m: [2.0, 0.0, 0.0, 2.0, -100.0, -60.0],
    };
    let background = Affine {
        m: [2.0, 0.0, 0.0, 2.0, -50.0, -30.0],
    };
    let across = gi_across(playfield, background);
    for p in [(0.0, 0.0), (30.0, -12.5), (120.0, 64.0)] {
        let q = across.apply(p);
        let (a, b) = (playfield.apply(p), background.apply(q));
        assert!(
            (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9,
            "{p:?}: {a:?} {b:?}"
        );
    }
    assert_eq!(gi_across(playfield, playfield), Affine::IDENTITY);
}

#[test]
fn injected_light_is_only_what_emits_at_its_strength() {
    // M11's option D: a group's emitters and lights into another's domain, scaled, occluding
    // nothing: emitting art in mode 3 with its strength in fog_ramp.x, an emitter node's color
    // scaled, a point light's color scaled; plain art and dust rays left out.
    use engine_render::batch::batch_gi_injected;
    let mut scene = Scene::default();
    scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::WHITE),
        Transform::at(0.0, 0.0),
    );
    scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::linear(1.0, 0.5, 0.2, 0.0)),
        Transform::at(10.0, 0.0),
    );
    let lava = scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::WHITE),
        Transform::at(20.0, 0.0),
    );
    scene
        .set_gi(
            lava,
            Some(GiNode::emitter(Color::linear(2.0, 1.0, 0.5, 1.0))),
        )
        .unwrap();
    let lamp = PointLight::new(Color::linear(4.0, 2.0, 1.0, 1.0), 50.0, 10.0);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(lamp)),
        Transform::at(30.0, 0.0),
    );
    let ray = Ray {
        density: 0.3,
        ..Ray::new(40.0, 8.0, Color::linear(2.0, 1.5, 1.0, 1.0))
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Ray(ray)),
        Transform::at(40.0, 0.0),
    );
    let frame = scene.frame(1.0, VIEWPORT);
    let view = engine_render::transform::Affine::IDENTITY;
    let b = batch_gi_injected(
        &frame.world,
        view,
        0.0,
        region,
        |_| true,
        |_, _| None,
        0.5,
        0.5,
    );
    // The glow (mode 3, strength 0.5) and the emitter node (its color halved), nothing occluding.
    assert_eq!(b.instances.len(), 2);
    assert_eq!(b.instances[0].fog, [0.0, 0.0, 3.0, 0.0]);
    assert_eq!(b.instances[0].fog_ramp[0], 0.5);
    assert_eq!(b.instances[1].fog, [0.0, 0.0, 2.0, 0.0]);
    assert_eq!(b.instances[1].fog_ramp[..3], [1.0, 0.5, 0.25]);
    // The point light halved; no ray.
    assert_eq!(b.gi_lights.len(), 1);
    assert_eq!(b.gi_lights[0].color[..3], [2.0, 1.0, 0.5]);
    assert!(b.ray_instances.is_empty());
}

#[test]
fn injected_art_and_lights_take_their_own_strengths() {
    // "3b-GI M11, an injection's art strength": what draws on the other group's plane (emitting
    // art, an emitter node) at the art strength; a point light at the lights' strength.
    use engine_render::batch::batch_gi_injected;
    let mut scene = Scene::default();
    scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::linear(1.0, 0.5, 0.2, 0.0)),
        Transform::at(0.0, 0.0),
    );
    let lava = scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::WHITE),
        Transform::at(20.0, 0.0),
    );
    scene
        .set_gi(
            lava,
            Some(GiNode::emitter(Color::linear(2.0, 1.0, 0.5, 1.0))),
        )
        .unwrap();
    let lamp = PointLight::new(Color::linear(4.0, 2.0, 1.0, 1.0), 50.0, 10.0);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(lamp)),
        Transform::at(30.0, 0.0),
    );
    let frame = scene.frame(1.0, VIEWPORT);
    let view = engine_render::transform::Affine::IDENTITY;
    let b = batch_gi_injected(
        &frame.world,
        view,
        0.0,
        region,
        |_| true,
        |_, _| None,
        0.75,
        0.25,
    );
    assert_eq!(b.instances.len(), 2);
    assert_eq!(b.instances[0].fog, [0.0, 0.0, 3.0, 0.0]);
    assert_eq!(b.instances[0].fog_ramp[0], 0.25);
    assert_eq!(b.instances[1].fog, [0.0, 0.0, 2.0, 0.0]);
    assert_eq!(b.instances[1].fog_ramp[..3], [0.5, 0.25, 0.125]);
    assert_eq!(b.gi_lights.len(), 1);
    assert_eq!(b.gi_lights[0].color[..3], [3.0, 1.5, 0.75]);
}

#[test]
fn nodes_are_checked() {
    let ok = [
        GiNode::occluder(Occlusion::Binary { threshold: 0.5 }),
        GiNode::occluder(Occlusion::Transmittance),
        GiNode::emitter(Color::linear(4.0, 1.2, 0.2, 1.0)),
        GiNode::none(),
        GiNode::occluder(Occlusion::Binary { threshold: 1.0 })
            .albedo(Color::linear(0.6, 0.8, 1.0, 1.0))
            .height(48.0),
    ];
    for node in ok {
        assert_eq!(node.check(), Ok(()), "{node:?}");
    }
    let bad = [
        GiNode::occluder(Occlusion::Binary { threshold: 0.0 }),
        GiNode::occluder(Occlusion::Binary { threshold: 1.5 }),
        GiNode::occluder(Occlusion::Binary {
            threshold: f32::NAN,
        }),
        GiNode::emitter(Color::linear(-1.0, 0.0, 0.0, 1.0)),
        GiNode::emitter(Color::linear(f32::INFINITY, 0.0, 0.0, 1.0)),
        GiNode::none().albedo(Color::linear(1.5, 0.5, 0.5, 1.0)),
        GiNode::none().albedo(Color::linear(-0.1, 0.5, 0.5, 1.0)),
        GiNode::none().height(f32::NAN),
    ];
    for node in bad {
        assert!(node.check().is_err(), "{node:?}");
    }
    assert_eq!(GiNode::none().height(48.0).height, Some(48.0));
    // M10: no height set is none, which a height-aware domain reads as full height.
    assert_eq!(GiNode::none().height, None);
}

#[test]
fn domains_are_flat_unless_they_ask_for_heights() {
    // M10 (`DECISIONS.md`, "3b-GI M10, height-aware occlusion"): opt-in per domain.
    use engine_render::gi::GiHeights;
    assert_eq!(GiDomain::group(0..=1).heights, GiHeights::Flat);
    assert_eq!(GiHeights::default(), GiHeights::Flat);
    let march = GiDomain::group(0..=1).heights(GiHeights::March);
    assert_eq!(
        (march.first, march.last, march.heights),
        (0, 1, GiHeights::March)
    );
    // Natively as set; on the web flat, for now.
    let built = if cfg!(target_arch = "wasm32") {
        GiHeights::Flat
    } else {
        GiHeights::March
    };
    assert_eq!(GiHeights::March.built(), built);
    assert_eq!(GiHeights::Flat.built(), GiHeights::Flat);
}

#[test]
fn layer_ranges_sort_and_refuse_overlaps() {
    let ranges = validate(&[
        GiLayers::none(10..=12),
        GiLayers::emissive_only(-3..=-1),
        GiLayers::occluding(0..=4),
    ])
    .unwrap();
    let firsts: Vec<i32> = ranges.iter().map(|r| r.first).collect();
    assert_eq!(firsts, vec![-3, 0, 10]);
    assert!(validate(&[GiLayers::none(0..=4), GiLayers::occluding(4..=6)]).is_err());
    #[allow(clippy::reversed_empty_ranges)]
    {
        assert!(validate(&[GiLayers::none(5..=4)]).is_err());
    }
    // Layers no range covers occlude (`DECISIONS.md`, "3b-GI M2").
    assert_eq!(kind_at(&ranges, 7), GiLayerKind::Occluding);
    assert_eq!(kind_at(&ranges, -2), GiLayerKind::EmissiveOnly);
    assert_eq!(kind_at(&ranges, 12), GiLayerKind::None);
    assert_eq!(kind_at(&ranges, 2), GiLayerKind::Occluding);
}

/// A world item on `layer` drawing `visual`, with `gi` as its node's override.
fn item(scene: &mut Scene, layer: i32, visual: Visual, gi: Option<GiNode>) -> DrawItem {
    let handle = scene.add(Pass::World, None, layer, visual, Transform::IDENTITY);
    scene.set_gi(handle, gi).unwrap();
    let frame = scene.frame(1.0, VIEWPORT);
    let found = frame.world.items.iter().find(|i| i.node == handle).cloned();
    scene.remove(handle);
    found.unwrap()
}

const DEFAULT: Occlusion = Occlusion::Binary { threshold: 0.5 };

#[test]
fn a_medium_is_a_transmittance_node_that_scatters_its_color() {
    // `DECISIONS.md`, "3b-GI M9, participating media": smoke, mist or dust whose coverage is its
    // density.
    let mist = Color::linear(0.7, 0.8, 0.9, 1.0);
    let node = GiNode::medium(mist);
    assert_eq!(
        node,
        GiNode::occluder(Occlusion::Transmittance).albedo(mist)
    );
    assert!(node.check().is_ok());
}

#[test]
fn a_domains_fog_is_the_densest_on_the_layers_that_occlude() {
    // `DECISIONS.md`, "3b-GI M9, participating media", fog as a medium.
    use engine_render::fog::{Fog, FogRange};
    use engine_render::gi::internal::domain_fog;
    let fog = |density: f64| Fog {
        densities: (density, density),
        ..Fog::flat(Color::linear(0.4, 0.5, 0.6, 1.0), 0.1)
    };
    // No fog, or fog without density: none.
    assert_eq!(domain_fog(&[], &[], -5..=5), None);
    assert_eq!(
        domain_fog(
            &[FogRange::new(-5..=5, Fog::flat(Color::WHITE, 0.5))],
            &[],
            -5..=5
        ),
        None
    );
    // The densest of the group's layers, every layer occluding by default.
    let ranges = [
        FogRange::new(-5..=-1, fog(0.01)),
        FogRange::new(0..=3, fog(0.04)),
        FogRange::new(4..=9, fog(0.09)),
    ];
    assert_eq!(domain_fog(&ranges, &[], -5..=5), Some(fog(0.09)));
    assert_eq!(
        domain_fog(&ranges, &[], -5..=3),
        Some(fog(0.04)),
        "the group's layers only"
    );
    // Layers that don't occlude don't count.
    let gi_layers = [GiLayers::none(4..=9), GiLayers::emissive_only(1..=3)];
    assert_eq!(
        domain_fog(&ranges, &gi_layers, -5..=9),
        Some(fog(0.04)),
        "layer 0 occludes"
    );
    let gi_layers = [GiLayers::none(0..=9)];
    assert_eq!(domain_fog(&ranges, &gi_layers, -5..=9), Some(fog(0.01)));
    // A ramp across layers peaks at an end of the occluding run, here layer 6 of 0..=10.
    let ramp = FogRange {
        layers: 0..=10,
        near: fog(0.1),
        far: fog(0.0),
    };
    let gi_layers = [GiLayers::none(7..=10)];
    let got = domain_fog(&[ramp], &gi_layers, 0..=10).unwrap();
    assert!((got.densities.0 - 0.06).abs() < 1e-9, "{got:?}");
}

#[test]
fn a_domains_fog_taps_put_its_heights_in_rows_and_tint_when_coloured() {
    use engine_render::fog::Fog;
    use engine_render::gi::internal::{Domain, medium_taps, medium_tints};
    let d = Domain {
        origin: (-100.0, -40.0),
        texel: 2.0,
        size: (200, 100),
    };
    assert_eq!(medium_taps(None, d), [[0.0; 4]; 2]);
    let fog = Fog {
        heights: (0.0, 60.0),
        densities: (0.01, 0.05),
        ..Fog::flat(Color::linear(0.25, 0.5, 2.0, 1.0), 0.0)
    };
    assert_eq!(
        medium_taps(Some(fog), d),
        [[20.0, 50.0, 0.01, 0.05], [0.25, 0.5, 1.0, 1.0]],
        "rows from the domain's corner; the color an albedo, at most 1"
    );
    assert!(medium_tints(Color::linear(0.25, 0.5, 1.0, 1.0)));
    assert!(!medium_tints(Color::linear(0.5, 0.5, 0.5, 1.0)));
    assert!(!medium_tints(Color::BLACK));
}

#[test]
fn a_glowing_node_emits_its_glow_color_unless_its_gi_says_otherwise() {
    // `DECISIONS.md`, "3b-GI M8, shared distance-field effects": a node's glow lights what's
    // around it, as an emitter node's color does.
    use engine_render::halo::Glow;
    let mut scene = Scene::default();
    let ranges = validate(&[
        GiLayers::occluding(0..=0),
        GiLayers::emissive_only(1..=1),
        GiLayers::none(2..=2),
    ])
    .unwrap();
    let gold = Color::linear(1.0, 0.7, 0.1, 1.0);
    let lava = Color::linear(4.0, 1.2, 0.2, 1.0);
    let glowing = |scene: &mut Scene, layer: i32, gi: Option<GiNode>| {
        let handle = scene.add(
            Pass::World,
            None,
            layer,
            sprite(Color::WHITE),
            Transform::IDENTITY,
        );
        scene.set_gi(handle, gi).unwrap();
        scene.set_glow(handle, Some(Glow::new(gold, 8.0))).unwrap();
        let frame = scene.frame(1.0, VIEWPORT);
        let found = frame.world.items.iter().find(|i| i.node == handle).cloned();
        scene.remove(handle);
        role(&found.unwrap(), &ranges)
    };
    let both = |occludes| Role {
        occludes,
        emits: Some(Emission::Color(gold)),
        albedo: None,
        height: None,
    };
    assert_eq!(
        glowing(&mut scene, 0, None),
        both(Some(DEFAULT)),
        "occluding"
    );
    assert_eq!(glowing(&mut scene, 1, None), both(None), "emissive only");
    assert_eq!(glowing(&mut scene, 2, None), both(None), "a none layer");
    assert_eq!(
        glowing(&mut scene, 0, Some(GiNode::none())),
        Role::NONE,
        "a node out of GI"
    );
    let emitter = glowing(&mut scene, 0, Some(GiNode::emitter(lava)));
    assert_eq!(
        emitter.emits,
        Some(Emission::Color(lava)),
        "its own color wins"
    );
    let occluder = glowing(
        &mut scene,
        2,
        Some(GiNode::occluder(Occlusion::Transmittance)),
    );
    assert_eq!(
        occluder,
        both(Some(Occlusion::Transmittance)),
        "an occluder override"
    );
}

#[test]
fn each_item_occludes_and_emits_by_the_decided_rules() {
    let mut scene = Scene::default();
    let ranges = validate(&[
        GiLayers::occluding(0..=0),
        GiLayers::emissive_only(1..=1),
        GiLayers::none(2..=2),
    ])
    .unwrap();
    let white = sprite(Color::WHITE);
    let glow = sprite(Color::glow(1.0, 0.6, 0.2));
    let lava = Color::linear(4.0, 1.2, 0.2, 1.0);
    let mesh = Visual::Mesh {
        mesh: MeshId(0),
        tint: Color::WHITE,
    };
    let text = Visual::Text {
        text: TextId(0),
        tint: Color::WHITE,
    };
    let occludes = |o| Role {
        occludes: Some(o),
        emits: None,
        albedo: None,
        height: None,
    };
    let emits = |e| Role {
        occludes: None,
        emits: Some(e),
        albedo: None,
        height: None,
    };
    let cases: Vec<(&str, i32, Visual, Option<GiNode>, Role)> = vec![
        // Sprites and meshes occlude on occluding and uncovered layers, by the binary rule.
        ("sprite, occluding", 0, white, None, occludes(DEFAULT)),
        ("sprite, uncovered", 7, white, None, occludes(DEFAULT)),
        ("mesh, occluding", 0, mesh, None, occludes(DEFAULT)),
        ("sprite, emissive only", 1, white, None, Role::NONE),
        ("sprite, none", 2, white, None, Role::NONE),
        // Glows never occlude, and emit what they draw where the layer emits.
        ("glow, occluding", 0, glow, None, emits(Emission::Art)),
        ("glow, emissive only", 1, glow, None, emits(Emission::Art)),
        ("glow, none", 2, glow, None, Role::NONE),
        // Text never occludes or emits, unless overridden.
        ("text", 0, text, None, Role::NONE),
        (
            "text, overridden",
            0,
            text,
            Some(GiNode::occluder(Occlusion::Transmittance)),
            occludes(Occlusion::Transmittance),
        ),
        // Emitter nodes emit their color, and occlude by their layer's rule.
        (
            "emitter, occluding",
            0,
            white,
            Some(GiNode::emitter(lava)),
            Role {
                occludes: Some(DEFAULT),
                emits: Some(Emission::Color(lava)),
                albedo: None,
                height: None,
            },
        ),
        // M10: an override's height comes with its role.
        (
            "emitter with a height",
            0,
            white,
            Some(GiNode::emitter(lava).height(24.0)),
            Role {
                occludes: Some(DEFAULT),
                emits: Some(Emission::Color(lava)),
                albedo: None,
                height: Some(24.0),
            },
        ),
        (
            "emitter, emissive only",
            1,
            white,
            Some(GiNode::emitter(lava)),
            emits(Emission::Color(lava)),
        ),
        (
            "emitter, none",
            2,
            white,
            Some(GiNode::emitter(lava)),
            emits(Emission::Color(lava)),
        ),
        // Occluder overrides win over the layer, with their own rule and albedo.
        (
            "occluder on a none layer",
            2,
            white,
            Some(
                GiNode::occluder(Occlusion::Binary { threshold: 0.25 })
                    .albedo(Color::linear(0.2, 0.4, 0.6, 1.0)),
            ),
            Role {
                occludes: Some(Occlusion::Binary { threshold: 0.25 }),
                emits: None,
                albedo: Some(Color::linear(0.2, 0.4, 0.6, 1.0)),
                height: None,
            },
        ),
        ("none override", 0, white, Some(GiNode::none()), Role::NONE),
        // M10: with a height it still receives at it.
        (
            "none with a height",
            0,
            white,
            Some(GiNode::none().height(6.0)),
            Role {
                height: Some(6.0),
                ..Role::NONE
            },
        ),
    ];
    for (what, layer, visual, node, want) in cases {
        let it = item(&mut scene, layer, visual, node);
        assert_eq!(it.gi, node, "{what}: the item carries its node's override");
        assert_eq!(role(&it, &ranges), want, "{what}");
    }
    // Lights and rays never occlude or emit here, overrides or not (3b lights become emitters
    // in M3); groups draw nothing, so they never become items.
    let light = Visual::Light(Light::Point(PointLight::new(Color::WHITE, 30.0, 10.0)));
    let ray = Visual::Ray(Ray::new(40.0, 4.0, Color::WHITE));
    for visual in [light, ray] {
        for node in [None, Some(GiNode::occluder(DEFAULT))] {
            let it = item(&mut scene, 0, visual, node);
            assert_eq!(role(&it, &ranges), Role::NONE, "{visual:?}");
        }
    }
    let group = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    let frame = scene.frame(1.0, VIEWPORT);
    assert!(frame.world.items.iter().all(|i| i.node != group));
}

#[test]
fn the_scene_keeps_gi_ranges_and_overrides() {
    let mut scene = Scene::default();
    let handle = scene.add(
        Pass::World,
        None,
        0,
        sprite(Color::WHITE),
        Transform::IDENTITY,
    );
    // A bad override is refused and changes nothing; a stale handle is Ok(false).
    assert!(
        scene
            .set_gi(handle, Some(GiNode::none().height(f32::NAN)))
            .is_err()
    );
    assert_eq!(scene.frame(1.0, VIEWPORT).world.items[0].gi, None);
    let rock = GiNode::occluder(Occlusion::Transmittance);
    assert_eq!(scene.set_gi(handle, Some(rock)), Ok(true));
    assert_eq!(scene.frame(1.0, VIEWPORT).world.items[0].gi, Some(rock));
    assert_eq!(scene.set_gi(handle, None), Ok(true), "None clears it");
    assert_eq!(scene.frame(1.0, VIEWPORT).world.items[0].gi, None);
    scene.remove(handle);
    assert_eq!(scene.set_gi(handle, Some(rock)), Ok(false));
    // Ranges: sorted into the world pass's frame (none in the screen pass); a bad set is
    // refused and leaves them as they were.
    let ranges = vec![GiLayers::none(5..=6), GiLayers::emissive_only(1..=2)];
    scene.set_gi_layers(ranges.clone()).unwrap();
    let frame = scene.frame(1.0, VIEWPORT);
    assert_eq!(frame.world.gi_layers, validate(&ranges).unwrap());
    assert_eq!(scene.gi_layers(), &frame.world.gi_layers[..]);
    assert!(frame.screen.gi_layers.is_empty());
    let overlapping = vec![GiLayers::none(0..=3), GiLayers::none(3..=4)];
    assert!(scene.set_gi_layers(overlapping).is_err());
    assert_eq!(scene.gi_layers(), &validate(&ranges).unwrap()[..]);
}

#[test]
fn a_domain_covers_the_view_and_margin_on_whole_texels() {
    // `DECISIONS.md`, "3b-GI M2": the view plus 25% each side, the origin on whole GI texels,
    // the texel 1 / (zoom × pixels per logical pixel × scale) world units with the zoom rounded
    // to a power of two (design 4.2).
    let medium = GiPreset::Medium.quality();
    let at = |center, zoom| View::new(center, zoom);
    let d = domain(at((0.0, 0.0), 1.0), (320.0, 180.0), 1.0, medium);
    assert_eq!(d.texel, 2.0);
    assert_eq!(
        d.origin,
        (-240.0, -135.0 - 1.0),
        "snapped down to whole texels"
    );
    assert_eq!(d.size, (241, 136));
    // HiDPI halves the texel; full scale halves it again.
    assert_eq!(
        domain(at((0.0, 0.0), 1.0), (320.0, 180.0), 2.0, medium).texel,
        1.0
    );
    let full = GiQuality {
        scale: 1.0,
        spacing: 1,
        margin: 0.25,
        rays: 1,
        fix_under: engine_render::gi::GI_FIX_UNDER,
    };
    assert_eq!(
        domain(at((0.0, 0.0), 1.0), (320.0, 180.0), 2.0, full).texel,
        0.5
    );
    // Zooms rounding to the same power of two keep the texel: the grid doesn't move.
    for zoom in [0.75, 1.1, 1.4] {
        assert_eq!(
            domain(at((0.0, 0.0), zoom), (320.0, 180.0), 1.0, medium).texel,
            2.0
        );
    }
    assert_eq!(
        domain(at((0.0, 0.0), 1.5), (320.0, 180.0), 1.0, medium).texel,
        1.0
    );
    assert_eq!(
        domain(at((0.0, 0.0), 0.7), (320.0, 180.0), 1.0, medium).texel,
        4.0
    );
    // Panning by any amount keeps the grid world-anchored and the view plus margin covered.
    for (k, x) in [0.3, 1.7, 13.25, -101.9].into_iter().enumerate() {
        let zoom = [1.0, 1.25, 0.8, 1.0][k];
        let d = domain(at((x, x * 0.5), zoom), (320.0, 180.0), 1.0, medium);
        for axis in 0..2 {
            let (origin, size) = ([d.origin.0, d.origin.1][axis], [d.size.0, d.size.1][axis]);
            let cells = origin / d.texel;
            assert_eq!(cells, cells.round(), "{x}: on whole texels");
            let (center, half) = ([x, x * 0.5][axis], [160.0, 90.0][axis] / zoom);
            assert!(
                origin <= center - 1.5 * half + 1e-9,
                "{x}: covers the start"
            );
            assert!(
                origin + size as f64 * d.texel >= center + 1.5 * half - 1e-9,
                "covers the end"
            );
            assert!(
                size as f64 * d.texel <= 3.0 * half + 2.0 * d.texel,
                "no more than a texel spare"
            );
        }
    }
}

/// A sprite of 64×64 art texels drawn `size` world units wide, at `tint`.
fn art(size: f64, tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 64.0,
            y: 0.0,
            width: 64.0,
            height: 64.0,
        },
        size: (size, size),
        anchor: (0.0, 0.0),
        tint,
    })
}

fn region(_: TextureId) -> Option<Region> {
    Some(Region {
        page: 0,
        origin: (0.0, 0.0),
        page_size: (256.0, 256.0),
        normal: false,
        height: false,
        nearest: false,
    })
}

#[test]
fn gi_batches_carry_each_item_in_domain_texels_with_its_role() {
    // `DECISIONS.md`, "3b-GI M2, part (b) plan": only items with a role, mapped into the
    // domain's texels; the fog, fog-ramp and light fields carry the role (GI items take no fog
    // or ambient): fog = [occlusion (0 none, 1 binary, 2 transmittance), threshold, emission
    // (0 none, 1 what it draws, 2 a color), 1 if albedo is overridden]; fog_ramp = [emission
    // color, mip level]; light = [albedo, 0].
    let mut scene = Scene::default();
    scene.set_gi_layers(vec![GiLayers::none(5..=5)]).unwrap();
    let place = |x, y| Transform {
        translation: (x, y),
        ..Transform::IDENTITY
    };
    let rock = scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::WHITE),
        place(10.0, 20.0),
    );
    let lava = scene.add(
        Pass::World,
        None,
        1,
        art(8.0, Color::WHITE),
        place(0.0, 0.0),
    );
    let lava_color = Color::linear(4.0, 1.2, 0.2, 1.0);
    scene
        .set_gi(lava, Some(GiNode::emitter(lava_color)))
        .unwrap();
    let glass = scene.add(
        Pass::World,
        None,
        2,
        art(16.0, Color::WHITE),
        place(0.0, 0.0),
    );
    let tinted = Color::linear(0.6, 0.8, 1.0, 1.0);
    let pane = GiNode::occluder(Occlusion::Transmittance).albedo(tinted);
    scene.set_gi(glass, Some(pane)).unwrap();
    let _glow = scene.add(
        Pass::World,
        None,
        3,
        art(8.0, Color::glow(1.0, 0.5, 0.0)),
        place(0.0, 0.0),
    );
    let light = Visual::Light(Light::Point(PointLight::new(Color::WHITE, 30.0, 10.0)));
    let _lamp = scene.add(Pass::World, None, 4, light, place(0.0, 0.0));
    let _hidden = scene.add(
        Pass::World,
        None,
        5,
        art(8.0, Color::WHITE),
        place(0.0, 0.0),
    );
    let frame = scene.frame(1.0, VIEWPORT);
    let d = domain(
        View::new((0.0, 0.0), 1.0),
        VIEWPORT,
        1.0,
        GiPreset::Medium.quality(),
    );
    assert_eq!(d.texel, 2.0);
    let b = batch_gi(
        &frame.world,
        domain_view(&d),
        0.0,
        region,
        |_| true,
        |_, _| None,
    );
    // The lamp (a light) and the sprite on the none layer are left out, in draw order.
    assert_eq!(b.instances.len(), 4);
    assert!(b.light_draws.is_empty() && b.light_instances.is_empty());
    assert!(b.draws.iter().all(|d| d.source == Source::Page(0)));
    let [rock_i, lava_i, glass_i, glow_i] = [0, 1, 2, 3].map(|k| b.instances[k]);
    // The rock: 8 world units = 4 texels wide, its corner at (10, 20) - origin, over 2.
    let (ox, oy) = d.origin;
    let corner = [((10.0 - ox) / 2.0) as f32, ((20.0 - oy) / 2.0) as f32];
    assert_eq!(rock_i.affine, [4.0, 0.0, 0.0, 4.0, corner[0], corner[1]]);
    // 64 art texels over 4 GI texels: 16 a texel, mip level 4.
    assert_eq!(rock_i.fog, [1.0, 0.5, 0.0, 0.0]);
    assert_eq!(rock_i.fog_ramp, [0.0, 0.0, 0.0, 4.0]);
    // No albedo override; light.w is its height, -1 for none (M10).
    assert_eq!(rock_i.light, [0.0, 0.0, 0.0, -1.0]);
    assert_eq!(rock_i.motion, [0.0; 6], "GI items don't move");
    // Lava emits its color and occludes by its layer's rule.
    assert_eq!(lava_i.fog, [1.0, 0.5, 2.0, 0.0]);
    assert_eq!(lava_i.fog_ramp, [4.0, 1.2, 0.2, 4.0]);
    // Glass: transmittance, its albedo overridden; 16 units = 8 texels, level 3.
    assert_eq!(glass_i.fog, [2.0, 0.0, 0.0, 1.0]);
    assert_eq!(glass_i.fog_ramp, [0.0, 0.0, 0.0, 3.0]);
    assert_eq!(glass_i.light, [0.6, 0.8, 1.0, -1.0]);
    // The glow emits what it draws and never occludes.
    assert_eq!(glow_i.fog, [0.0, 0.0, 1.0, 0.0]);
    let _ = rock;
}

#[test]
fn gi_batches_keep_sway_and_draw_overridden_text() {
    // Swaying sprites draw as they sway; text takes part only with an override, through its
    // glyphs (`DECISIONS.md`, "3b-GI M2, part (b) plan").
    use engine_render::sway::Sway;
    let mut scene = Scene::default();
    let grass = scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::WHITE),
        Transform::IDENTITY,
    );
    scene
        .set_sway(grass, Some(Sway::new(4.0, 1.0, 64.0)))
        .unwrap();
    let text = Visual::Text {
        text: TextId(0),
        tint: Color::WHITE,
    };
    let _label = scene.add(Pass::World, None, 0, text, Transform::IDENTITY);
    let sign = scene.add(Pass::World, None, 0, text, Transform::IDENTITY);
    scene
        .set_gi(
            sign,
            Some(GiNode::occluder(Occlusion::Binary { threshold: 0.5 })),
        )
        .unwrap();
    let frame = scene.frame(1.0, VIEWPORT);
    let d = domain(
        View::new((0.0, 0.0), 1.0),
        VIEWPORT,
        1.0,
        GiPreset::Medium.quality(),
    );
    let layout = common_layout();
    let b = batch_gi(
        &frame.world,
        domain_view(&d),
        0.0,
        region,
        |_| true,
        |_, _| Some((&layout, 0)),
    );
    assert_eq!(b.instances.len(), 1);
    assert_eq!(b.draws[0].source, Source::SwayPage(0));
    assert_ne!(b.instances[0].sway, [0.0; 4]);
    // Only the overridden sign's glyphs, each carrying the binary rule.
    assert_eq!(b.text_instances.len(), layout.glyphs.len());
    assert!(
        b.text_instances
            .iter()
            .all(|t| t.fog == [1.0, 0.5, 0.0, 0.0])
    );
}

/// A two-glyph text layout.
fn common_layout() -> engine_render::text::TextLayout {
    use engine_render::text::{PlacedGlyph, TextLayout};
    let glyph = |ch, x| PlacedGlyph {
        ch,
        rect: [x, 0.0, 8.0, 10.0],
        page: 0,
        uv: [0.0, 0.0, 0.1, 0.1],
    };
    TextLayout {
        glyphs: vec![glyph('H', 0.0), glyph('i', 8.0)],
        size: (16.0, 10.0),
        lines: 1,
        color: Color::WHITE,
        outline: None,
        shadow: None,
        texels_per_unit: 4.0,
        range: 4.0,
    }
}

#[test]
fn cascades_cover_the_domain_by_fours() {
    // `DECISIONS.md`, "3b-GI M3" rows: 4 directions at cascade 0, each level 4× the directions
    // (a block of 2^(i+1) texels a side per probe) and 2× the spacing, intervals t0 × 4^i end to
    // end with t0 = cascade 0's spacing, N the fewest levels reaching the domain's diagonal.
    for (size, spacing, levels) in [((144, 96), 1, 5), ((144, 96), 2, 5), ((480, 270), 1, 6)] {
        let c = cascades(size, spacing);
        assert_eq!(c.len(), levels, "{size:?} at {spacing}");
        let (w, h) = (size.0 as f64, size.1 as f64);
        let diagonal = (w * w + h * h).sqrt();
        assert_eq!(c[0].length, spacing as f64, "t0 is the spacing");
        assert_eq!(c[0].start, 0.0);
        for (i, level) in c.iter().enumerate() {
            let scale = 1u32 << i;
            assert_eq!(level.spacing, spacing * scale);
            assert_eq!(level.block, 2 * scale);
            assert_eq!(
                level.probes,
                (
                    size.0.div_ceil(spacing * scale),
                    size.1.div_ceil(spacing * scale)
                )
            );
            assert!((level.length - c[0].length * (scale * scale) as f64).abs() < 1e-9);
            if i > 0 {
                let before = &c[i - 1];
                assert!((level.start - (before.start + before.length)).abs() < 1e-9);
            }
        }
        let top = c.last().unwrap();
        assert!(
            top.start + top.length >= diagonal,
            "the top reaches the diagonal"
        );
        assert!(top.start < diagonal, "no level lies wholly past it");
    }
}

#[test]
fn shape_lights_and_rays_batch_as_emitters() {
    // `DECISIONS.md`, "3b-GI M3, part (b)": every shape light emits what it draws, on any GI layer
    // kind; point lights go to K2's table; a ray in the air only draws. A light ray emits on the
    // web; natively it is dust instead, here without density, so no medium (M9, below).
    let mut scene = Scene::default();
    scene.set_gi_layers(vec![GiLayers::none(0..=0)]).unwrap();
    let Visual::Sprite(cookie) = art(8.0, Color::linear(0.5, 0.25, 1.0, 1.0)) else {
        unreachable!()
    };
    let at = Transform::IDENTITY;
    let lights = [
        Visual::Light(Light::Sprite(cookie)),
        Visual::Light(Light::Mesh {
            mesh: MeshId(3),
            tint: Color::WHITE,
        }),
        Visual::Light(Light::Ray(Ray::new(40.0, 8.0, Color::WHITE))),
        Visual::Light(Light::Point(PointLight::new(Color::WHITE, 30.0, 10.0))),
        Visual::Ray(Ray::new(40.0, 8.0, Color::WHITE)),
    ];
    for visual in lights {
        scene.add(Pass::World, None, 0, visual, at);
    }
    let frame = scene.frame(1.0, (96.0, 64.0));
    let b = batch_gi(
        &frame.world,
        engine_render::transform::Affine::IDENTITY,
        0.0,
        region,
        |_| true,
        |_, _| None,
    );
    assert_eq!(b.instances.len(), 2, "the cookie and the mesh");
    assert_eq!(b.instances[0].fog, [0.0, 0.0, 1.0, 0.0], "emits its art");
    assert_eq!(b.instances[1].fog, [0.0, 0.0, 1.0, 0.0], "emits its paint");
    // 64 art texels over 8 GI texels: 8 a texel, mip level 3.
    assert_eq!(b.instances[0].fog_ramp, [0.0, 0.0, 0.0, 3.0]);
    let web = cfg!(target_arch = "wasm32");
    let rays = if web { 1 } else { 0 };
    assert_eq!(
        b.ray_instances.len(),
        rays,
        "the light ray on the web, not the air's"
    );
    assert!(b.light_instances.is_empty(), "no point lights");
    assert_eq!(b.gi_lights.len(), 1, "the point light, for the table");
    assert!(b.light_draws.is_empty(), "all in the inject pass's draws");
    let sources: Vec<Source> = b.draws.iter().map(|d| d.source).collect();
    assert!(sources.contains(&Source::Page(0)), "{sources:?}");
    assert_eq!(sources.contains(&Source::Rays), web, "{sources:?}");
}

#[test]
fn light_rays_with_density_batch_as_dust_natively() {
    // M9 (`DECISIONS.md`, "3b-GI M9, participating media", rays): natively a light ray with
    // density is a medium in GI's inject pass (its color's alpha 1, its density in dust.w); on
    // the web it emits, its alpha 0.
    let mut scene = Scene::default();
    let ray = Ray {
        density: 0.3,
        ..Ray::new(40.0, 8.0, Color::linear(2.0, 1.5, 1.0, 1.0))
    };
    let at = Transform::at(-10.0, 0.0);
    scene.add(Pass::World, None, 0, Visual::Light(Light::Ray(ray)), at);
    let frame = scene.frame(1.0, (96.0, 64.0));
    let b = batch_gi(
        &frame.world,
        engine_render::transform::Affine::IDENTITY,
        0.0,
        region,
        |_| true,
        |_, _| None,
    );
    assert_eq!(b.ray_instances.len(), 1);
    let r = b.ray_instances[0];
    let medium = if cfg!(target_arch = "wasm32") {
        0.0
    } else {
        1.0
    };
    assert_eq!(r.color, [2.0, 1.5, 1.0, medium]);
    assert_eq!(r.dust[3], 0.3);
    let sources: Vec<Source> = b.draws.iter().map(|d| d.source).collect();
    assert_eq!(sources, [Source::Rays]);
}

#[test]
fn a_lights_height_reaches_its_table_row() {
    // M10: K2's table carries each light's height in GI texels, a fourth texel a row.
    use engine_render::gi::internal::{GI_LIGHT_ROW_BYTES, GI_LIGHT_TEXELS, gi_light_table};
    assert_eq!(GI_LIGHT_TEXELS, 4);
    let mut light = table_light(10.0, 10.0);
    light.color[3] = 12.5;
    let table = gi_light_table(&[light], (64, 64), 1);
    let row: Vec<f32> = table.row_bytes()[..GI_LIGHT_ROW_BYTES]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect();
    assert_eq!(row[12..], [12.5, 0.0, 0.0, 0.0]);
}

#[test]
fn gi_instances_carry_their_nodes_height_in_domain_texels() {
    // M10 (`DECISIONS.md`, "3b-GI M10, height-aware occlusion"): each GI inject instance's light.w
    // is its node's height in GI texels, at least 0, or -1 for none; a light node's height goes
    // with what it emits.
    use engine_render::batch::gi_height;
    assert_eq!(gi_height(Some(16.0), 0.5), 8.0);
    assert_eq!(gi_height(Some(-4.0), 1.0), 0.0);
    assert_eq!(gi_height(None, 2.0), -1.0);
    let mut scene = Scene::default();
    let wall = scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::WHITE),
        Transform::at(0.0, 0.0),
    );
    let floor = scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::WHITE),
        Transform::at(20.0, 0.0),
    );
    scene
        .set_gi(
            wall,
            Some(GiNode::occluder(Occlusion::Binary { threshold: 0.5 }).height(24.0)),
        )
        .unwrap();
    scene
        .set_gi(
            floor,
            Some(GiNode::occluder(Occlusion::Binary { threshold: 0.5 })),
        )
        .unwrap();
    // A node in no part of GI but its height, which receives at it.
    let table = scene.add(
        Pass::World,
        None,
        0,
        art(8.0, Color::WHITE),
        Transform::at(30.0, 0.0),
    );
    scene
        .set_gi(table, Some(GiNode::none().height(3.0)))
        .unwrap();
    let shape = Light::Sprite(Sprite {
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
    });
    let lamp = scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(shape),
        Transform::at(40.0, 0.0),
    );
    scene
        .set_gi(lamp, Some(GiNode::none().height(10.0)))
        .unwrap();
    let frame = scene.frame(1.0, (96.0, 64.0));
    // Two GI texels a world unit.
    let view = engine_render::transform::Affine {
        m: [2.0, 0.0, 0.0, 2.0, 0.0, 0.0],
    };
    let b = batch_gi(&frame.world, view, 0.0, region, |_| true, |_, _| None);
    let heights: Vec<f32> = b.instances.iter().map(|i| i.light[3]).collect();
    assert_eq!(heights, [48.0, -1.0, 6.0, 20.0]);
    // The receiver adds nothing else: no occlusion, no emission.
    assert_eq!(b.instances[2].fog[0], 0.0);
    assert_eq!(b.instances[2].fog[2], 0.0);
}

fn table_light(x: f32, y: f32) -> engine_render::batch::LightInstance {
    engine_render::batch::LightInstance {
        center: [x, y],
        radius: 100.0,
        core: 20.0,
        color: [1.0, 0.5, 0.25, 0.0],
        cone: [1.0, 0.0, -2.0, -1.0],
    }
}

#[test]
fn point_lights_cluster_by_touching_marks() {
    // `DECISIONS.md`, "3b-GI M3, part (e)": a mark reaches twice the light's range from it each
    // way, and touching marks share consecutive rows, transitively.
    use engine_render::gi::internal::gi_light_table;
    let lights = [
        table_light(10.0, 10.0),   // a
        table_light(30.0, 30.0),   // c, alone
        table_light(13.0, 10.0),   // b touches a
        table_light(18.0, 10.0),   // d touches a and b
        table_light(-50.0, -50.0), // outside the domain
        table_light(50.0, 50.0),   // e, alone
    ];
    let table = gi_light_table(&lights, (64, 64), 1);
    let centers: Vec<[f32; 2]> = table.lights.iter().map(|l| l.center).collect();
    assert_eq!(
        centers,
        [
            [10.0, 10.0],
            [13.0, 10.0],
            [18.0, 10.0],
            [30.0, 30.0],
            [50.0, 50.0]
        ]
    );
    assert_eq!(table.counts, [3, 3, 3, 1, 1]);
    let marks: Vec<([f32; 4], f32)> = table.marks.iter().map(|m| (m.rect, m.index)).collect();
    assert_eq!(
        marks,
        [
            ([3.9, 3.9, 16.1, 16.1], 1.0),
            ([6.9, 3.9, 19.1, 16.1], 1.0),
            ([11.9, 3.9, 24.1, 16.1], 1.0),
            ([23.9, 23.9, 36.1, 36.1], 4.0),
            ([43.9, 43.9, 56.1, 56.1], 5.0),
        ]
    );
    assert_eq!(table.skipped, 0);
    // A row's bytes: centre, core, radius; colour, count; cone; height (M10).
    let row: Vec<f32> = table.row_bytes()[..engine_render::gi::internal::GI_LIGHT_ROW_BYTES]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect();
    assert_eq!(
        row,
        [
            10.0, 10.0, 20.0, 100.0, 1.0, 0.5, 0.25, 3.0, 1.0, 0.0, -2.0, -1.0, 0.0, 0.0, 0.0, 0.0
        ]
    );
    assert_eq!(engine_render::gi::internal::GI_LIGHT_ROW_BYTES, 64);
}

#[test]
fn light_marks_stop_at_what_a_half_float_holds() {
    use engine_render::gi::GI_MAX_LIGHTS;
    use engine_render::gi::internal::gi_light_table;
    assert_eq!(GI_MAX_LIGHTS, 2047);
    let lights: Vec<_> = (0..2050)
        .map(|k| {
            table_light(
                20.0 * (k % 100) as f32 + 10.0,
                20.0 * (k / 100) as f32 + 10.0,
            )
        })
        .collect();
    let table = gi_light_table(&lights, (2000, 2000), 1);
    assert_eq!(table.lights.len(), 2047);
    assert_eq!(table.marks.len(), 2047);
    assert_eq!(table.skipped, 3);
    assert_eq!(table.marks[2046].index, 2047.0);
    assert_eq!(
        table.row_bytes().len(),
        2047 * engine_render::gi::internal::GI_LIGHT_ROW_BYTES
    );
}

#[test]
fn light_marks_reach_further_at_wider_spacing() {
    use engine_render::gi::internal::{gi_light_table, gi_mark_reach, gi_mark_step};
    assert!((gi_mark_reach(1) - 6.1).abs() < 1e-5);
    assert!((gi_mark_reach(2) - 8.2).abs() < 1e-5);
    // The chord a ray at the light's range crosses in a mark, at least: 2 √(reach² − range²).
    for spacing in [1, 2, 4] {
        let reach = gi_mark_reach(spacing);
        let range = reach / 2.0;
        let chord = 2.0 * (reach * reach - range * range).sqrt();
        assert!(gi_mark_step(spacing) <= chord, "{spacing}");
    }
    // Lights 14 apart touch at spacing 2, and don't at spacing 1.
    let pair = [table_light(20.0, 20.0), table_light(34.0, 20.0)];
    assert_eq!(gi_light_table(&pair, (64, 64), 2).counts, [2, 2]);
    assert_eq!(gi_light_table(&pair, (64, 64), 1).counts, [1, 1]);
}

#[test]
fn a_coarse_grid_says_how_far_marks_are() {
    // `DECISIONS.md`, "3b-GI M3, part (e)": cells of 16 texels, each its Chebyshev distance in cells
    // to the nearest marked cell.
    use engine_render::gi::internal::gi_light_table;
    let table = gi_light_table(&[table_light(24.0, 24.0)], (80, 48), 1);
    assert_eq!(table.grid_size, (5, 3));
    #[rustfmt::skip]
    assert_eq!(table.grid, [
        1.0, 1.0, 1.0, 2.0, 3.0,
        1.0, 0.0, 1.0, 2.0, 3.0,
        1.0, 1.0, 1.0, 2.0, 3.0,
    ]);
    // A mark reaching past the far edge still counts; rounding up keeps a partial cell.
    let table = gi_light_table(&[table_light(82.0, 2.0)], (81, 33), 1);
    assert_eq!(table.grid_size, (6, 3));
    #[rustfmt::skip]
    assert_eq!(table.grid, [
        4.0, 3.0, 2.0, 1.0, 0.0, 0.0,
        4.0, 3.0, 2.0, 1.0, 1.0, 1.0,
        4.0, 3.0, 2.0, 2.0, 2.0, 2.0,
    ]);
    // No lights: nothing to look for, and no bytes wanted.
    assert!(gi_light_table(&[], (80, 48), 1).grid.is_empty());
}

#[test]
fn a_domains_size_doesnt_change_while_panning() {
    // Its targets and its bounce history depend on it: a size that changed by a texel as the camera
    // panned would drop both every few frames.
    use engine_render::gi::internal::domain;
    use engine_render::scene::View;
    let quality = GiPreset::Medium.quality();
    let size = |center| domain(View::new(center, 1.0), (320.0, 180.0), 1.0, quality).size;
    let first = size((0.0, 0.0));
    for k in 0..400 {
        let t = k as f64 * 0.137;
        assert_eq!(size((t, -t * 0.61)), first, "at {t}");
    }
    // And it still covers the view plus its margin, wherever the view is.
    for k in 0..400 {
        let t = k as f64 * 0.137;
        let d = domain(View::new((t, 0.0), 1.0), (320.0, 180.0), 1.0, quality);
        assert!(d.origin.0 <= t - 240.0, "{t}: {d:?}");
        assert!(
            d.origin.0 + d.size.0 as f64 * d.texel >= t + 240.0,
            "{t}: {d:?}"
        );
    }
}

#[test]
fn a_rim_must_be_finite_and_not_negative() {
    use engine_render::gi::{GI_RIM, Gi, GiDomain, GiPreset, GiSky};
    let settings = |rim| Gi {
        preset: GiPreset::Medium,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Above,
    };
    assert!(settings(GI_RIM).check().is_ok());
    assert!(settings(0.0).check().is_ok());
    for bad in [-1.0, f32::NAN, f32::INFINITY] {
        assert!(settings(bad).check().is_err(), "{bad}");
    }
}

#[test]
fn a_rims_fade_is_in_world_units_and_stays_within_the_fields_reach() {
    use engine_render::gi::internal::{GI_FIELD_REACH, GI_RIM_START, gi_rim_texels};
    assert_eq!(gi_rim_texels(10.0, 1.0), (GI_RIM_START, 10.0));
    assert_eq!(gi_rim_texels(10.0, 0.5), (GI_RIM_START, 20.0));
    assert_eq!(gi_rim_texels(10.0, 2.0), (GI_RIM_START, 5.0));
    // A rim too small to span still fades after the surface texels.
    assert_eq!(gi_rim_texels(0.0, 1.0), (GI_RIM_START, GI_RIM_START + 1.0));
    // Past the field's reach it can't tell depths apart.
    assert_eq!(
        gi_rim_texels(100_000.0, 1.0),
        (GI_RIM_START, GI_FIELD_REACH as f32 - 1.0)
    );
}

#[test]
fn a_light_fades_in_across_the_margin() {
    use engine_render::gi::internal::gi_entry_fade;
    // A domain 160 by 120 at a 25% margin: a view of 106.67 by 80, margins 26.67 and 20 wide.
    let (size, margin) = ((160, 120), 0.25);
    // Anywhere in the view, all of it, up to its edge.
    assert_eq!(gi_entry_fade([80.0, 60.0], size, margin), 1.0);
    assert_eq!(gi_entry_fade([27.0, 60.0], size, margin), 1.0);
    assert_eq!(gi_entry_fade([133.0, 100.0], size, margin), 1.0);
    // At the domain's edge and beyond, none.
    assert_eq!(gi_entry_fade([0.0, 60.0], size, margin), 0.0);
    assert_eq!(gi_entry_fade([-5.0, 60.0], size, margin), 0.0);
    assert_eq!(gi_entry_fade([80.0, 125.0], size, margin), 0.0);
    // In between it rises without a step, whichever side it comes from.
    let mut last = 0.0;
    for k in 1..=27 {
        let fade = gi_entry_fade([k as f32, 60.0], size, margin);
        assert!(fade >= last && fade - last < 0.1, "{k}: {last} to {fade}");
        assert_eq!(fade, gi_entry_fade([160.0 - k as f32, 60.0], size, margin));
        last = fade;
    }
    assert_eq!(last, 1.0);
    // With no margin there's nothing to fade across.
    assert_eq!(gi_entry_fade([0.5, 60.0], size, 0.0), 1.0);
}

#[test]
fn a_small_shape_keeps_its_area_as_a_disc_and_a_big_one_doesnt_become_one() {
    use engine_render::gi::internal::{GI_LIGHT_DISC, gi_small_disc, gi_small_opaque_disc};
    // An opaque square 2 wide looks 8 / π wide on average.
    let opaque = gi_small_opaque_disc(2.0, 2.0, 1.0).unwrap();
    assert!((2.0 * opaque - 8.0 / std::f32::consts::PI).abs() < 1e-5);
    // Filling a quarter of its bounds, it's half as wide.
    let quarter = gi_small_opaque_disc(2.0, 2.0, 0.25).unwrap();
    assert!((quarter - opaque / 2.0).abs() < 1e-5);
    assert_eq!(gi_small_opaque_disc(8.0, 8.0, 1.0), None);
    assert_eq!(gi_small_opaque_disc(2.0, 2.0, 0.0), None);
    let r = gi_small_disc(4.0).unwrap();
    assert!((std::f32::consts::PI * r * r - 4.0).abs() < 1e-5);
    let limit = std::f32::consts::PI * GI_LIGHT_DISC * GI_LIGHT_DISC;
    assert!(gi_small_disc(limit * 0.99).is_some());
    assert_eq!(gi_small_disc(limit * 1.01), None);
    assert_eq!(gi_small_disc(0.0), None);
    assert_eq!(gi_small_disc(f32::NAN), None);
}

#[test]
fn a_glow_as_a_disc_emits_the_same_total() {
    // A glow's total is emission × area × the world's units per texel. A disc of radiance L and
    // radius R subtends 2R over distance r, as a glow's total subtends over 2π r.
    use engine_render::gi::internal::gi_glow_as_disc;
    let (emission, radius, unit) = (3.0f32, 1.5f32, 2.0f32);
    let area = std::f32::consts::PI * radius * radius;
    let disc = gi_glow_as_disc(emission, radius, unit) * 2.0 * radius;
    assert!((disc - emission * area * unit).abs() < 1e-4);
}

#[test]
fn an_images_art_is_its_coverage_and_its_mean_where_it_covers() {
    use engine_render::gi::internal::GiArt;
    use engine_render::image::Image;
    // Half transparent black, half opaque white.
    let mut rgba = vec![0u8; 4 * 4];
    rgba[8..16].copy_from_slice(&[255; 8]);
    let art = GiArt::of_image(&Image::new((2, 2), rgba).unwrap());
    assert_eq!(art.bounds, [0.0, 0.0, 2.0, 2.0]);
    assert_eq!(art.coverage, 0.5);
    assert_eq!(art.mean, [1.0; 3]);
    let none = GiArt::of_image(&Image::new((1, 1), vec![0; 4]).unwrap());
    assert_eq!(none.coverage, 0.0);
    assert_eq!(none.mean, [0.0; 3]);
}

#[test]
fn small_glowing_shapes_become_discs_up_to_the_budget() {
    use engine_render::batch::batch_gi_discs;
    use engine_render::color::Color;
    use engine_render::gi::internal::{GiArt, domain, domain_view};
    use engine_render::gi::{GiNode, GiPreset};
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::sway::Sway;
    use engine_render::transform::Transform;
    let mut scene = Scene::default();
    let sprite = |size: f64, source: f64| {
        Visual::Sprite(Sprite {
            texture: TextureId(1),
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: source,
                height: source,
            },
            size: (size, size),
            anchor: (0.5, 0.5),
            tint: Color::WHITE,
        })
    };
    let glow = GiNode::emitter(Color::linear(2.0, 3.0, 4.0, 1.0));
    let mut add = |visual, x: f64| {
        let node = scene.add(Pass::World, None, 0, visual, Transform::at(x, 0.0));
        scene.set_gi(node, Some(glow)).unwrap();
        node
    };
    // Small and whole; small and whole again; too big; only part of its image.
    add(sprite(2.0, 4.0), 10.0);
    add(sprite(3.0, 4.0), 20.0);
    add(sprite(40.0, 4.0), 30.0);
    add(sprite(2.0, 2.0), 40.0);
    let swaying = add(sprite(2.0, 4.0), 50.0);
    scene
        .set_sway(swaying, Some(Sway::new(1.0, 1.0, 10.0)))
        .unwrap();
    let view = View::new((0.0, 0.0), 1.0);
    let quality = GiPreset::High.quality();
    let d = domain(view, (960.0, 540.0), 2.0, quality);
    let frame = scene.frame(1.0, (960.0, 540.0));
    let run = |budget| {
        batch_gi_discs(
            &frame.world,
            domain_view(&d),
            0.0,
            region,
            |_| true,
            |_, _| None,
            |_| {
                Some(GiArt {
                    bounds: [0.0, 0.0, 4.0, 4.0],
                    coverage: 1.0,
                    mean: [1.0; 3],
                })
            },
            |_| None,
            budget,
        )
    };
    // All five draw with no budget.
    let none = run(0);
    assert_eq!((none.instances.len(), none.gi_lights.len()), (5, 0));
    // The two small whole ones become discs, in scene order, and leave the draws.
    let some = run(10);
    assert_eq!((some.instances.len(), some.gi_lights.len()), (3, 2));
    let disc = some.gi_lights[0];
    assert_eq!(disc.color, [2.0, 3.0, 4.0, 0.0]);
    // 2 world units are 2 GI texels at High on a 2× target.
    let radius = -disc.core;
    assert!(
        (radius - 4.0 / std::f32::consts::PI).abs() < 1e-3,
        "{radius}"
    );
    let texel = |x: f64| ((x - d.origin.0) / d.texel) as f32;
    assert!((disc.center[0] - texel(10.0)).abs() < 1e-3);
    // Past the budget the rest stay as they were.
    let one = run(1);
    assert_eq!((one.instances.len(), one.gi_lights.len()), (4, 1));
    assert_eq!(one.gi_lights[0].center, disc.center);
}

#[test]
fn ultra_is_full_scale_with_probes_one_apart() {
    use engine_render::gi::GiPreset;
    let quality = GiPreset::Ultra.quality();
    assert_eq!(
        (quality.scale, quality.spacing, quality.margin),
        (1.0, 1, 0.25)
    );
    assert_eq!(GiPreset::High.quality().scale, 0.5);
}

#[test]
fn the_auto_ladder_starts_at_the_presets_and_keeps_getting_dearer() {
    use engine_render::gi::GiPreset;
    use engine_render::gi::internal::{gi_auto_cost, gi_auto_level};
    assert_eq!(gi_auto_level(0), GiPreset::Low.quality());
    assert_eq!(gi_auto_level(1), GiPreset::Medium.quality());
    assert_eq!(gi_auto_level(2), GiPreset::High.quality());
    assert_eq!(gi_auto_level(3), GiPreset::Ultra.quality());
    let mut last = 0.0;
    for level in 0..16 {
        let cost = gi_auto_cost(gi_auto_level(level));
        // Low and Medium cost about the same, so the bottom is allowed a tie.
        assert!(cost >= last, "level {level}: {last} to {cost}");
        last = cost;
    }
    assert!(
        gi_auto_level(100).scale <= 4.0,
        "valid however high it goes"
    );
}

#[test]
fn every_auto_level_is_a_valid_setting() {
    use engine_render::gi::internal::gi_auto_level;
    use engine_render::gi::{Gi, GiDomain, GiPreset, GiSky};
    for level in 0..32 {
        let settings = Gi {
            preset: GiPreset::Custom(gi_auto_level(level)),
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: 10.0,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Above,
        };
        assert!(settings.check().is_ok(), "level {level}");
    }
}

#[test]
fn a_machine_starts_from_its_type_and_the_web_stays_low() {
    use engine_render::gi::internal::gi_auto_start;
    use engine_render::gpu::Tier;
    use engine_render::wgpu::DeviceType as D;
    assert_eq!(gi_auto_start(Tier::WebGl2, D::DiscreteGpu), 0);
    assert_eq!(gi_auto_start(Tier::WebGpu, D::DiscreteGpu), 1);
    assert_eq!(gi_auto_start(Tier::Native, D::Cpu), 0);
    assert_eq!(gi_auto_start(Tier::Native, D::IntegratedGpu), 1);
    assert_eq!(gi_auto_start(Tier::Native, D::DiscreteGpu), 2);
}

#[test]
fn the_memory_estimate_is_near_what_was_measured() {
    use engine_render::gi::GiPreset;
    use engine_render::gi::internal::gi_auto_memory;
    let mib = |q, size| gi_auto_memory(q, size) as f64 / (1024.0 * 1024.0);
    // Measured with the frame's other targets: 945.5 MiB, 297.6 MiB.
    let ultra = mib(GiPreset::Ultra.quality(), (2560, 1440));
    assert!((800.0..1000.0).contains(&ultra), "{ultra}");
    let high = mib(GiPreset::High.quality(), (2560, 1440));
    assert!((200.0..300.0).contains(&high), "{high}");
}

mod gi_auto {
    use engine_render::gi::internal::GiAuto;
    const PERIOD: f32 = 1000.0 / 60.0;

    fn run(auto: &mut GiAuto, frames: usize, frame_ms: f32, gi_ms: f32) -> Vec<usize> {
        (0..frames)
            .filter_map(|_| auto.observe(frame_ms, gi_ms, PERIOD, |_| true))
            .collect()
    }

    #[test]
    fn a_first_run_climbs_quickly_until_nothing_more_fits() {
        let mut auto = GiAuto::new(1, true);
        assert!(!auto.settled());
        // Lots of spare time: several levels within a second or so.
        let changes = run(&mut auto, 60, 2.0, 0.5);
        assert!(changes.len() >= 2, "{changes:?}");
        assert!(!auto.settled());
        // The next level is predicted not to fit: that's its level.
        let level = auto.level();
        run(&mut auto, 40, 14.0, 13.0);
        assert_eq!(auto.level(), level);
        assert!(auto.settled());
    }

    #[test]
    fn a_stored_level_climbs_only_slowly() {
        let mut auto = GiAuto::new(2, false);
        assert!(auto.settled());
        assert_eq!(run(&mut auto, 100, 2.0, 0.5), Vec::<usize>::new());
        assert_eq!(run(&mut auto, 30, 2.0, 0.5), vec![3]);
    }

    #[test]
    fn it_never_climbs_into_a_level_predicted_not_to_fit() {
        // At level 2, GI is most of a nearly full frame, and level 3 costs 4 times as much.
        let mut auto = GiAuto::new(2, false);
        assert_eq!(run(&mut auto, 1000, 8.0, 6.0), Vec::<usize>::new());
        // With the same frame but little of it in GI, it may.
        assert_eq!(run(&mut auto, 130, 8.0, 0.5), vec![3]);
    }

    #[test]
    fn sustained_overruns_back_off_and_a_spike_doesnt() {
        let mut auto = GiAuto::new(4, false);
        assert_eq!(run(&mut auto, 5, 30.0, 20.0), Vec::<usize>::new());
        run(&mut auto, 3, 5.0, 1.0);
        assert_eq!(
            run(&mut auto, 29, 30.0, 20.0),
            Vec::<usize>::new(),
            "the count restarted"
        );
        assert_eq!(run(&mut auto, 1, 30.0, 20.0), vec![3]);
    }

    #[test]
    fn a_level_that_ran_over_waits_before_being_tried_again() {
        let mut auto = GiAuto::new(3, false);
        run(&mut auto, 30, 30.0, 20.0);
        assert_eq!(auto.level(), 2);
        // Plenty of spare time, but not long enough.
        assert_eq!(run(&mut auto, 1000, 1.0, 0.1), Vec::<usize>::new());
        // Long enough.
        assert!(run(&mut auto, 1000, 1.0, 0.1).contains(&3));
    }

    #[test]
    fn a_level_that_keeps_running_over_is_tried_less_often() {
        // Frames until it climbs back into level 3, after running over there each time.
        let until_retry = |auto: &mut GiAuto| {
            let mut frames = 0;
            while auto.level() < 3 {
                auto.observe(1.0, 0.1, PERIOD, |_| true);
                frames += 1;
                assert!(frames < 100_000, "it never came back");
            }
            frames
        };
        let mut auto = GiAuto::new(3, false);
        run(&mut auto, 30, 30.0, 20.0);
        let first = until_retry(&mut auto);
        run(&mut auto, 180, 5.0, 0.1);
        run(&mut auto, 30, 30.0, 20.0);
        let second = until_retry(&mut auto);
        assert!(second as f32 > 1.5 * first as f32, "{first} then {second}");
    }

    #[test]
    fn it_stays_within_what_the_device_can_hold() {
        let mut auto = GiAuto::new(2, true);
        for _ in 0..1000 {
            auto.observe(1.0, 0.1, PERIOD, |level| level <= 3);
        }
        assert_eq!(auto.level(), 3);
        assert!(auto.settled());
    }

    #[test]
    fn it_doesnt_go_below_the_bottom() {
        let mut auto = GiAuto::new(0, false);
        assert_eq!(run(&mut auto, 200, 50.0, 40.0), Vec::<usize>::new());
        assert_eq!(auto.level(), 0);
    }
}

#[test]
fn a_turned_views_domain_covers_its_corners_and_keeps_one_size_as_it_spins() {
    // `DECISIONS.md`, "3b-C step 5": GI's domain is world-aligned, so a turned view needs the
    // world box around its turned viewport; it covers the viewport's diagonal on both axes, the
    // same at every angle, so spinning never remakes its targets.
    let quality = GiPreset::High.quality();
    let viewport = (320.0, 180.0);
    let turned = |rotation: f64| View {
        rotation,
        ..View::new((10.0, -4.0), 1.0)
    };
    let sizes: Vec<(u32, u32)> = [0.3, 0.9, 1.6, 2.5, -1.2]
        .iter()
        .map(|&r| domain(turned(r), viewport, 1.0, quality).size)
        .collect();
    assert!(sizes.iter().all(|&s| s == sizes[0]), "{sizes:?}");
    for r in [0.3, 0.9, 1.6, 2.5, -1.2] {
        let d = domain(turned(r), viewport, 1.0, quality);
        let (left, top, right, bottom) = turned(r).world_bounds(viewport);
        let end = (
            d.origin.0 + d.texel * d.size.0 as f64,
            d.origin.1 + d.texel * d.size.1 as f64,
        );
        assert!(
            d.origin.0 <= left && d.origin.1 <= top && end.0 >= right && end.1 >= bottom,
            "rotation {r}: {d:?} misses {:?}",
            (left, top, right, bottom)
        );
    }
    // Level, the domain is what it was: the viewport's own extents.
    let level = domain(View::new((10.0, -4.0), 1.0), viewport, 1.0, quality);
    assert!(level.size.0 > level.size.1, "{:?}", level.size);
}
