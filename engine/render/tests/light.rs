//! Lighting I (`DECISIONS.md`, "Lighting I"): point and spot light falloff and cones, rays,
//! ambient ranges, the scene's lit amounts and time, and how lights and lit items are batched.

use engine_core::math::cos;
use engine_render::batch::{
    LIGHT_INSTANCE_BYTES, LightInstance, RAY_INSTANCE_BYTES, RayInstance, Region, Source, batch,
};
use engine_render::color::Color;
use engine_render::light::{
    Cone, Light, LightRange, PointLight, Ray, ambient_at, cone_factor, falloff, validate,
};
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::text::TextLayout;
use engine_render::transform::Transform;
use std::f64::consts::FRAC_PI_2;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

// Falloff and cones.

#[test]
fn falloff_is_karis_windowed_inverse_square_over_the_core() {
    // Karis 2013, eq. 9: saturate(1 - (d/r)^4)^2 / (d^2 + 1), with d over the core.
    let karis = |d: f64, r: f64, core: f64| {
        let (q, e) = (d / r, d / core);
        let window = (1.0 - q * q * q * q).clamp(0.0, 1.0);
        window * window / (e * e + 1.0)
    };
    for (d, r, core) in [
        (0.0, 100.0, 10.0),
        (10.0, 100.0, 10.0),
        (50.0, 100.0, 5.0),
        (99.0, 100.0, 20.0),
    ] {
        assert!(
            close(falloff(d, r, core), karis(d, r, core)),
            "{d} {r} {core}"
        );
    }
    assert_eq!(falloff(0.0, 100.0, 10.0), 1.0, "full at the center");
    assert!(
        close(falloff(10.0, 1e9, 10.0), 0.5),
        "half at the core's distance, unwindowed"
    );
    assert_eq!(falloff(100.0, 100.0, 10.0), 0.0, "none at the radius");
    assert_eq!(falloff(150.0, 100.0, 10.0), 0.0, "none past it");
    // The window barely touches the near light, so a radius can change without a re-light.
    assert!((falloff(10.0, 100.0, 10.0) - falloff(10.0, 200.0, 10.0)).abs() < 1e-3);
}

#[test]
fn a_cone_is_full_inside_dark_outside_and_smooth_between() {
    let cone = Some(Cone {
        inner: 0.2,
        outer: 0.5,
    });
    assert_eq!(cone_factor(cone, 0.0), 1.0);
    assert_eq!(cone_factor(cone, 0.2), 1.0);
    assert_eq!(cone_factor(cone, 0.5), 0.0);
    assert_eq!(cone_factor(cone, FRAC_PI_2), 0.0);
    let mut last = 1.0;
    for i in 1..30 {
        let f = cone_factor(cone, 0.2 + 0.3 * i as f64 / 30.0);
        assert!(f < last && f > 0.0, "{i}: {f}");
        last = f;
    }
    assert_eq!(
        cone_factor(None, 3.0),
        1.0,
        "a point light lights every way"
    );
}

