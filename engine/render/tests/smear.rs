//! Smears (`DECISIONS.md`, "3c step 5, ribbons, trails and smears"): a fast sprite stretched
//! along its motion, or an artist's smear frame swapped in above its speed.

use engine_render::color::Color;
use engine_render::scene::{Clock, Pass, Rect, Scene, Sprite, TextureId, Visual};
use engine_render::smear::{Smear, SmearFrame, smeared};
use engine_render::transform::{Affine, Transform};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn sprite() -> Sprite {
    Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
        size: (10.0, 4.0),
        anchor: (0.5, 0.5),
        tint: Color::WHITE,
    }
}

fn frame(speed: f64, x: f64) -> SmearFrame {
    SmearFrame {
        speed,
        texture: TextureId(2),
        source: Rect {
            x,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
    }
}

#[test]
fn smears_are_checked() {
    assert_eq!(Smear::stretch(0.1).check(), Ok(()));
    assert!(Smear::stretch(-0.1).check().is_err());
    let bad = Smear {
        frames: vec![frame(f64::NAN, 0.0)],
        ..Smear::stretch(0.0)
    };
    assert!(bad.check().is_err());
}

#[test]
fn a_moving_sprite_stretches_along_its_motion_about_its_origin() {
    let at = Transform::at(100.0, 50.0).matrix();
    // 10 wide along x moving right at 200: longer by 200 × 0.05 = 10, so twice as long.
    let (s, t) = smeared(&Smear::stretch(0.05), sprite(), at, (200.0, 0.0));
    assert_eq!(s, sprite());
    assert!(close(t.m[0], 2.0) && close(t.m[3], 1.0), "{t:?}");
    assert_eq!(t.apply((0.0, 0.0)), (100.0, 50.0), "about its origin");
    // Moving down: 4 tall along y, longer by 10, so 3.5 times as tall.
    let (_, t) = smeared(&Smear::stretch(0.05), sprite(), at, (0.0, 200.0));
    assert!(close(t.m[0], 1.0) && close(t.m[3], 3.5), "{t:?}");
    // Still, or not stretching: unchanged.
    assert_eq!(
        smeared(&Smear::stretch(0.05), sprite(), at, (0.0, 0.0)).1,
        at
    );
    assert_eq!(
        smeared(&Smear::stretch(0.0), sprite(), at, (200.0, 0.0)).1,
        at
    );
}

#[test]
fn an_artist_frame_wins_above_its_speed() {
    let smear = Smear {
        frames: vec![frame(100.0, 8.0), frame(300.0, 16.0)],
        ..Smear::stretch(0.05)
    };
    let at = Affine::IDENTITY;
    // Below every frame: stretched.
    let (s, t) = smeared(&smear, sprite(), at, (50.0, 0.0));
    assert_eq!(s, sprite());
    assert!(t.m[0] > 1.0);
    // Past the first: its art, not stretched.
    let (s, t) = smeared(&smear, sprite(), at, (150.0, 0.0));
    assert_eq!((s.texture, s.source.x), (TextureId(2), 8.0));
    assert_eq!(s.size, sprite().size, "its size and anchor stay");
    assert_eq!(t, at);
    // Past both: the faster one.
    let (s, _) = smeared(&smear, sprite(), at, (0.0, -400.0));
    assert_eq!(s.source.x, 16.0);
}

#[test]
fn a_scene_gives_a_smeared_node_its_speed_over_the_step() {
    let mut scene = Scene::new();
    let n = scene.add(
        Pass::World,
        None,
        0,
        Visual::Sprite(sprite()),
        Transform::IDENTITY,
    );
    assert_eq!(scene.set_smear(n, Some(Smear::stretch(0.05))), Ok(true));
    scene.begin_step();
    scene.set_time(0.05);
    scene.set_transform(n, Transform::at(10.0, 0.0));
    let frame = scene.frame(1.0, (100.0, 100.0));
    let item = &frame.world.items[0];
    assert_eq!(item.velocity, (200.0, 0.0), "10 units in 0.05 s");
    assert!(item.smear.is_some());
    // Hitstop: the clock holds, so it has no speed and no smear.
    scene.begin_step();
    scene.set_transform(n, Transform::at(20.0, 0.0));
    let frame = scene.frame(1.0, (100.0, 100.0));
    assert_eq!(frame.world.items[0].velocity, (0.0, 0.0));
    // On real time it keeps its speed through hitstop.
    scene.set_clock(n, Some(Clock::Real));
    scene.begin_step();
    scene.set_real_time(0.1);
    scene.set_transform(n, Transform::at(30.0, 0.0));
    let frame = scene.frame(1.0, (100.0, 100.0));
    assert!(close(frame.world.items[0].velocity.0, 100.0));
}
