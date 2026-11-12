//! The hunt-like scene: a clearing in a November wood at dusk, a campfire, a deer and a turkey,
//! seen through the engine's first-person eye (M5 steps 1 to 5 as built).
//!
//! Units: 1 world unit is 10 cm. The eye stands 16 units (1.6 m) high with a 50° vertical field of
//! view. On the floor plan x runs right and depth forward; the render's y points down, so the
//! ground is y = 0 and the eye's center is (x, -16).

use engine_core::first_person::EyePose;
use engine_core::vec::Vec3;
use engine_render::color::Color;
use engine_render::first_person::view_from_pose;
use engine_render::fog::Fog;
use engine_render::gi::{GiNode, Occlusion};
use engine_render::groups::LayerGroup;
use engine_render::light::{Light, LightRange, PointLight};
use engine_render::ramp::LayerRamp;
use engine_render::scene::{NodeId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::sort::LayerSort;
use engine_render::transform::Transform;
use std::f64::consts::PI;

pub const EYE_HEIGHT: f64 = 16.0;
/// The logical viewport every render is made for (stretched over the target).
pub const VIEWPORT: (f64, f64) = (640.0, 360.0);

pub const SKY: TextureId = TextureId(1);
pub const BAND: TextureId = TextureId(2);
pub const TREELINE: TextureId = TextureId(3);
pub const PINE: TextureId = TextureId(4);
pub const OAK: TextureId = TextureId(5);
pub const TUFT: TextureId = TextureId(6);
pub const STONE: TextureId = TextureId(7);
pub const DEER: TextureId = TextureId(8);
pub const TURKEY: TextureId = TextureId(9);
pub const FIRE: TextureId = TextureId(10);
pub const DISC: TextureId = TextureId(11);
pub const WHITE: TextureId = TextureId(12);

/// Texel sizes of each texture, for the sprites' source rectangles.
pub fn texture_size(id: TextureId) -> (u32, u32) {
    match id {
        SKY => (8, 256),
        BAND => (64, 256),
        TREELINE => (1024, 96),
        PINE => (96, 192),
        OAK => (128, 160),
        TUFT => (32, 24),
        STONE => (32, 20),
        DEER => (96, 80),
        TURKEY => (48, 48),
        FIRE => (32, 40),
        DISC => (64, 64),
        _ => (4, 4),
    }
}

/// The dusk's ambient (linear), on the billboard layers and as GI's sky.
pub const AMBIENT: [f32; 3] = [0.16, 0.16, 0.22];
/// The haze the depth fog fades to (linear): the colour of option C's band at the horizon.
pub const FOG: [f32; 3] = [0.19, 0.15, 0.125];
/// Depth fog: none at 150 units (15 m), 0.75 at 1,500 and beyond.
pub const FOG_DEPTHS: (f64, f64) = (150.0, 1500.0);
pub const FOG_AMOUNTS: (f64, f64) = (0.0, 0.75);

/// The campfire on the floor plan, and its light (linear colour, radius and core in world units).
pub const FIRE_AT: (f64, f64) = (25.0, 110.0);
pub const FIRE_LIGHT: [f32; 3] = [6.0, 3.0, 1.2];
pub const FIRE_RADIUS: f64 = 300.0;
pub const FIRE_CORE: f64 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Pine,
    Oak,
    Tuft,
    Stone,
    Deer,
    Turkey,
    Fire,
}

/// One standing thing on the floor plan: its art, foot position, size in world units, whether
/// it's mirrored, and its footprint for the floor plan's GI (radius, height; none: it neither
/// blocks nor bounces there).
#[derive(Clone, Copy, Debug)]
pub struct Thing {
    pub kind: Kind,
    pub x: f64,
    pub depth: f64,
    pub size: (f64, f64),
    pub flip: bool,
    pub footprint: Option<(f64, f64)>,
}