#[test]
fn bad_lights_and_rays_are_errors() {
    let light = PointLight::new(Color::WHITE, 100.0, 10.0);
    assert!(light.check().is_ok());
    let bad = |l: PointLight, word: &str| {
        let e = l.check().unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    bad(
        PointLight {
            radius: 0.0,
            ..light
        },
        "radius",
    );
    bad(
        PointLight {
            radius: f64::NAN,
            ..light
        },
        "radius",
    );
    bad(PointLight { core: 0.0, ..light }, "core");
    bad(
        PointLight {
            color: Color::linear(-1.0, 0.0, 0.0, 1.0),
            ..light
        },
        "color",
    );
    let cone = |inner, outer| PointLight {
        cone: Some(Cone { inner, outer }),
        ..light
    };
    bad(cone(0.5, 0.2), "cone");
    bad(cone(-0.1, 0.2), "cone");
    bad(cone(0.1, 4.0), "cone");
    assert!(cone(0.0, 0.0).check().is_ok());

    let ray = Ray::new(80.0, 10.0, Color::WHITE);
    assert!(ray.check().is_ok());
    let bad = |r: Ray, word: &str| {
        let e = r.check().unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    bad(Ray { length: 0.0, ..ray }, "length");
    bad(
        Ray {
            widths: (0.0, 0.0),
            ..ray
        },
        "width",
    );
    bad(
        Ray {
            widths: (-1.0, 5.0),
            ..ray
        },
        "width",
    );
    bad(
        Ray {
            softness: 1.5,
            ..ray
        },
        "softness",
    );
    bad(Ray { dust: -0.1, ..ray }, "dust");
    bad(
        Ray {
            dust_scale: 0.0,
            ..ray
        },
        "dust",
    );
    bad(
        Ray {
            speed: f64::INFINITY,
            ..ray
        },
        "speed",
    );
    assert_eq!(ray.density, 0.0, "no GI medium by default (M9)");
    for density in [-0.1, f64::NAN, f64::INFINITY] {
        bad(Ray { density, ..ray }, "density");
    }
}

#[test]
fn a_glow_is_light_added_over_what_is_beneath() {
    let glow = Color::glow(0.5, 1.0, 2.0);
    assert_eq!(
        glow,
        Color {
            r: 0.5,
            g: 1.0,
            b: 2.0,
            a: 0.0
        }
    );
}

// Ambient ranges.

fn dim(v: f32) -> Color {
    Color::linear(v, v, v, 1.0)
}

#[test]
fn ambient_ramps_across_its_layers_and_is_checked() {
    let range = LightRange {
        layers: 0..=4,
        near: dim(0.8),
        far: dim(0.0),
    };
    let ranges = validate(&[range]).unwrap();
    assert_eq!(ambient_at(&ranges, 4), Some(dim(0.8)));
    assert_eq!(ambient_at(&ranges, 2), Some(dim(0.4)));
    assert_eq!(ambient_at(&ranges, 0), Some(dim(0.0)));
    assert_eq!(ambient_at(&ranges, 5), None);
    let overlap = validate(&[
        LightRange::new(0..=3, dim(0.1)),
        LightRange::new(3..=6, dim(0.1)),
    ]);
    assert!(overlap.unwrap_err().contains("overlap"));
    let negative = validate(&[LightRange::new(0..=3, Color::linear(0.0, -1.0, 0.0, 1.0))]);
    assert!(negative.unwrap_err().contains("ambient"));
    assert!(
        validate(&[LightRange::new(0..=3, dim(3.0))]).is_ok(),
        "HDR ambient is fine"
    );
}

// The scene.

#[test]
fn the_scene_keeps_lighting_lit_amounts_and_time() {
    let mut scene = Scene::default();
    assert!(scene.lighting().is_empty());
    scene
        .teleport_lighting(vec![LightRange::new(0..=5, dim(0.0))])
        .unwrap();
    scene.teleport_time(10.0);
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    let glowing = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    assert!(scene.set_lit(glowing, 0.0));
    let half = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    assert!(scene.set_lit(half, 0.5));
    let clamped = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    assert!(scene.set_lit(clamped, 7.0));
    let nan = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    assert!(scene.set_lit(nan, f32::NAN));
    scene.begin_step();
    scene
        .set_lighting(vec![LightRange::new(0..=5, dim(0.8))])
        .unwrap();
    scene.set_time(11.0);
    let frame = scene.frame(0.5, VIEWPORT);
    assert_eq!(frame.world.lighting, [LightRange::new(0..=5, dim(0.4))]);
    assert!(
        frame.screen.lighting.is_empty(),
        "the screen pass is never lit"
    );
    assert_eq!(frame.time, 10.5);
    let lits: Vec<f32> = frame.world.items.iter().map(|i| i.lit).collect();
    assert_eq!(
        lits,
        [1.0, 0.0, 0.5, 1.0, 1.0],
        "default, emissive, half, clamped, NaN"
    );
    #[allow(clippy::reversed_empty_ranges)]
    let empty = LightRange::new(3..=1, dim(0.0));
    assert!(scene.set_lighting(vec![empty]).is_err());
    scene.remove(node);
    assert!(!scene.set_lit(node, 0.5), "a stale handle");
}

#[test]
fn changed_lighting_ranges_cut_and_teleported_time_does_not_blend() {
    let mut scene = Scene::default();
    scene
        .teleport_lighting(vec![LightRange::new(0..=5, dim(0.0))])
        .unwrap();
    scene.begin_step();
    scene
        .set_lighting(vec![LightRange::new(0..=6, dim(0.8))])
        .unwrap();
    scene.teleport_time(3.0);
    let frame = scene.frame(0.5, VIEWPORT);
    assert_eq!(frame.world.lighting, [LightRange::new(0..=6, dim(0.8))]);
    assert_eq!(frame.time, 3.0);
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

/// A scene viewed at zoom 2 with world (100, 50) at the viewport's middle: world (x, y) lands
/// on (2x - 100, 2y - 50).
fn zoomed() -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((100.0, 50.0), 2.0));
    scene
}

#[test]
fn normal_art_carries_a_negative_lit_amount() {
    let mut scene = zoomed();
    scene
        .teleport_lighting(vec![LightRange::new(
            -5..=5,
            Color::linear(0.1, 0.2, 0.3, 1.0),
        )])
        .unwrap();
    let glow = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.set_lit(glow, 0.25);
    let normal = |_: TextureId| {
        Some(Region {
            normal: true,
            ..region(TextureId(0)).unwrap()
        })
    };
    let b = batch(&scene.frame(1.0, VIEWPORT), normal, |_| true, no_text);
    assert_eq!(b.instances[0].light, [0.1, 0.2, 0.3, -0.25]);
    let tall = |_: TextureId| {
        Some(Region {
            normal: true,
            height: true,
            ..region(TextureId(0)).unwrap()
        })
    };
    let b = batch(&scene.frame(1.0, VIEWPORT), tall, |_| true, no_text);
    assert_eq!(b.instances[0].light, [0.1, 0.2, 0.3, -2.25]);
}

#[test]
fn lit_items_carry_their_ambient_and_lit_amount() {
    let mut scene = zoomed();
    scene
        .teleport_lighting(vec![LightRange::new(
            -5..=5,
            Color::linear(0.1, 0.2, 0.3, 1.0),
        )])
        .unwrap();
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    let glow = scene.add(Pass::World, None, 1, sprite(), Transform::IDENTITY);
    scene.set_lit(glow, 0.25);
    scene.add(Pass::World, None, 9, sprite(), Transform::IDENTITY);
    scene.add(Pass::Screen, None, 0, sprite(), Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    let lights: Vec<[f32; 4]> = b.instances.iter().map(|i| i.light).collect();
    assert_eq!(
        lights,
        [
            [0.1, 0.2, 0.3, 1.0],
            [0.1, 0.2, 0.3, 0.25],
            [0.0; 4],
            [0.0; 4]
        ],
        "lit, partly lit, outside every range, the screen pass"
    );
    assert!(b.light_draws.is_empty());
}

#[test]
fn point_lights_become_light_instances_in_viewport_pixels() {
    let mut scene = zoomed();
    let light = PointLight::new(Color::linear(2.0, 1.0, 0.5, 1.0), 30.0, 4.0);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(light)),
        Transform::at(60.0, 40.0),
    );
    let spot = PointLight {
        cone: Some(Cone {
            inner: 0.25,
            outer: 0.5,
        }),
        ..light
    };
    let turned = Transform {
        translation: (60.0, 40.0),
        rotation: FRAC_PI_2,
        scale: (1.0, 1.0),
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(spot)),
        turned,
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert!(
        b.draws.is_empty() && b.instances.is_empty(),
        "lights draw nothing in the scene"
    );
    assert_eq!(b.light_draws.len(), 1);
    assert_eq!(b.light_draws[0].source, Source::Lights);
    assert_eq!(b.light_draws[0].instances, 0..2);
    let point = b.light_instances[0];
    assert_eq!(point.center, [20.0, 30.0]);
    assert_eq!((point.radius, point.core), (60.0, 8.0), "times the zoom");
    assert_eq!(point.color, [2.0, 1.0, 0.5, 0.0]);
    assert_eq!(point.cone, [1.0, 0.0, -2.0, -1.0], "no cone: every way");
    let s = b.light_instances[1].cone;
    // Turned a quarter: it points down the screen.
    assert!(s[0].abs() < 1e-6 && (s[1] - 1.0).abs() < 1e-6, "{s:?}");
    assert_eq!([s[2], s[3]], [cos(0.5) as f32, cos(0.25) as f32]);
    assert_eq!(b.stats.draws, 1);
    assert_eq!(b.stats.instances, 2);
}

