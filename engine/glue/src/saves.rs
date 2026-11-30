//! Saves (`docs/design/g-ecs-glue.md`, section 8, "Saves through M14"; `DECISIONS.md`,
//! 2026-11-13, "Track G, the ECS glue crate", Q4): the wrappers of plain module types are saved
//! through glue-local mirror types that derive `Reflect`, since the module crates stay free of the
//! ECS; the wrappers over private state are opaque on purpose; and the slot helpers move
//! `World::save()` bytes in and out of an M14 slot under one key.

use std::collections::BTreeMap;

use engine_core::aim_assist::{AssistClass, AssistState};
use engine_core::animation::ClipId;
use engine_core::first_person::EyePose;
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::component::Component;
use engine_ecs::reflect::{Reflect, ReflectError, Reflection, Schema, Value};
use engine_ecs::save::{LoadError, SaveError};
use engine_ecs::world::World;
use engine_physics::{Actor, HurtCard, Projectile, Trajectory};

use crate::aim::{AimHeight, AimMark, Assist};
use crate::bodies::{Body, Velocity};
use crate::eye::{Eye, EyeHeight, Facing, Viewer};
use crate::keys::{Group, Key, Keys, Kind, rebuild_keys};
use crate::lifetimes::Lifetime;
use crate::paths::PathRequest;
use crate::shots::{Hurtbox, Shot};
use crate::steering::{Obstacle, Sensed, Steering, Wandering};