impl Thing {
    pub fn texture(&self) -> TextureId {
        match self.kind {
            Kind::Pine => PINE,
            Kind::Oak => OAK,
            Kind::Tuft => TUFT,
            Kind::Stone => STONE,
            Kind::Deer => DEER,
            Kind::Turkey => TURKEY,
            Kind::Fire => FIRE,
        }
    }
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}

/// The clearing's trees, ground cover, animals and fire, from a fixed seed.
pub fn layout() -> Vec<Thing> {
    let mut r = Lcg(0x5eed_1621);
    let mut v = Vec::new();
    let tree = |kind: Kind, x: f64, depth: f64, scale: f64, v: &mut Vec<Thing>| {
        let (w, h, trunk) = match kind {
            Kind::Pine => (44.0 * scale, 130.0 * scale, 2.2 * scale),
            _ => (70.0 * scale, 88.0 * scale, 3.2 * scale),
        };
        v.push(Thing {
            kind,
            x,
            depth,
            size: (w, h),
            flip: false,
            footprint: Some((trunk, h)),
        });
    };
    // The tree beside the path for the "close to a tree" pose.
    tree(Kind::Oak, -62.0, 168.0, 1.0, &mut v);
    let mut placed = 0;
    while placed < 56 {
        let x = r.range(-420.0, 420.0);
        let depth = r.range(40.0, 950.0);
        // Keep the clearing open: no trees within 45 units of the trail near the start or of the
        // fire.
        let near_trail = x.abs() < 45.0 && depth < 420.0;
        let (fx, fd) = (x - FIRE_AT.0, depth - FIRE_AT.1);
        if near_trail || fx * fx + fd * fd < 60.0 * 60.0 {
            continue;
        }
        let kind = if r.next() < 0.55 {
            Kind::Pine
        } else {
            Kind::Oak
        };
        let scale = r.range(0.8, 1.2);
        tree(kind, x, depth, scale, &mut v);
        placed += 1;
    }
    for _ in 0..260 {
        let s = r.range(0.8, 1.3);
        v.push(Thing {
            kind: Kind::Tuft,
            x: r.range(-320.0, 320.0),
            depth: r.range(8.0, 700.0),
            size: (6.0 * s, 4.5 * s),
            flip: r.next() < 0.5,
            footprint: None,
        });
    }
    for _ in 0..60 {
        let s = r.range(0.6, 1.6);
        v.push(Thing {
            kind: Kind::Stone,
            x: r.range(-300.0, 300.0),
            depth: r.range(10.0, 650.0),
            size: (5.0 * s, 3.2 * s),
            flip: r.next() < 0.5,
            footprint: Some((2.0 * s, 3.0 * s)),
        });
    }
    // A ring of stones round the fire.
    for i in 0..8 {
        let a = i as f64 * PI / 4.0;
        v.push(Thing {
            kind: Kind::Stone,
            x: FIRE_AT.0 + 6.0 * engine_core::math::cos(a),
            depth: FIRE_AT.1 + 6.0 * engine_core::math::sin(a),
            size: (3.5, 2.2),
            flip: i % 2 == 0,
            footprint: Some((1.4, 2.2)),
        });
    }
    v.push(Thing {
        kind: Kind::Fire,
        x: FIRE_AT.0,
        depth: FIRE_AT.1,
        size: (6.0, 7.5),
        flip: false,
        footprint: None,
    });
    v.push(Thing {
        kind: Kind::Deer,
        x: 70.0,
        depth: 270.0,
        size: (24.0, 20.0),
        flip: false,
        footprint: Some((5.0, 14.0)),
    });
    v.push(Thing {
        kind: Kind::Turkey,
        x: -38.0,
        depth: 150.0,
        size: (9.0, 9.0),
        flip: false,
        footprint: Some((2.5, 7.0)),
    });
    v
}

/// A named pose.
pub struct Pose {
    pub name: &'static str,
    /// What the pose shows (for the report).
    #[allow(dead_code)]
    pub what: &'static str,
    pub pose: EyePose,
}

fn pose(x: f64, depth: f64, yaw_deg: f64, pitch_deg: f64) -> EyePose {
    EyePose {
        yaw: yaw_deg * PI / 180.0,
        pitch: pitch_deg * PI / 180.0,
        ..EyePose::new(Vec3::new(x, depth, EYE_HEIGHT))
    }
}

