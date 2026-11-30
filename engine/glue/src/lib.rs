//! The glue crate: track G's module types as ECS components, resources and systems.
//!
//! Decided Nov 13 (`DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate"; design in
//! `docs/design/g-ecs-glue.md`): one crate, `engine-glue`, holding wrapper components around the
//! module crates' own types, plus systems for the steps every game does the same way. Game
//! decisions stay in the game. The module crates stay free of the ECS (`DECISIONS.md`,
//! 2026-11-10, "Track G resumes after the ECS merge"). Entities carry a saved [`Key`], and
//! anything gathered across entities is sorted by it. Details: `docs/spec/glue.md`.

#![forbid(unsafe_code)]

#[cfg(feature = "agent")]
pub mod agent;
mod aim;
mod areas;
mod awareness;
mod bodies;
mod brains;
mod clock;
mod combat;
mod controllers;
#[cfg(feature = "debug-view")]
mod debug;
mod eye;
mod flipbooks;
mod glow;
mod keys;
mod lifetimes;
mod moving;
mod maps;
mod paths;
mod platforms;
mod saves;
mod shots;
mod steering;
#[cfg(all(feature = "dev-reload", not(target_arch = "wasm32")))]
mod tuning_reload;

pub use aim::{
    AimHeight, AimMark, AimNow, AimSettings, Assist, LookInput, aim, aim_from_bodies, bend_at_fire,
    look,
};
pub use areas::{
    AreaEvent, SolidBody, SolidLinks, TriggerArea, TriggerEvents, TriggerSet, step_triggers,
    sync_solids,
};
pub use awareness::{
    AlertBefore, Aware, Calls, Heard, SenseKind, SenseKinds, Showing, Shown, Staggers, WindNow,
    WindPlace, flip, send_calls, settle, wind,
};
pub use bodies::{Body, Crowd, Moved, Scenery, Velocity, crowd, move_bodies};
pub use moving::{MovingSolid, SolidPath, Squishes, follow_solid_paths, move_solids};
pub use brains::{Brain, Intent, Trees};
pub use clock::{FixedDt, STEP_NOW, StepNow, step_now};
pub use combat::{
    AreaEffect, CombatEvent, CombatEvents, Combatant, Health, hit_stops, resolve_areas,
    resolve_hits, step_areas, step_health,
};
pub use controllers::{
    Controller, ControllerEvents, ControllerKinds, Pad, Takeovers, pads_from_moves,
    profile_promises, step_controllers,
};
#[cfg(feature = "debug-view")]
pub use debug::{arc_shapes, debug_shapes, trigger_shapes};
pub use eye::{
    Eye, EyeHeight, Facing, ShownView, ViewMargin, Viewer, direction_views,
    direction_views_with_margin, eye_follows_body, view, viewer_forward,
};
pub use flipbooks::{Animated, Clips, ScaledDt, advance_clock, animate, show_frames};
pub use glow::{GlowNode, GlowSync, Glowed, Glowing};
pub use keys::{Group, Key, Keys, Kind, rebuild_keys};
pub use lifetimes::{Lifetime, lifetimes};
pub use maps::{map_nav, map_ranks, map_solids, map_tiles, view_following};
pub use paths::{
    Nav, Path, PathBudget, PathKinds, PathRequest, PathSteer, follow_paths, plan_paths,
};
pub use platforms::{
    PlatformAct, PlatformAction, PlatformBudget, PlatformKind, PlatformKinds, PlatformMove,
    PlatformNav, PlatformRequest, PlatformRoute, feet, follow_platform_routes,
    plan_platform_routes, platform_actions,
};
pub use saves::{SlotError, WORLD_KEY, register_saved, world_from_slot, world_to_slot};
pub use shots::{
    CardForward, CardGrid, HurtShapes, Hurtbox, ProjectileKinds, Shot, ShotLimits, cards,
    fly_shots, launch, spent_shots,
};
pub use steering::{
    DiceSeed, Drive, Obstacle, Sensed, Steering, Wandering, dice, sense, show, steer,
};
#[cfg(all(feature = "dev-reload", not(target_arch = "wasm32")))]
pub use tuning_reload::{TuningFiles, reload_tunings};
