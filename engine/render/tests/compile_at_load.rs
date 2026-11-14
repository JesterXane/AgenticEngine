//! Shaders compile at game load (`DECISIONS.md`, 2026-11-14, "Track G, the first-hit stall:
//! shaders compile at game load"): once [`Renderer::compile_pipelines`] has run, the first frame
//! drawing each kind of thing (particles above all, whose vertex shader took 2.7 s in FXC on the
//! first hit in harvest-1621) makes no pipeline, on the pinned software rasterizers.
//!
//! Written before the code was finished; run natively on WARP and lavapipe.

#![cfg(not(target_arch = "wasm32"))]

#[allow(
    dead_code,
    reason = "this file draws a few of each kind of the shared scenes"
)]
mod common;

#[path = "common/ground.rs"]
mod ground_scenes;

use engine_render::color::Color;
use engine_render::glint::Glint;
use engine_render::gpu::{Gpu, Target};
use engine_render::groups::LayerGroup;
use engine_render::particles::Emitter;
use engine_render::renderer::Renderer;
use engine_render::scene::{Opaque, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shafts::Shaft;
use engine_render::spectacle::{Place, Puff, puff};
use engine_render::transform::Transform;
use engine_render::water::Water;
use engine_testkit::pixels::gpu;

/// A case: what it draws, and how, into a renderer that compiled at load.
type Case = (&'static str, fn(&Gpu, &mut Renderer, &Target));

fn draw(gpu: &Gpu, renderer: &mut Renderer, target: &Target, scene: &Scene) {
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    renderer.render(
        gpu,
        &scene.frame(1.0, viewport),
        viewport,
        target,
        Color::BLACK,
    );
}

/// The cartoon puff and a plain emitter, nothing else: the frame that stalled.
fn particles(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((48.0, 32.0), 1.0));
    puff(
        &mut scene,
        Place::world((40.0, 30.0), 0),
        1.0,
        &Puff {
            size: 30.0,
            ..Puff::default()
        },
    );
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Particles(Emitter::new(1, 30.0, 1.0)),
        Transform::at(60.0, 30.0),
    );
    scene.teleport_time(1.1);
    draw(gpu, renderer, target, &scene);
}

/// Every item kind and the per-group features at once, in two layer groups (one full-scale with a
/// depth pass, one at half scale, so one sample) and the screen pass: sprites marked opaque,
/// particles, glints, water and a light shaft.
fn mixed(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    let mut near = LayerGroup::new(0..=0);
    near.depth_pass = true;
    let mut far = LayerGroup::new(1..=1);
    far.scale = 0.5;
    renderer.set_groups(vec![far, near]).unwrap();
    let mut scene = Scene::new();
    scene.teleport_view(View::new((48.0, 32.0), 1.0));
    let sprite = Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size: (20.0, 20.0),
        anchor: (0.5, 0.5),
        tint: Color::WHITE,
    });
    for (layer, pass) in [(0, Pass::World), (1, Pass::World), (0, Pass::Screen)] {
        let s = scene.add(pass, None, layer, sprite, Transform::at(30.0, 30.0));
        if pass == Pass::World && layer == 0 {
            assert!(scene.set_opaque(s, Some(Opaque::Lying { raised: 0.0 })));
        }
        for visual in [
            Visual::Particles(Emitter::new(2, 30.0, 1.0)),
            Visual::Glint(Glint::new(6.0, 1)),
        ] {
            scene.add(pass, None, layer, visual, Transform::at(50.0, 30.0));
        }
    }
    for layer in [0, 1] {
        for visual in [
            Visual::Water(Water::new((60.0, 20.0))),
            Visual::Shaft(Shaft::new(10.0)),
        ] {
            scene.add(Pass::World, None, layer, visual, Transform::at(20.0, 40.0));
        }
    }
    scene.teleport_time(1.1);
    draw(gpu, renderer, target, &scene);
}

/// The projective ground, in its own first-person view.
fn ground(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    renderer
        .add_ground_texture(gpu, ground_scenes::FLOOR, &ground_scenes::quadrants())
        .unwrap();
    let view = ground_scenes::eye_view(0.0, 0.0, 0.0, 0.1);
    let scene = ground_scenes::scene(view, ground_scenes::floor(1.0e5, 1.0e5, 4.0));
    draw(gpu, renderer, target, &scene);
}

fn cases() -> Vec<Case> {
    vec![
        ("particles", particles),
        ("mixed", mixed),
        ("ground", ground),
        ("sprites", |g, r, t| {
            common::draw_sprite_scene(g, r, t);
        }),
        ("meshes", |g, r, t| {
            common::add_shapes(g, r);
            common::draw_shape_scene(g, r, t);
        }),
        ("text", |g, r, t| {
            common::add_texts(g, r);
            common::draw_text_scene(g, r, t);
        }),
        ("groups", |g, r, t| {
            common::draw_group_scene(g, r, t);
        }),
        ("lights", |g, r, t| {
            common::draw_lit_scene(g, r, t);
        }),
        ("six-way lights", |g, r, t| {
            common::draw_six_way_scene(g, r, t);
        }),
        ("bloom", |g, r, t| common::draw_bloom_scene(g, r, t, true)),
        ("finish", common::draw_finish_scene),
        ("distortion", |g, r, t| {
            common::draw_motion_scene(g, r, t, true)
        }),
        ("motion blur", |g, r, t| {
            common::draw_motion_blur_scene(g, r, t, true, true)
        }),
        ("halos", common::gi::draw_halos),
        ("gi", common::gi::draw_gi_lit_scene),
        ("gi across a depth gap", |g, r, t| {
            common::gi::draw_gi_depth_light(g, r, t, Some(0.5))
        }),
    ]
}

#[test]
fn after_compiling_at_load_no_frame_makes_a_pipeline() {
    for r in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(r).unwrap();
        for (samples, hdr) in [(4, true), (1, false)] {
            for (name, case) in cases() {
                let mut renderer = common::renderer(&gpu, samples);
                renderer.set_hdr(&gpu, hdr).unwrap();
                renderer.compile_pipelines(&gpu);
                let target = Target::new(&gpu, (96, 64));
                case(&gpu, &mut renderer, &target);
                assert_eq!(
                    renderer.frame_pipelines(),
                    0,
                    "{r:?}, {samples} samples, HDR {hdr}: the first {name} frame made pipelines"
                );
            }
        }
    }
}

#[test]
fn without_compiling_at_load_a_frame_makes_its_own() {
    // The check above can fail: a renderer that didn't compile at load makes its pipelines in
    // its first frames.
    let gpu = gpu(engine_testkit::pixels::native_rasterizers()[0]).unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    renderer.set_hdr(&gpu, true).unwrap();
    let target = Target::new(&gpu, (96, 64));
    particles(&gpu, &mut renderer, &target);
    assert!(renderer.frame_pipelines() > 0);
}

#[test]
fn turning_hdr_off_after_load_compiles_at_once() {
    let gpu = gpu(engine_testkit::pixels::native_rasterizers()[0]).unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    renderer.set_hdr(&gpu, true).unwrap();
    renderer.compile_pipelines(&gpu);
    renderer.set_hdr(&gpu, false).unwrap();
    let target = Target::new(&gpu, (96, 64));
    mixed(&gpu, &mut renderer, &target);
    assert_eq!(renderer.frame_pipelines(), 0);
}