#[test]
fn a_lights_radius_core_and_height_are_world_units_under_a_scaled_node() {
    // Track O step 1 (`DECISIONS.md`, 2026-11-17, "Track O, light as gameplay"): the Nov 17
    // lantern bug. Only the view scales a light's reach; its node still places and turns it.
    let mut scene = zoomed();
    let rig = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform {
            translation: (60.0, 40.0),
            rotation: FRAC_PI_2,
            scale: (0.2, 0.2),
        },
    );
    let spot = PointLight {
        cone: Some(Cone {
            inner: 0.25,
            outer: 0.5,
        }),
        height: 6.0,
        ..PointLight::new(Color::WHITE, 30.0, 4.0)
    };
    scene.add(
        Pass::World,
        Some(rig),
        0,
        Visual::Light(Light::Point(spot)),
        Transform::at(50.0, 0.0),
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    let light = b.light_instances[0];
    // 50 along the rig's x axis, turned a quarter (down the screen) and scaled 0.2: 10 world
    // units below (60, 40); then the view (centred on (100, 50) at zoom 2).
    assert!(
        (light.center[0] - 20.0).abs() < 1e-4 && (light.center[1] - 50.0).abs() < 1e-4,
        "the node still places it: {:?}",
        light.center
    );
    assert_eq!(
        (light.radius, light.core, light.color[3]),
        (60.0, 8.0, 12.0),
        "times the zoom only, not the node's 0.2"
    );
    let c = light.cone;
    assert!(
        c[0].abs() < 1e-6 && (c[1] - 1.0).abs() < 1e-6,
        "the node still turns it: {c:?}"
    );
}

