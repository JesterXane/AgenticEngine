//! Motion blur (`DECISIONS.md`, "Motion blur"): its settings, the previous and current step
//! transforms and views the frame carries, the step motion in instances, and the blur's taps.

use engine_render::batch::{Region, batch};
use engine_render::color::Color;
use engine_render::groups::{LayerGroup, split, validate};
use engine_render::motion::{MotionBlur, motion_taps, step_motion, velocity};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::text::TextLayout;
use engine_render::transform::{Affine, Transform};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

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
    })
}

fn no_text(_: TextId, _: f64) -> Option<(&'static TextLayout, u32)> {
    None
}

#[test]
fn motion_blur_is_off_by_default_and_checked() {
    assert!(!MotionBlur::OFF.is_on());
    assert_eq!(Scene::default().motion_blur(), MotionBlur::OFF);
    let on = MotionBlur::new(0.5);
    assert_eq!(on.samples, 4);
    assert!(on.is_on() && on.check().is_ok());
    for (blur, word) in [
        (
            MotionBlur {
                shutter: -0.1,
                ..on
            },
            "shutter",
        ),
        (MotionBlur { shutter: 2.5, ..on }, "shutter"),
        (MotionBlur { samples: 0, ..on }, "samples"),
        (MotionBlur { samples: 17, ..on }, "samples"),
    ] {
        assert!(blur.check().unwrap_err().contains(word), "{blur:?}");
    }
}

#[test]
fn the_scene_blends_motion_blur_and_cuts_its_samples() {
    let mut scene = Scene::default();
    scene.teleport_motion_blur(MotionBlur::new(0.0)).unwrap();
    scene.begin_step();
    scene
        .set_motion_blur(MotionBlur {
            samples: 8,
            ..MotionBlur::new(1.0)
        })
        .unwrap();
    let blur = scene.frame(0.5, VIEWPORT).motion_blur;
    assert_eq!((blur.shutter, blur.samples), (0.5, 8));
    assert!(scene.set_motion_blur(MotionBlur::new(f64::NAN)).is_err());
}

#[test]
fn frames_carry_each_items_step_transforms_and_views() {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (100.0, 50.0),
        zoom: 1.0,
    });
    let parent = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform::at(10.0, 0.0),
    );
    let child = scene.add(
        Pass::World,
        Some(parent),
        0,
        sprite(),
        Transform::at(5.0, 0.0),
    );
    scene.begin_step();
    scene.set_transform(parent, Transform::at(30.0, 0.0));
    scene.set_transform(child, Transform::at(6.0, 0.0));
    scene.set_view(View {
        center: (110.0, 50.0),
        zoom: 1.0,
    });
    let frame = scene.frame(0.25, VIEWPORT);
    let item = &frame.world.items[0];
    assert_eq!(
        item.previous.apply((0.0, 0.0)),
        (15.0, 0.0),
        "parent and child, previous"
    );
    assert_eq!(item.current.apply((0.0, 0.0)), (36.0, 0.0), "both current");
    assert_eq!(
        item.transform.apply((0.0, 0.0)),
        (20.25, 0.0),
        "drawn between"
    );
    assert_eq!(frame.views.0.center, (100.0, 50.0));
    assert_eq!(frame.views.1.center, (110.0, 50.0));
    assert_eq!(frame.world.views.0.apply((0.0, 0.0)), (0.0, 0.0));
    assert_eq!(frame.world.views.1.apply((0.0, 0.0)), (-10.0, 0.0));
    assert_eq!(frame.screen.views, (Affine::IDENTITY, Affine::IDENTITY));
}

#[test]
fn parallax_groups_see_both_step_views_through_their_factors() {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (100.0, 50.0),
        zoom: 1.0,
    });
    scene.add(Pass::World, None, -20, sprite(), Transform::IDENTITY);
    scene.begin_step();
    scene.set_view(View {
        center: (120.0, 50.0),
        zoom: 1.0,
    });
    let frame = scene.frame(1.0, VIEWPORT);
    let mut far = LayerGroup::new(-30..=-10);
    far.parallax = (0.5, 0.5);
    let groups = split(&frame, &validate(&[far]).unwrap(), VIEWPORT);
    let (before, after) = groups[0].frame.world.views;
    // At half parallax the camera's 20-unit pan moves the far layer 10 pixels.
    assert_eq!(before.apply((0.0, 0.0)).0 - after.apply((0.0, 0.0)).0, 10.0);
}

#[test]
fn the_step_motion_is_the_current_affine_less_the_previous() {
    let previous = Affine {
        m: [1.0, 0.0, 0.0, 1.0, 10.0, 5.0],
    };
    let current = Affine {
        m: [2.0, 0.0, 0.0, 1.0, 30.0, 5.0],
    };
    let motion = step_motion(previous, current);
    assert_eq!(motion, [1.0, 0.0, 0.0, 0.0, 20.0, 0.0]);
    // The unit quad's corners: its left edge moved 20, its right edge (scaled) 21.
    assert_eq!(velocity(&motion, (0.0, 0.0)), (20.0, 0.0));
    assert_eq!(velocity(&motion, (1.0, 1.0)), (21.0, 0.0));
}

#[test]
fn moving_sprites_carry_their_step_motion_in_viewport_pixels() {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (100.0, 50.0),
        zoom: 2.0,
    });
    let mover = scene.add(Pass::World, None, 0, sprite(), Transform::at(0.0, 0.0));
    scene.add(Pass::World, None, 0, sprite(), Transform::at(50.0, 0.0));
    scene.add(Pass::Screen, None, 0, sprite(), Transform::IDENTITY);
    scene.begin_step();
    scene.set_transform(mover, Transform::at(10.0, 0.0));
    let b = batch(&scene.frame(0.5, VIEWPORT), region, |_| true, no_text);
    // 10 world units at zoom 2.
    assert_eq!(b.instances[0].motion, [0.0, 0.0, 0.0, 0.0, 20.0, 0.0]);
    assert_eq!(b.instances[1].motion, [0.0; 6], "still");
    assert_eq!(b.instances[2].motion, [0.0; 6], "the screen pass");
}

#[test]
fn the_taps_span_the_motion_centred_on_the_pixel() {
    assert_eq!(motion_taps(1), [-0.5, 0.0, 0.5]);
    assert_eq!(motion_taps(2), [-0.5, -0.25, 0.0, 0.25, 0.5]);
    assert_eq!(motion_taps(4).len(), 9);
}
