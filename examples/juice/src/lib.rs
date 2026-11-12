//! 3c's gate scene (`DECISIONS.md`, "3c plan"): juice and effects, built a step at a time. So far
//! step 3's sub-emitters: a firework whose shells rise and die, bursting sparks where they die,
//! and the sparks bursting embers where they die (`DECISIONS.md`, "3c step 3, sub-emitters").
//! Step 4 adds rain: drops bounce once on a floor at the launch height, lie there as splats,
//! and splash where they first hit (`DECISIONS.md`, "3c step 4, collision and splats"). Step 5
//! adds ribbons: comet tails behind the shells and a rope of rising smoke (`DECISIONS.md`, "3c
//! step 5, ribbons, trails and smears"), and a swinging blade leaving a trail from its tip. The
//! settings are my choices, for a readable scene.

use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::light::LightRange;
use engine_render::particles::{
    Burst, Collide, Emitter, FireLights, Response, Ribbon, RibbonKind, RibbonTexture, Spawn,
    Trigger,
};
use engine_render::scene::{MeshId, NodeId, Pass, Scene, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape};
use engine_render::trail::Trail;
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

/// Where the rain falls from (`DECISIONS.md`, "3c step 4, collision and splats").
pub const RAIN: (f64, f64) = (110.0, 40.0);

/// Drops: 6 a second along a line, falling onto the floor at the launch height, bouncing once
/// and lying there as splats.
pub fn drop() -> Emitter {
    let blue = Color::linear(0.5, 0.7, 1.0, 1.0);
    Emitter {
        spawn: Spawn::Line { length: 140.0 },
        velocity: (15.0, 120.0),
        speed_spread: 0.2,
        streak: 0.02,
        gravity: (0.0, 200.0),
        size: (4.0, 3.0),
        color: (blue, Color::linear(0.1, 0.15, 0.3, 1.0)),
        glow: true,
        collide: Some(Collide {
            point: (0.0, LAUNCH.1 - RAIN.1),
            normal: (0.0, -1.0),
            response: Response::Bounce {
                restitution: 0.3,
                friction: 0.2,
            },
            splat: 0.03,
        }),
        ..Emitter::new(0x5eed_0004, 6.0, 3.0)
    }
}