pub fn poses() -> Vec<Pose> {
    vec![
        Pose {
            name: "standing",
            what: "at the clearing's edge, level, looking along the trail",
            pose: pose(0.0, 0.0, 0.0, 0.0),
        },
        Pose {
            name: "walked",
            what: "after walking 6 m up the trail, 5 m short of the fire",
            pose: pose(10.0, 60.0, 0.0, 0.0),
        },
        Pose {
            name: "turned30",
            what: "at the start, turned 30 degrees right",
            pose: pose(0.0, 0.0, 30.0, 0.0),
        },
        Pose {
            name: "close-tree",
            what: "2 m from the oak beside the trail, turned 10 degrees left",
            pose: pose(-52.0, 148.0, -10.0, 0.0),
        },
        Pose {
            name: "look-down",
            what: "at the start, looking 12 degrees down",
            pose: pose(0.0, 0.0, 0.0, -12.0),
        },
    ]
}

/// The near band (M5-Q10 B): billboards fade from 0.4 m to 1 m ahead.
pub const NEAR: (f64, f64) = (4.0, 10.0);

pub fn view(pose: &EyePose) -> View {
    let mut view = view_from_pose(pose, VIEWPORT.1);
    if let Some(eye) = view.eye.as_mut() {
        eye.near = NEAR;
    }
    view
}

/// The depth bands: (first layer is the farthest band) plane depths and where each band starts.
pub const BANDS: [(i32, f64, f64); 3] = [
    (-3, 600.0, 420.0),
    (-2, 300.0, 180.0),
    (-1, 100.0, f64::MIN),
];

/// The band a depth falls in: its layer and plane.
pub fn band(depth: f64) -> (i32, f64) {
    for (layer, plane, from) in BANDS {
        if depth >= from {
            return (layer, plane);
        }
    }
    (BANDS[2].0, BANDS[2].1)
}

/// The renderer's groups: the sky (and option C's band) at parallax 0, the far treeline as a flat
/// card at 250 m, and three billboard bands (groups 2 to 4, far to near).
pub fn groups() -> Vec<LayerGroup> {
    let mut sky = LayerGroup::new(-30..=-30);
    sky.parallax = (0.0, 0.0);
    let mut treeline = LayerGroup::new(-20..=-20);
    treeline.depth = Some(2500.0);
    let mut out = vec![sky, treeline];
    for (layer, plane, _) in BANDS {
        let mut g = LayerGroup::new(layer..=layer);
        g.depth = Some(plane);
        g.billboard = true;
        out.push(g);
    }
    out
}

/// The billboard groups' indices in [`groups`].
pub const BAND_GROUPS: std::ops::RangeInclusive<usize> = 2..=4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ground {
    /// Option C: a painted band below the horizon plus the scattered billboards.
    Band,
    /// Option B1: the projective ground, drawn by this crate's own pipeline under the engine's
    /// image; the engine draws nothing below the horizon.
    Projective,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lighting {
    /// Option A: the engine's per-group GI, each band its own domain; lit by GI plus ambient.
    PerPlane,
    /// Option B (emulated): unlit sprites tinted by the floor plan's GI at their feet.
    FloorTint,
}

fn sprite(texture: TextureId, size: (f64, f64), anchor: (f64, f64), tint: Color) -> Visual {
    let (w, h) = texture_size(texture);
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: w as f64,
            height: h as f64,
        },
        size,
        anchor,
        tint,
    })
}

