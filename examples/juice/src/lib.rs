//! 3c's gate scene (`DECISIONS.md`, "3c plan"): juice and effects, built a step at a time. So far
//! step 3's sub-emitters: a firework whose shells rise and die, bursting sparks where they die,
//! and the sparks bursting embers where they die (`DECISIONS.md`, "3c step 3, sub-emitters").
//! The settings are my choices, for a readable burst.

use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::particles::{Burst, Emitter, Trigger};
use engine_render::scene::{NodeId, Pass, Scene, View, Visual};
use engine_render::transform::Transform;

/// The view in world units (and logical pixels at zoom 1).
pub const VIEW: (f64, f64) = (480.0, 270.0);

/// Where the shells rise from.
pub const LAUNCH: (f64, f64) = (240.0, 250.0);

/// Shells: 1.5 a second, rising fast and slowing, each living 1.2 s.
pub fn shell() -> Emitter {
    let gold = Color::linear(1.0, 0.8, 0.3, 1.0);
    Emitter {
        velocity: (0.0, -190.0),
        spread: 0.25,
        speed_spread: 0.15,
        gravity: (0.0, 90.0),
        size: (5.0, 4.0),
        color: (gold, gold),
        glow: true,
        ..Emitter::new(0x5eed_0001, 1.5, 1.2)
    }
}

/// Sparks: 24 where each shell dies, flung out all ways, keeping a third of the shell's
/// motion and its colour, falling as they fade.
pub fn spark() -> Emitter {
    let hot = Color::linear(1.0, 1.0, 1.0, 1.0);
    let cool = Color::linear(1.0, 0.3, 0.2, 1.0);
    Emitter {
        velocity: (70.0, 0.0),
        spread: std::f64::consts::PI,
        speed_spread: 0.3,
        gravity: (0.0, 50.0),
        drag: 0.8,
        size: (4.0, 2.0),
        color: (hot, cool),
        glow: true,
        burst: Some(Burst {
            trigger: Trigger::Death,
            count: 24,
            inherit_velocity: 0.3,
            inherit_color: true,
        }),
        ..Emitter::new(0x5eed_0002, 1.0, 0.8)
    }
}

/// Embers: 2 where each spark dies, drifting down and fading.
pub fn ember() -> Emitter {
    let warm = Color::linear(1.0, 0.5, 0.2, 1.0);
    Emitter {
        velocity: (0.0, 15.0),
        spread: 0.6,
        size: (3.0, 1.0),
        color: (warm, Color::linear(0.3, 0.05, 0.0, 1.0)),
        glow: true,
        burst: Some(Burst {
            trigger: Trigger::Death,
            count: 2,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ..Emitter::new(0x5eed_0003, 1.0, 0.5)
    }
}

/// Each drawn emitter's chain (itself, then its ancestors), shell, spark, ember, as
/// [`engine_render::particles::plan`] takes it.
pub fn chains() -> [Vec<Emitter>; 3] {
    [
        vec![shell()],
        vec![spark(), shell()],
        vec![ember(), spark(), shell()],
    ]
}

/// The firework at scene time `time`, untoned and undithered so colours read as set: the shell
/// node at [`LAUNCH`], the spark node under it and the ember node under that.
pub fn scene(time: f64) -> (Scene, [NodeId; 3]) {
    let mut scene = Scene::new();
    scene
        .teleport_finish(Finish {
            tone_map: false,
            dither: false,
            ..Finish::DEFAULT
        })
        .expect("a valid finish");
    scene.teleport_view(View::new((VIEW.0 / 2.0, VIEW.1 / 2.0), 1.0));
    scene.teleport_time(time);
    let at = Transform::at(LAUNCH.0, LAUNCH.1);
    let s = scene.add(Pass::World, None, 0, Visual::Particles(shell()), at);
    let k = scene.add(
        Pass::World,
        Some(s),
        0,
        Visual::Particles(spark()),
        Transform::IDENTITY,
    );
    let e = scene.add(
        Pass::World,
        Some(k),
        0,
        Visual::Particles(ember()),
        Transform::IDENTITY,
    );
    (scene, [s, k, e])
}