/// Splashes: 3 where each drop first hits the floor, thrown up and falling back.
pub fn splash() -> Emitter {
    let pale = Color::linear(0.7, 0.85, 1.0, 1.0);
    Emitter {
        velocity: (0.0, -70.0),
        spread: 1.0,
        speed_spread: 0.4,
        gravity: (0.0, 200.0),
        size: (3.0, 2.0),
        color: (pale, pale),
        glow: true,
        burst: Some(Burst {
            trigger: Trigger::Hit,
            count: 3,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ..Emitter::new(0x5eed_0005, 1.0, 0.4)
    }
}
/// Where the blade turns about (`DECISIONS.md`, "3c step 5, ribbons, trails and smears").
pub const PIVOT: (f64, f64) = (360.0, 100.0);

/// The blade at scene time `t`: an empty node at [`PIVOT`] swinging back and forth through
/// 3 radians a little over once a second; its tip is 45 units out along its x.
pub fn blade_at(t: f64) -> Transform {
    Transform {
        rotation: 1.5 * engine_core::math::sin(4.0 * t),
        ..Transform::at(PIVOT.0, PIVOT.1)
    }
}

/// The blade's swipe: a glowing cyan trail from its tip over the last 0.2 s, 6 wide at the
/// head, thinning and fading to nothing.
pub fn swipe() -> Trail {
    Trail {
        offset: (45.0, 0.0),
        width: (6.0, 0.0),
        glow: true,
        ..Trail::new(0.2, Color::linear(0.3, 0.9, 1.0, 1.0))
    }
}

/// Where the smoke rises from (`DECISIONS.md`, "3c step 5, ribbons, trails and smears").
pub const SMOKE: (f64, f64) = (290.0, 252.0);

/// Comet tails: the shells' own particles (same seed and settings), each drawing its path over
/// the last 0.3 s as a trail that thins and fades.
pub fn tail() -> Emitter {
    Emitter {
        ribbon: Some(Ribbon {
            kind: RibbonKind::Trail {
                seconds: 0.3,
                points: 8,
            },
            width: (3.0, 0.5),
            fade: 0.9,
            texture: RibbonTexture::Stretch,
        }),
        ..shell()
    }
}

/// Smoke: 12 puffs a second rising and bent by a sideways wind, joined in birth order into one
/// rope that widens and fades as it rises. Each puff's own randomness is small, so the rope
/// stays smooth.
pub fn smoke() -> Emitter {
    let grey = Color::linear(0.35, 0.35, 0.4, 1.0);
    Emitter {
        velocity: (0.0, -45.0),
        spread: 0.02,
        gravity: (8.0, 0.0),
        size: (2.0, 2.0),
        color: (grey, Color::linear(0.05, 0.05, 0.06, 0.0)),
        glow: true,
        ribbon: Some(Ribbon {
            kind: RibbonKind::Rope,
            width: (2.0, 9.0),
            fade: 0.8,
            texture: RibbonTexture::Stretch,
        }),
        ..Emitter::new(0x5eed_0006, 12.0, 4.0)
    }
}

/// The names of the drawn emitters, in [`chains`]' order.
pub const NAMES: [&str; 7] = [
    "shells", "sparks", "embers", "drops", "splashes", "tails", "smoke",
];

/// Each drawn emitter's chain (itself, then its ancestors), as
/// [`engine_render::particles::plan`] takes it, in [`NAMES`]' order.
pub fn chains() -> [Vec<Emitter>; 7] {
    [
        vec![shell()],
        vec![spark(), shell()],
        vec![ember(), spark(), shell()],
        vec![drop()],
        vec![splash(), drop()],
        vec![tail()],
        vec![smoke()],
    ]
}

/// Where each chain's particles are placed in the world: its root node's place.
pub const ORIGINS: [(f64, f64); 7] = [LAUNCH, LAUNCH, LAUNCH, RAIN, RAIN, LAUNCH, SMOKE];

/// The scene at time `time`, untoned and undithered so colours read as set: the shell node at
/// [`LAUNCH`], the spark node under it and the ember node under that; the drop node at [`RAIN`]
/// and the splash node under it; the shells' tails at [`LAUNCH`] and the smoke at [`SMOKE`].
/// Its emitter nodes are in [`NAMES`]' order; then the blade, at [`PIVOT`], with its trail.
pub fn scene(time: f64) -> (Scene, [NodeId; 7], NodeId) {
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
    let rain = Transform::at(RAIN.0, RAIN.1);
    let d = scene.add(Pass::World, None, 0, Visual::Particles(drop()), rain);
    let p = scene.add(
        Pass::World,
        Some(d),
        0,
        Visual::Particles(splash()),
        Transform::IDENTITY,
    );
    let t = scene.add(Pass::World, None, 0, Visual::Particles(tail()), at);
    let smoke_at = Transform::at(SMOKE.0, SMOKE.1);
    let m = scene.add(Pass::World, None, 0, Visual::Particles(smoke()), smoke_at);
    // The blade: stepped at 60 a second for half a second up to `time`, so its trail has the
    // history a game's steps would give it.
    let start = time - 0.5;
    scene.teleport_time(start);
    let b = scene.add(Pass::World, None, 0, Visual::Group, blade_at(start));
    scene.set_trail(b, Some(swipe())).expect("a valid trail");
    for step in 1..=30 {
        let at = start + step as f64 / 60.0;
        scene.begin_step();
        scene.set_time(at);
        scene.set_transform(b, blade_at(at));
    }
    scene.add(Pass::World, None, -1, ground_visual(), ground_at(LAUNCH.1));
    (scene, [s, k, e, d, p, t, m], b)
}

/// The lit wall's mesh ([`wall`]): the renderer must have it to draw [`fire_scene`].
pub const WALL: MeshId = MeshId(1);

/// A plain grey wall wider than the view, for lights to show on.
pub fn wall() -> Shape {
    Shape {
        parts: vec![Part::fill(
            Path::rect(WALL_RECT.0, WALL_RECT.1, WALL_RECT.2, WALL_RECT.3),
            Paint::Solid(Color::linear(0.5, 0.5, 0.5, 1.0)),
        )],
        pen: None,
    }
}

/// Where the campfire burns (`DECISIONS.md`, "3c step 6, fire lights").
pub const CAMPFIRE: (f64, f64) = (240.0, 200.0);

/// A campfire: 160 flames a second rising and fading, glowing, giving 3 fire lights with
/// `lights` (none without).
pub fn campfire(lights: bool) -> Emitter {
    Emitter {
        spawn: Spawn::Box { size: (40.0, 4.0) },
        velocity: (0.0, -50.0),
        spread: 0.3,
        speed_spread: 0.4,
        gravity: (0.0, -20.0),
        drag: 0.5,
        wobble: (4.0, 1.5),
        size: (6.0, 1.5),
        color: (
            Color::linear(1.0, 0.55, 0.15, 1.0),
            Color::linear(0.4, 0.05, 0.0, 1.0),
        ),
        glow: true,
        lights: lights.then_some(FireLights {
            count: 3,
            strength: 0.015,
            radius: 160.0,
        }),
        ..Emitter::new(0x5eed_0007, 160.0, 1.0)
    }
}

/// The campfire in front of the lit wall at `time`, with or without its lights, in a dark room
/// (a dim ambient), untoned and undithered: the wall node, then the fire node.
pub fn fire_scene(time: f64, lights: bool) -> (Scene, [NodeId; 2]) {
    let mut scene = Scene::new();
    scene
        .teleport_finish(Finish {
            tone_map: false,
            dither: false,
            ..Finish::DEFAULT
        })
        .expect("a valid finish");
    scene
        .teleport_lighting(vec![LightRange::new(
            -50..=50,
            Color::linear(0.05, 0.05, 0.06, 1.0),
        )])
        .expect("a valid range");
    scene.teleport_view(View::new((VIEW.0 / 2.0, VIEW.1 / 2.0), 1.0));
    scene.teleport_time(time);
    let mesh = Visual::Mesh {
        mesh: WALL,
        tint: Color::WHITE,
    };
    let w = scene.add(Pass::World, None, -1, mesh, Transform::IDENTITY);
    let at = Transform::at(CAMPFIRE.0, CAMPFIRE.1);
    let f = scene.add(
        Pass::World,
        None,
        0,
        Visual::Particles(campfire(lights)),
        at,
    );
    (scene, [w, f])
}

/// When the spectacle scene's explosion and hit go off (`DECISIONS.md`, "3c step 7, spectacle
/// presets"): just before the shots' times.
pub const BLAST_AT: f64 = 3.2;
pub const HIT_AT: f64 = 4.0;

/// Where the orb circles: its centre and radius.
pub const ORBIT: ((f64, f64), f64) = ((360.0, 90.0), 40.0);

/// The orb's place at scene time `t`: once round its orbit every 2 seconds.
pub fn orb_at(t: f64) -> Transform {
    let a = std::f64::consts::PI * t;
    let ((cx, cy), r) = ORBIT;
    Transform::at(
        cx + r * engine_core::math::cos(a),
        cy + r * engine_core::math::sin(a),
    )
}

/// The four spectacle presets at scene time `time`: an explosion over a floor, a hit on the
/// ground, a fire, and a magic orb circling (stepped at 60 a second for half a second up to
/// `time`, so its trail has a history). Untoned and undithered, in the dark.
pub fn spectacle_scene(time: f64) -> Scene {
    use engine_render::spectacle::{
        Explosion, Fire, Impact, Magic, Place, explosion, fire, impact, magic,
    };
    let mut scene = Scene::new();
    scene
        .teleport_finish(Finish {
            tone_map: false,
            dither: false,
            ..Finish::DEFAULT
        })
        .expect("a valid finish");
    scene.teleport_view(View::new((VIEW.0 / 2.0, VIEW.1 / 2.0), 1.0));
    explosion(
        &mut scene,
        Place::world((120.0, 160.0), 0),
        BLAST_AT,
        // Its floor is the ground the other presets stand on (y 250).
        &Explosion {
            floor: Some(90.0),
            ..Explosion::default()
        },
    );
    impact(
        &mut scene,
        Place::world((300.0, 250.0), 0),
        HIT_AT,
        &Impact::default(),
    );
    fire(
        &mut scene,
        Place::world((420.0, 250.0), 0),
        &Fire::default(),
    );
    let start = time - 0.5;
    scene.teleport_time(start);
    let orb = magic(&mut scene, Place::world((0.0, 0.0), 1), &Magic::default());
    scene.teleport(orb.nodes[0], orb_at(start));
    for step in 1..=30 {
        let at = start + step as f64 / 60.0;
        scene.begin_step();
        scene.set_time(at);
        scene.set_transform(orb.nodes[0], orb_at(at));
    }
    scene.add(Pass::World, None, -1, ground_visual(), ground_at(250.0));
    scene
}

/// The lit wall's rectangle in world units (left, top, width, height): bounded, with dark around
/// it, so a node flash shows on it alone and a shake shows against its edges.
pub const WALL_RECT: (f32, f32, f32, f32) = (40.0, 30.0, 400.0, 230.0);

/// The ground's mesh ([`ground`]): the renderer must have it to draw the scenes' ground.
pub const GROUND: MeshId = MeshId(2);

/// A dark ground strip, its top edge at the node's origin, wider than the view.
pub fn ground() -> Shape {
    Shape {
        parts: vec![Part::fill(
            Path::rect(-50.0, 0.0, 600.0, 120.0),
            Paint::Solid(Color::linear(0.08, 0.06, 0.05, 1.0)),
        )],
        pen: None,
    }
}

fn ground_visual() -> Visual {
    Visual::Mesh {
        mesh: GROUND,
        tint: Color::WHITE,
    }
}

/// The ground's node place for a floor at `y`: its top edge a hair below, so particles lying on
/// the floor are drawn over the floor line, not into the strip.
pub fn ground_at(y: f64) -> Transform {
    Transform::at(0.0, y + 1.0)
}
