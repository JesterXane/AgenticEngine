//! 3b-GI's settings, per-layer ranges and per-node overrides, and which items occlude or emit
//! (`DECISIONS.md`, "3b-GI M2" rows; `docs/design/2d-gi.md`, sections 2.2 and 7).

use engine_render::color::Color;
use engine_render::gi::{
    Emission, Gi, GiDomain, GiLayerKind, GiLayers, GiNode, GiPreset, GiQuality, GiSky, Occlusion,
    Role, kind_at, role, validate,
};
use engine_render::light::{Light, PointLight, Ray};
use engine_render::scene::{
    DrawItem, MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, Visual,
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
        sky: GiSky::Ambient,
    }
}

#[test]
fn presets_carry_the_decided_scales_and_spacings() {
    // `DECISIONS.md`: Low 1/4, Medium 1/2 with probe spacing 2, High full scale; Low and High
    // space probes 1 apart; every domain is the view plus 25% each side.
    let q = |scale, spacing| GiQuality {
        scale,
        spacing,
        margin: 0.25,
    };
    assert_eq!(GiPreset::Low.quality(), q(0.25, 1));
    assert_eq!(GiPreset::Medium.quality(), q(0.5, 2));
    assert_eq!(GiPreset::High.quality(), q(1.0, 1));
    let custom = q(0.75, 3);
    assert_eq!(GiPreset::Custom(custom).quality(), custom);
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
        })
    };
    assert!(gi(custom(0.0, 1, 0.25)).check().is_err(), "scale above 0");
    assert!(gi(custom(1.5, 1, 0.25)).check().is_err(), "scale at most 1");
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
    assert_eq!(GiNode::none().height(48.0).height, 48.0);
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
    };
    let emits = |e| Role {
        occludes: None,
        emits: Some(e),
        albedo: None,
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
            },
        ),
        ("none override", 0, white, Some(GiNode::none()), Role::NONE),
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