#[test]
fn shape_lights_draw_into_the_light_buffer_with_their_tint() {
    let mut scene = zoomed();
    scene
        .teleport_lighting(vec![LightRange::new(0..=0, dim(0.5))])
        .unwrap();
    let Visual::Sprite(mut cookie) = sprite() else {
        unreachable!()
    };
    cookie.tint = Color::linear(0.5, 0.25, 1.0, 1.0);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Sprite(cookie)),
        Transform::IDENTITY,
    );
    let mesh = Light::Mesh {
        mesh: MeshId(3),
        tint: Color::WHITE,
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(mesh),
        Transform::IDENTITY,
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert!(b.draws.is_empty());
    let sources: Vec<Source> = b.light_draws.iter().map(|d| d.source).collect();
    assert_eq!(
        sources,
        [
            Source::Page(0),
            Source::Mesh {
                mesh: MeshId(3),
                bucket: 1
            }
        ]
    );
    let i = b.instances[0];
    assert_eq!(i.tint, [0.5, 0.25, 1.0, 1.0]);
    assert_eq!(
        (i.fog, i.light),
        ([0.0; 4], [0.0; 4]),
        "a light is neither fogged nor lit"
    );
}

#[test]
fn rays_draw_in_the_world_and_light_as_lights() {
    let mut scene = zoomed();
    scene.teleport_time(2.0);
    let ray = Ray {
        widths: (4.0, 12.0),
        softness: 0.25,
        dust: 0.5,
        dust_scale: 2.0,
        speed: 3.0,
        density: 0.25,
        ..Ray::new(20.0, 4.0, Color::linear(1.0, 0.9, 0.5, 1.0))
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Ray(ray),
        Transform::at(60.0, 40.0),
    );
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Ray(ray)),
        Transform::at(60.0, 40.0),
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert_eq!(b.draws.len(), 1);
    assert_eq!(b.draws[0].source, Source::Rays);
    assert_eq!(b.light_draws[0].source, Source::Rays);
    assert_eq!(b.light_draws[0].instances, 1..2);
    let r = b.ray_instances[0];
    // The unit square maps to 20 along x and 12 across, centered on the node's y, zoomed 2.
    assert_eq!(r.affine, [40.0, 0.0, 0.0, 24.0, 20.0, 18.0]);
    assert_eq!(r.color, [1.0, 0.9, 0.5, 0.0]);
    assert_eq!(r.shape, [1.0 / 3.0, 1.0, 0.25, 0.5]);
    // Dust cells along and across, how far it has scrolled (time 2 at speed 3), in cells, and its
    // GI density (M9).
    assert_eq!(r.dust, [10.0, 6.0, 3.0, 0.25]);
    assert_eq!(r.ambient, [0.0; 4], "a ray in the air");
    // The light ray carries its layer's ambient (M9), here none.
    assert_eq!(b.ray_instances[1], r);
}