/// The scene at `view` for one ground and lighting option. `light_at` gives a node's tint under
/// [`Lighting::FloorTint`] (ignored otherwise). Returns the scene and, per thing, its node.
pub fn scene(
    things: &[Thing],
    view: View,
    ground: Ground,
    lighting: Lighting,
    light_at: &dyn Fn(&Thing) -> Color,
) -> (Scene, Vec<NodeId>) {
    let mut scene = Scene::default();
    scene.teleport_view(view);
    let unlit = |s: &mut Scene, n: NodeId| {
        s.set_lit(n, 0.0);
    };
    // The sky, 600 logical pixels above the horizon and wide enough for any turn up to 70°.
    let sky = scene.add(
        Pass::World,
        None,
        -30,
        sprite(SKY, (6000.0, 600.0), (0.5, 1.0), Color::WHITE),
        Transform::at(0.0, 0.0),
    );
    unlit(&mut scene, sky);
    if ground == Ground::Band {
        let band = scene.add(
            Pass::World,
            None,
            -30,
            sprite(BAND, (6000.0, 800.0), (0.5, 0.0), Color::WHITE),
            Transform::at(0.0, 0.0),
        );
        unlit(&mut scene, band);
    }
    let treeline = scene.add(
        Pass::World,
        None,
        -20,
        sprite(TREELINE, (24000.0, 260.0), (0.5, 1.0), Color::WHITE),
        Transform::at(0.0, 4.0),
    );
    unlit(&mut scene, treeline);
    let mut nodes = Vec::with_capacity(things.len());
    for t in things {
        let (layer, plane) = band(t.depth);
        let tint = match (lighting, t.kind) {
            (_, Kind::Fire) => Color::WHITE,
            (Lighting::FloorTint, _) => light_at(t),
            (Lighting::PerPlane, _) => Color::WHITE,
        };
        let scale = if t.flip { (-1.0, 1.0) } else { (1.0, 1.0) };
        let node = scene.add(
            Pass::World,
            None,
            layer,
            sprite(t.texture(), t.size, (0.5, 1.0), tint),
            Transform {
                scale,
                ..Transform::at(t.x, 0.0)
            },
        );
        scene.teleport_z(node, Some(t.depth - plane)).unwrap();
        match (lighting, t.kind) {
            (Lighting::FloorTint, _) => unlit(&mut scene, node),
            (Lighting::PerPlane, Kind::Fire) => {
                unlit(&mut scene, node);
                scene
                    .set_gi(
                        node,
                        Some(GiNode::emitter(Color::linear(3.0, 1.4, 0.45, 1.0))),
                    )
                    .unwrap();
            }
            (Lighting::PerPlane, Kind::Tuft) => {
                scene.set_gi(node, Some(GiNode::none())).unwrap();
            }
            (Lighting::PerPlane, _) => {
                scene
                    .set_gi(
                        node,
                        Some(GiNode::occluder(Occlusion::Binary { threshold: 0.5 })),
                    )
                    .unwrap();
            }
        }
        nodes.push(node);
    }
    if lighting == Lighting::PerPlane {
        let (layer, plane) = band(FIRE_AT.1);
        let light = PointLight::new(
            Color::linear(FIRE_LIGHT[0], FIRE_LIGHT[1], FIRE_LIGHT[2], 1.0),
            FIRE_RADIUS,
            FIRE_CORE,
        );
        let node = scene.add(
            Pass::World,
            None,
            layer,
            Visual::Light(Light::Point(light)),
            Transform::at(FIRE_AT.0, -4.0),
        );
        scene.teleport_z(node, Some(FIRE_AT.1 - plane)).unwrap();
        let ambient = Color::linear(AMBIENT[0], AMBIENT[1], AMBIENT[2], 1.0);
        scene
            .teleport_lighting(vec![LightRange::new(-3..=-1, ambient)])
            .unwrap();
    }
    let _ = ground;
    let fog = Fog {
        color: Color::linear(FOG[0], FOG[1], FOG[2], 1.0),
        depths: FOG_DEPTHS,
        depth_amounts: FOG_AMOUNTS,
        ..Fog::NONE
    };
    scene
        .teleport_fog(vec![LayerRamp::new(-20..=-1, fog)])
        .unwrap();
    scene
        .set_sorting(vec![LayerSort {
            layers: -3..=-1,
            axis: (0.0, 0.0),
            view_depth: true,
        }])
        .unwrap();
    (scene, nodes)
}