/// The mirror types: plain data with the same fields as the module types, deriving `Reflect`.
mod parts {
    use engine_ecs::Reflect;

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    pub struct IVec2 {
        pub x: i32,
        pub y: i32,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    pub struct Vec2 {
        pub x: f64,
        pub y: f64,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    pub struct Vec3 {
        pub x: f64,
        pub y: f64,
        pub z: f64,
    }

    /// M8's actor.
    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Body")]
    pub struct Body {
        pub pos: IVec2,
        pub size: IVec2,
        pub remainder: Vec2,
        pub layer: u32,
        pub mask: u32,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Velocity")]
    pub struct Velocity(pub Vec2);

    /// M13's Reynolds vehicle.
    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Steering")]
    pub struct Steering {
        pub velocity: Vec2,
        pub heading: Vec2,
        pub max_force: f64,
        pub max_speed: f64,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Wandering")]
    pub struct Wandering {
        pub offset: Vec2,
    }

    /// M5's eye pose.
    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Eye")]
    pub struct Eye {
        pub position: Vec3,
        pub yaw: f64,
        pub pitch: f64,
        pub fov: f64,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::EyeHeight")]
    pub struct EyeHeight(pub f64);

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Facing")]
    pub struct Facing {
        pub heading: f64,
        pub views: u32,
        pub mirror: bool,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::AimMark")]
    pub struct AimMark {
        pub radius: f64,
        pub priority: i32,
        pub point: Vec3,
        pub velocity: Vec3,
    }

    /// M10's assist classes.
    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    pub enum AssistClass {
        None,
        Pad,
        Touch,
        Mouse,
    }

    /// M10's assist state.
    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Assist")]
    pub struct Assist {
        pub target: Option<u32>,
        pub held: u32,
        pub last_class: AssistClass,
    }

    /// M9's arc.
    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    pub struct Trajectory {
        pub origin: Vec3,
        pub velocity: Vec3,
        pub accel: Vec3,
        pub drag: f64,
        pub air: Vec3,
    }

    /// M9's projectile, with its kind and the steps it has waited stopped.
    #[derive(Reflect, Clone, Debug, PartialEq)]
    #[component(id = "engine_glue::Shot")]
    pub struct Shot {
        pub kind: u16,
        pub trajectory: Trajectory,
        pub arc_start: f64,
        pub time: f64,
        pub pierce_left: u32,
        pub passed: Vec<u32>,
        pub stopped: bool,
        pub stopped_for: u32,
    }

    /// M9's hurt card.
    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    pub struct HurtCard {
        pub anchor: Vec3,
        pub previous: Vec3,
        pub right: Vec2,
        pub half_depth: f64,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Hurtbox")]
    pub struct Hurtbox {
        pub card: HurtCard,
        pub shape: u16,
        pub layer: u32,
        /// A clip's index and a frame.
        pub pose: Option<(u32, usize)>,
        pub half_depth: f64,
    }

    /// M13's stature.
    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::PathRequest")]
    pub struct PathRequest {
        pub goal: Vec2,
        pub class: u8,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    pub struct Stature {
        pub base: f64,
        pub height: f64,
    }

    #[derive(Reflect, Clone, Copy, Debug, PartialEq)]
    #[component(id = "engine_glue::Sensed")]
    pub struct Sensed {
        pub stature: Stature,
        pub scent: f64,
        pub movement: f64,
        pub posture: f64,
        pub visible: f64,
    }
}

fn i2(v: IVec2) -> parts::IVec2 {
    parts::IVec2 { x: v.x, y: v.y }
}
fn from_i2(v: parts::IVec2) -> IVec2 {
    IVec2::new(v.x, v.y)
}
fn v2(v: Vec2) -> parts::Vec2 {
    parts::Vec2 { x: v.x, y: v.y }
}
fn from_v2(v: parts::Vec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}
fn v3(v: Vec3) -> parts::Vec3 {
    parts::Vec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}
fn from_v3(v: parts::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// A wrapper saved through its mirror: `Reflect` by converting both ways, and a `Component`
/// whose reflection is that.
macro_rules! mirrored {
    ($ty:ty, $mirror:ty, |$s:ident| $to:expr, |$m:ident| $from:expr) => {
        impl Reflect for $ty {
            fn schema() -> Schema {
                <$mirror as Reflect>::schema()
            }

            fn to_value(&self) -> Value {
                let $s = self;
                let mirror: $mirror = $to;
                mirror.to_value()
            }

            fn from_value(value: &Value) -> Result<Self, ReflectError> {
                let $m = <$mirror as Reflect>::from_value(value)?;
                Ok($from)
            }
        }

        impl Component for $ty {
            const REFLECT: Option<Reflection> = Some(Reflection::of::<Self>());
        }
    };
}

mirrored!(
    Body,
    parts::Body,
    |b| parts::Body {
        pos: i2(b.0.pos),
        size: i2(b.0.size),
        remainder: v2(b.0.remainder),
        layer: b.0.layer,
        mask: b.0.mask,
    },
    |m| Body(Actor {
        pos: from_i2(m.pos),
        size: from_i2(m.size),
        remainder: from_v2(m.remainder),
        layer: m.layer,
        mask: m.mask,
        drop_through: false,
    })
);

mirrored!(
    Velocity,
    parts::Velocity,
    |v| parts::Velocity(v2(v.0)),
    |m| Velocity(from_v2(m.0))
);

mirrored!(
    Steering,
    parts::Steering,
    |s| parts::Steering {
        velocity: v2(s.0.velocity),
        heading: v2(s.0.heading),
        max_force: s.0.max_force,
        max_speed: s.0.max_speed,
    },
    |m| Steering(engine_behavior::steer::Vehicle {
        velocity: from_v2(m.velocity),
        heading: from_v2(m.heading),
        max_force: m.max_force,
        max_speed: m.max_speed,
    })
);

mirrored!(
    Wandering,
    parts::Wandering,
    |w| parts::Wandering {
        offset: v2(w.0.offset),
    },
    |m| Wandering(engine_behavior::steer::Wander {
        offset: from_v2(m.offset),
    })
);

mirrored!(
    Eye,
    parts::Eye,
    |e| parts::Eye {
        position: v3(e.0.position),
        yaw: e.0.yaw,
        pitch: e.0.pitch,
        fov: e.0.fov,
    },
    |m| Eye(EyePose {
        position: from_v3(m.position),
        yaw: m.yaw,
        pitch: m.pitch,
        fov: m.fov,
    })
);

mirrored!(
    EyeHeight,
    parts::EyeHeight,
    |h| parts::EyeHeight(h.0),
    |m| EyeHeight(m.0)
);

mirrored!(
    Facing,
    parts::Facing,
    |f| parts::Facing {
        heading: f.heading,
        views: f.views,
        mirror: f.mirror,
    },
    |m| Facing {
        heading: m.heading,
        views: m.views,
        mirror: m.mirror,
    }
);

mirrored!(
    AimMark,
    parts::AimMark,
    |a| parts::AimMark {
        radius: a.radius,
        priority: a.priority,
        point: v3(a.point),
        velocity: v3(a.velocity),
    },
    |m| AimMark {
        radius: m.radius,
        priority: m.priority,
        point: from_v3(m.point),
        velocity: from_v3(m.velocity),
    }
);

fn class(c: AssistClass) -> parts::AssistClass {
    match c {
        AssistClass::None => parts::AssistClass::None,
        AssistClass::Pad => parts::AssistClass::Pad,
        AssistClass::Touch => parts::AssistClass::Touch,
        AssistClass::Mouse => parts::AssistClass::Mouse,
    }
}

fn from_class(c: parts::AssistClass) -> AssistClass {
    match c {
        parts::AssistClass::None => AssistClass::None,
        parts::AssistClass::Pad => AssistClass::Pad,
        parts::AssistClass::Touch => AssistClass::Touch,
        parts::AssistClass::Mouse => AssistClass::Mouse,
    }
}

mirrored!(
    Assist,
    parts::Assist,
    |a| parts::Assist {
        target: a.0.target.map(|k| k.0),
        held: a.0.held,
        last_class: class(a.0.last_class),
    },
    |m| Assist(AssistState {
        target: m.target.map(Key),
        held: m.held,
        last_class: from_class(m.last_class),
    })
);

mirrored!(
    Shot,
    parts::Shot,
    |s| {
        let t = &s.flight.trajectory;
        parts::Shot {
            kind: s.kind,
            trajectory: parts::Trajectory {
                origin: v3(t.origin),
                velocity: v3(t.velocity),
                accel: v3(t.accel),
                drag: t.drag,
                air: v3(t.air),
            },
            arc_start: s.flight.arc_start,
            time: s.flight.time,
            pierce_left: s.flight.pierce_left,
            passed: s.flight.passed.iter().map(|k| k.0).collect(),
            stopped: s.flight.stopped,
            stopped_for: s.stopped_for,
        }
    },
    |m| Shot {
        kind: m.kind,
        flight: Projectile {
            trajectory: Trajectory {
                origin: from_v3(m.trajectory.origin),
                velocity: from_v3(m.trajectory.velocity),
                accel: from_v3(m.trajectory.accel),
                drag: m.trajectory.drag,
                air: from_v3(m.trajectory.air),
            },
            arc_start: m.arc_start,
            time: m.time,
            pierce_left: m.pierce_left,
            passed: m.passed.into_iter().map(Key).collect(),
            stopped: m.stopped,
        },
        stopped_for: m.stopped_for,
    }
);

mirrored!(
    Hurtbox,
    parts::Hurtbox,
    |h| parts::Hurtbox {
        card: parts::HurtCard {
            anchor: v3(h.card.anchor),
            previous: v3(h.card.previous),
            right: v2(h.card.right),
            half_depth: h.card.half_depth,
        },
        shape: h.shape,
        layer: h.layer,
        pose: h.pose.map(|(clip, frame)| (clip.0, frame)),
        half_depth: h.half_depth,
    },
    |m| Hurtbox {
        card: HurtCard {
            anchor: from_v3(m.card.anchor),
            previous: from_v3(m.card.previous),
            right: from_v2(m.card.right),
            half_depth: m.card.half_depth,
        },
        shape: m.shape,
        layer: m.layer,
        pose: m.pose.map(|(clip, frame)| (ClipId(clip), frame)),
        half_depth: m.half_depth,
    }
);

mirrored!(
    Sensed,
    parts::Sensed,
    |s| parts::Sensed {
        stature: parts::Stature {
            base: s.stature.base,
            height: s.stature.height,
        },
        scent: s.scent,
        movement: s.movement,
        posture: s.posture,
        visible: s.visible,
    },
    |m| Sensed {
        stature: engine_behavior::sense::Stature {
            base: m.stature.base,
            height: m.stature.height,
        },
        scent: m.scent,
        movement: m.movement,
        posture: m.posture,
        visible: m.visible,
    }
);

mirrored!(
    PathRequest,
    parts::PathRequest,
    |r| parts::PathRequest {
        goal: v2(r.goal),
        class: r.class,
    },
    |m| PathRequest {
        goal: from_v2(m.goal),
        class: m.class,
    }
);

/// Declares every saved glue component and the [`Keys`] resource, so a save holds them and a
/// load finds them. Call it on the world that saves and on the fresh world a save loads into.
/// The opaque wrappers (`Aware`, `AlertBefore`, `Brain`, `Intent`, `Animated`, `Moved`, `Drive`,
/// `ShownView`, `Path`, `PathSteer`) aren't saved: a game saves between rounds and spawns what is live again (Q4).
pub fn register_saved(world: &mut World) {
    let fresh = "a saved glue component is always storable";
    world.register::<Key>().expect(fresh);
    world.register::<Kind>().expect(fresh);
    world.register::<Group>().expect(fresh);
    world.register::<Lifetime>().expect(fresh);
    world.register::<Body>().expect(fresh);
    world.register::<Velocity>().expect(fresh);
    world.register::<Steering>().expect(fresh);
    world.register::<Wandering>().expect(fresh);
    world.register::<Eye>().expect(fresh);
    world.register::<EyeHeight>().expect(fresh);
    world.register::<Facing>().expect(fresh);
    world.register::<Viewer>().expect(fresh);
    world.register::<AimMark>().expect(fresh);
    world.register::<AimHeight>().expect(fresh);
    world.register::<Assist>().expect(fresh);
    world.register::<Shot>().expect(fresh);
    world.register::<Hurtbox>().expect(fresh);
    world.register::<Sensed>().expect(fresh);
    world.register::<Obstacle>().expect(fresh);
    world.register::<PathRequest>().expect(fresh);
    world.register_reflected_resource::<Keys>();
}

/// The key a world's save bytes go under in an M14 slot; the game adds its own keys beside it.
pub const WORLD_KEY: &str = "world";

/// What [`world_from_slot`] couldn't do.
#[derive(Debug)]
pub enum SlotError {
    /// The slot has no [`WORLD_KEY`].
    NoWorld,
    /// The world's bytes didn't load.
    Load(LoadError),
}

/// `world`'s save bytes under [`WORLD_KEY`], for M14's `Slots::save`.
pub fn world_to_slot(world: &World) -> Result<BTreeMap<String, Vec<u8>>, SaveError> {
    let mut values = BTreeMap::new();
    values.insert(WORLD_KEY.to_owned(), world.save()?);
    Ok(values)
}

/// Loads the world saved under [`WORLD_KEY`] in `values` (a loaded slot's) into `world`, a fresh
/// world with every saved type registered ([`register_saved`], and the game's own), then files
/// its keys again ([`rebuild_keys`]), since hooks are silent during a load.
pub fn world_from_slot(
    values: &BTreeMap<String, Vec<u8>>,
    mut world: World,
) -> Result<World, SlotError> {
    let bytes = values.get(WORLD_KEY).ok_or(SlotError::NoWorld)?;
    world.load(bytes).map_err(SlotError::Load)?;
    if world.resource::<Keys>().is_none() {
        world.insert_resource(Keys::default());
    }
    rebuild_keys(&mut world);
    Ok(world)
}