#[test]
fn a_light_ray_carries_its_layers_ambient() {
    // M9 (`DECISIONS.md`, "3b-GI M9, participating media", rays): in a GI group a light ray is lit
    // by GI and its layer's ambient as much as it sees the sky, so its instance carries that
    // ambient. A ray in the air, and a light ray on a layer without ambient, carry none.
    let mut scene = zoomed();
    let sky = Color::linear(0.2, 0.3, 0.5, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(0..=0, sky)])
        .unwrap();
    let ray = Ray::new(20.0, 4.0, Color::WHITE);
    for layer in [0, 1] {
        let light = Visual::Light(Light::Ray(ray));
        scene.add(Pass::World, None, layer, light, Transform::at(60.0, 40.0));
    }
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Ray(ray),
        Transform::at(60.0, 40.0),
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    let ambient: Vec<[f32; 4]> = b.ray_instances.iter().map(|r| r.ambient).collect();
    assert_eq!(
        ambient,
        [[0.0; 4], [0.2, 0.3, 0.5, 0.0], [0.0; 4]],
        "the air's, then the lights'"
    );
}

#[test]
fn bad_lights_are_skipped_and_counted_and_screen_lights_draw_nothing() {
    let mut scene = zoomed();
    let bad = PointLight::new(Color::WHITE, -1.0, 1.0);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(bad)),
        Transform::IDENTITY,
    );
    let bad_ray = Ray::new(0.0, 1.0, Color::WHITE);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Ray(bad_ray),
        Transform::IDENTITY,
    );
    let good = PointLight::new(Color::WHITE, 10.0, 1.0);
    scene.add(
        Pass::Screen,
        None,
        0,
        Visual::Light(Light::Point(good)),
        Transform::IDENTITY,
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert_eq!(b.stats.skipped, 2);
    assert!(b.light_draws.is_empty() && b.draws.is_empty());
}

#[test]
fn light_and_ray_instances_are_their_fields_in_order() {
    assert_eq!(LIGHT_INSTANCE_BYTES, 48);
    let l = LightInstance {
        center: [1.0, 2.0],
        radius: 3.0,
        core: 4.0,
        color: [5.0, 6.0, 7.0, 8.0],
        cone: [9.0, 10.0, 11.0, 12.0],
    };
    let bytes = l.to_bytes();
    assert_eq!(bytes.len(), 48);
    for (k, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(f32::from_le_bytes(*chunk), (k + 1) as f32);
    }
    assert_eq!(RAY_INSTANCE_BYTES, 88);
    let r = RayInstance {
        affine: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        color: [7.0, 8.0, 9.0, 10.0],
        shape: [11.0, 12.0, 13.0, 14.0],
        dust: [15.0, 16.0, 17.0, 18.0],
        ambient: [19.0, 20.0, 21.0, 22.0],
    };
    let bytes = r.to_bytes();
    assert_eq!(bytes.len(), 88);
    for (k, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(f32::from_le_bytes(*chunk), (k + 1) as f32);
    }
}

#[test]
fn appending_shifts_light_and_ray_instances_by_kind() {
    let mut scene = zoomed();
    let light = PointLight::new(Color::WHITE, 10.0, 1.0);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(light)),
        Transform::IDENTITY,
    );
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Ray(Ray::new(5.0, 1.0, Color::WHITE)),
        Transform::IDENTITY,
    );
    let frame = scene.frame(1.0, VIEWPORT);
    let mut all = batch(&frame, region, |_| true, no_text);
    let more = batch(&frame, region, |_| true, no_text);
    let added = all.append(more);
    assert_eq!(added, 1..2, "the item draws added");
    assert_eq!(all.draws[1].instances, 1..2, "rays shift past rays");
    assert_eq!(all.light_draws.len(), 2);
    assert_eq!(
        all.light_draws[1].instances,
        1..2,
        "lights shift past lights"
    );
    assert_eq!(all.stats.draws, 4);
}

#[test]
fn shape_lights_never_break_the_items_draws() {
    let mut scene = zoomed();
    let Visual::Sprite(cookie) = sprite() else {
        unreachable!()
    };
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Sprite(cookie)),
        Transform::IDENTITY,
    );
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert_eq!(b.draws.len(), 1, "both sprites in one draw");
    assert_eq!(b.draws[0].instances, 0..2);
    assert_eq!(b.light_draws[0].instances, 2..3, "the cookie after them");
}

// Six-way painted light maps.

use engine_render::light::{
    LightSample, point_light_sample, pseudo_normal, six_way_light, texel_lit,
};

/// A texel's two maps (Unity's layout: A right, top, back, has-maps; B left, bottom, front,
/// emissive) for a sphere's normal `n` (x right, y up, z toward the viewer).
fn sphere_maps(n: [f32; 3]) -> ([f32; 4], [f32; 4]) {
    let p = |v: f32| v.max(0.0);
    (
        [p(n[0]), p(n[1]), p(-n[2]), 1.0],
        [p(-n[0]), p(-n[1]), p(n[2]), 0.0],
    )
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

fn near3(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5)
}

#[test]
fn the_pseudo_normal_is_the_maps_differences_and_front_where_they_are_equal() {
    let (a, b) = sphere_maps(unit([0.6, 0.0, 0.8]));
    assert!(near3(pseudo_normal(a, b), [0.6, 0.0, 0.8]));
    let (a, b) = sphere_maps([0.0, -1.0, 0.0]);
    assert!(near3(pseudo_normal(a, b), [0.0, -1.0, 0.0]));
    let flat = [0.5, 0.5, 0.5, 1.0];
    assert_eq!(pseudo_normal(flat, flat), [0.0, 0.0, 1.0]);
}

/// One white light `f` bright from unit direction `l`.
fn sample_from(l: [f32; 3], f: f32) -> LightSample {
    let p = |v: f32| v.max(0.0) * f;
    LightSample {
        undirected: [0.0; 3],
        color: [f; 3],
        intensity: f,
        plus: [p(l[0]), p(l[1]), p(l[2])],
        minus: [p(-l[0]), p(-l[1]), p(-l[2])],
    }
}

#[test]
fn one_light_shades_like_lambert_where_normal_and_light_share_an_octant() {
    let lambert = |n: [f32; 3], l: [f32; 3]| (n[0] * l[0] + n[1] * l[1] + n[2] * l[2]).max(0.0);
    let pairs = [
        ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        (unit([0.6, 0.8, 0.0]), [1.0, 0.0, 0.0]),
        (unit([0.6, 0.8, 0.0]), unit([0.6, 0.8, 0.0])),
        (unit([0.3, 0.4, 0.8]), unit([0.5, 0.1, 0.7])),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
    ];
    for (n, l) in pairs {
        let (a, b) = sphere_maps(n);
        let shaded = six_way_light([0.0; 3], &sample_from(l, 2.0), a, b);
        let expected = 2.0 * lambert(n, l);
        assert!(near3(shaded, [expected; 3]), "{n:?} {l:?}: {shaded:?}");
    }
}

#[test]
fn normal_art_reads_its_height_as_no_light() {
    use engine_render::light::normal_art_light;
    let a = [0.6, 0.0, 0.0, 1.0];
    let b = [0.0, 0.0, 0.8, 0.0];
    let sample = sample_from([1.0, 0.0, 0.0], 2.0);
    let flat = normal_art_light([0.1; 3], &sample, a, b);
    let tall = normal_art_light([0.1; 3], &sample, [0.6, 0.0, 1.0, 1.0], b);
    assert_eq!(flat, tall);
    assert_eq!(flat, six_way_light([0.1; 3], &sample, a, b));
}

#[test]
fn opposite_lights_light_both_sides_instead_of_cancelling() {
    let both = sample_from([1.0, 0.0, 0.0], 1.0).add(&sample_from([-1.0, 0.0, 0.0], 1.0));
    for n in [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]] {
        let (a, b) = sphere_maps(n);
        assert!(
            near3(six_way_light([0.0; 3], &both, a, b), [1.0; 3]),
            "{n:?}"
        );
    }
    let (a, b) = sphere_maps([0.0, 0.0, 1.0]);
    assert!(
        near3(six_way_light([0.0; 3], &both, a, b), [0.0; 3]),
        "the face, side-on"
    );
}

#[test]
fn undirected_light_goes_through_the_front_map_and_flat_texels_take_it_all() {
    let sample = LightSample {
        undirected: [0.5, 0.25, 0.0],
        ..sample_from([1.0, 0.0, 0.0], 1.0)
    };
    // Facing partly away from the viewer, with a front map of 0.5; the light from the right
    // adds the normal's x.
    let n = unit([0.6, 0.0, 0.8]);
    let (a, mut b) = sphere_maps(n);
    b[2] = 0.5;
    let ambient = [0.1, 0.1, 0.1];
    let shaded = six_way_light(ambient, &sample, a, b);
    let lit = pseudo_normal(a, b)[0];
    assert!(
        near3(shaded, [0.3 + lit, 0.175 + lit, 0.05 + lit]),
        "{shaded:?}"
    );
    // No maps: everything adds up, as before maps.
    let flat = six_way_light(ambient, &sample, [0.0; 4], [0.0; 4]);
    assert!(near3(flat, [1.6, 1.35, 1.1]), "{flat:?}");
}

#[test]
fn the_emissive_mask_keeps_painted_texels_out_of_the_dark() {
    assert_eq!(
        texel_lit(1.0, [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 0.75]),
        0.25
    );
    assert_eq!(
        texel_lit(0.5, [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 0.0]),
        0.5
    );
    assert_eq!(
        texel_lit(1.0, [0.0; 4], [0.0, 0.0, 0.0, 1.0]),
        1.0,
        "only where maps are"
    );
}

#[test]
fn a_point_light_sample_points_toward_the_light_with_its_height() {
    let light = PointLight {
        height: 10.0,
        ..PointLight::new(Color::linear(1.0, 0.5, 0.25, 1.0), 100.0, 10.0)
    };
    // The light 10 to the right and 10 toward the viewer of the pixel, at y down.
    let s = point_light_sample(&light, (20.0, 5.0), 0.0, (10.0, 5.0));
    let f = falloff(10.0, 100.0, 10.0) as f32;
    let d = std::f32::consts::FRAC_1_SQRT_2 * f;
    assert!((s.intensity - f).abs() < 1e-6);
    assert!(near3(s.color, [f, 0.5 * f, 0.25 * f]));
    assert!(
        near3(s.plus, [d, 0.0, d]) && near3(s.minus, [0.0; 3]),
        "{s:?}"
    );
    // Above the pixel (smaller y) is up; behind the art is away from the viewer.
    let behind = PointLight {
        height: -10.0,
        ..light
    };
    let s = point_light_sample(&behind, (10.0, -5.0), 0.0, (10.0, 5.0));
    assert!(
        near3(s.plus, [0.0, d, 0.0]) && near3(s.minus, [0.0, 0.0, d]),
        "{s:?}"
    );
}

#[test]
fn a_lights_height_must_be_finite_and_reaches_its_instance() {
    let light = PointLight {
        height: f64::NAN,
        ..PointLight::new(Color::WHITE, 10.0, 1.0)
    };
    assert!(light.check().unwrap_err().contains("height"));
    let mut scene = zoomed();
    let raised = PointLight {
        height: 6.0,
        ..PointLight::new(Color::WHITE, 10.0, 1.0)
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(raised)),
        Transform::IDENTITY,
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), region, |_| true, no_text);
    assert_eq!(
        b.light_instances[0].color[3], 12.0,
        "times the zoom, in viewport pixels"
    );
}

// Specular glints (`DECISIONS.md`, "Specular glints").

#[test]
fn gloss_is_checked_and_reaches_the_draw_item() {
    use engine_render::light::Gloss;
    let good = Gloss {
        strength: 0.8,
        sharpness: 24.0,
    };
    assert_eq!(good.check(), Ok(()));
    for bad in [
        Gloss {
            strength: -0.1,
            ..good
        },
        Gloss {
            strength: f32::NAN,
            ..good
        },
        Gloss {
            sharpness: 0.5,
            ..good
        },
        Gloss {
            sharpness: f32::INFINITY,
            ..good
        },
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    assert_eq!(scene.set_gloss(node, Some(good)), Ok(true));
    let bad = Gloss {
        sharpness: 0.0,
        ..good
    };
    assert!(scene.set_gloss(node, Some(bad)).is_err());
    let frame = scene.frame(1.0, VIEWPORT);
    assert_eq!(frame.world.items[0].gloss, Some(good));
    scene.set_gloss(node, None).unwrap();
    assert_eq!(scene.frame(1.0, VIEWPORT).world.items[0].gloss, None);
}

#[test]
fn a_highlight_peaks_where_the_surface_faces_halfway_to_the_light() {
    use engine_render::light::highlight;
    let s = std::f32::consts::FRAC_1_SQRT_2;
    // Light from the right: the half-vector leans 45° right of the viewer.
    let right = [1.0, 0.0, 0.0];
    let facing_half = [s, 0.0, s];
    assert!((highlight(facing_half, right, 16.0) - 1.0).abs() < 1e-5);
    // Facing the viewer: cos 45° to the half-vector, raised to the sharpness.
    let front = [0.0, 0.0, 1.0];
    let want = engine_core::math::pow(s as f64, 16.0) as f32;
    assert!((highlight(front, right, 16.0) - want).abs() < 1e-5);
    // Sharper is smaller off the peak, the same on it.
    assert!(highlight(front, right, 64.0) < highlight(front, right, 16.0));
    assert!((highlight(facing_half, right, 64.0) - 1.0).abs() < 1e-5);
    // Facing away from the half-vector, and light from straight behind: none.
    assert_eq!(highlight([-s, 0.0, -s], right, 8.0), 0.0);
    assert_eq!(highlight(front, [0.0, 0.0, -1.0], 8.0), 0.0);
}

#[test]
fn the_point_lights_mean_direction_comes_from_their_half_axes() {
    use engine_render::light::{LightSample, mean_direction, point_light_sample};
    let light = PointLight {
        height: 10.0,
        ..PointLight::new(Color::WHITE, 100.0, 10.0)
    };
    let s = point_light_sample(&light, (20.0, 5.0), 0.0, (10.0, 5.0));
    let d = mean_direction(&s);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    assert!(near3(d, [h, 0.0, h]), "{d:?}");
    // No light, and two that cancel: straight toward the viewer.
    assert_eq!(mean_direction(&LightSample::default()), [0.0, 0.0, 1.0]);
    let left = point_light_sample(
        &PointLight::new(Color::WHITE, 100.0, 10.0),
        (0.0, 5.0),
        0.0,
        (10.0, 5.0),
    );
    let right = point_light_sample(
        &PointLight::new(Color::WHITE, 100.0, 10.0),
        (20.0, 5.0),
        0.0,
        (10.0, 5.0),
    );
    assert_eq!(mean_direction(&left.add(&right)), [0.0, 0.0, 1.0]);
}

#[test]
fn point_specular_shows_only_on_mapped_lit_texels_in_the_lights_colour() {
    use engine_render::light::{Gloss, highlight, point_light_sample, point_specular};
    let light = PointLight {
        height: 10.0,
        ..PointLight::new(Color::linear(1.0, 0.5, 0.25, 1.0), 100.0, 10.0)
    };
    let s = point_light_sample(&light, (20.0, 5.0), 0.0, (10.0, 5.0));
    let gloss = Gloss {
        strength: 2.0,
        sharpness: 8.0,
    };
    // Maps facing the viewer (equal sides), not emissive.
    let a = [0.5, 0.5, 0.5, 1.0];
    let b = [0.5, 0.5, 0.5, 0.0];
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let peak = 2.0 * highlight([0.0, 0.0, 1.0], [h, 0.0, h], 8.0);
    let got = point_specular(&s, a, b, gloss);
    assert!(near3(got, s.color.map(|c| c * peak)), "{got:?}");
    // Without maps, and fully emissive: none.
    assert_eq!(point_specular(&s, [0.5, 0.5, 0.5, 0.0], b, gloss), [0.0; 3]);
    assert_eq!(point_specular(&s, a, [0.5, 0.5, 0.5, 1.0], gloss), [0.0; 3]);
    // No strength: none.
    let dull = Gloss {
        strength: 0.0,
        ..gloss
    };
    assert_eq!(point_specular(&s, a, b, dull), [0.0; 3]);
}
