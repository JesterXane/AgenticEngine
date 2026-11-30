//! The course on the play tool (`DECISIONS.md`, 2026-11-30, "Track D+Q, `cargo xtask play`'s first
//! example"): the real controller, with lanternfold's tuning, on a floor, a ledge 160 high from x 700
//! and a wall at its far end, as an [`engine_play::Playable`] a script drives by name.
//!
//! - **actions:** `left`, `right`, `jump`, `dash`;
//! - **conditions:** `blocked` (standing against a wall it faces), `on-ground`;
//! - **events:** the controller's, by name; `landed` only on coming down after being in the air (the
//!   controller reports it every step the body stands);
//! - **powers:** `double-jump`, `wall-jump`, `dash`, `glide`.
//!
//! The course's shape, its colours and the names are mine.

use engine_core::vec::IVec2;
use engine_physics::{Actor, Solids};
use engine_platformer::{Controls, Event, Motion, Powers, Tuning, against_wall};
use engine_play::Playable;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::renderer::Renderer;
use engine_render::scene::{NodeId, Pass, Scene, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape};
use engine_render::transform::Transform;

use crate::{BODY, DT, FLOOR, Panel, UNIT_BOX, b, room, tuning};

/// The ledge's top, where feet stand on it.
pub const LEDGE_TOP: i32 = FLOOR - 160;
const START_X: i32 = 100;

const ACTIONS: [&str; 4] = ["left", "right", "jump", "dash"];
const CONDITIONS: [&str; 2] = ["blocked", "on-ground"];
const EVENTS: [&str; 6] = [
    "jumped",
    "double-jumped",
    "wall-jumped",
    "dashed",
    "landed",
    "clung",
];
const POWERS: [&str; 4] = ["double-jump", "wall-jump", "dash", "glide"];

/// The body on the course, and the scene showing it.
pub struct Course {
    motion: Motion,
    actor: Actor,
    solids: Solids,
    powers: Powers,
    tuning: Tuning,
    panel: Panel,
    body: NodeId,
    grounded: bool,
}

impl Course {
    /// The course with the named powers.
    ///
    /// # Panics
    ///
    /// On a power it doesn't have; [`Course::try_new`] says which instead.
    pub fn new(powers: &[String]) -> Course {
        Course::try_new(powers).expect("known powers")
    }

    /// The course with the named powers, or which name it doesn't know.
    pub fn try_new(powers: &[String]) -> Result<Course, String> {
        let mut p = Powers::default();
        for name in powers {
            match name.as_str() {
                "double-jump" => p.double_jump = true,
                "wall-jump" => p.wall_jump = true,
                "dash" => p.dash = true,
                "glide" => p.glide = true,
                other => {
                    return Err(format!(
                        "no power named {other} (the course has {})",
                        POWERS.join(", ")
                    ));
                }
            }
        }
        let solids = room(vec![
            b(700, LEDGE_TOP, 2000, 160),
            b(2700, LEDGE_TOP - 600, 200, 760),
        ]);
        let mut panel = Panel::new(
            &solids,
            ((-100.0, LEDGE_TOP as f64 - 600.0), (2900.0, 1000.0)),
        );
        let actor = Actor::new(
            IVec2::new(START_X, FLOOR - BODY.1 as i32),
            IVec2::new(BODY.0 as i32, BODY.1 as i32),
            1,
            u32::MAX,
        );
        let body = panel.scene.add(
            Pass::World,
            None,
            5,
            Visual::Mesh {
                mesh: UNIT_BOX,
                tint: Color::srgb8(40, 110, 128, 255),
            },
            Transform::IDENTITY,
        );
        panel.scene.set_lit(body, 0.0);
        let mut course = Course {
            motion: Motion::new(),
            actor,
            solids,
            powers: p,
            tuning: tuning(),
            panel,
            body,
            grounded: true,
        };
        course.place();
        Ok(course)
    }

    /// The body's feet: the middle of its bottom edge.
    pub fn feet(&self) -> (f64, f64) {
        let a = &self.actor;
        (
            a.pos.x as f64 + a.remainder.x + BODY.0 / 2.0,
            (a.pos.y + a.size.y) as f64 + a.remainder.y,
        )
    }

    /// The scene: the course and the body where it is.
    pub fn scene(&self) -> &Scene {
        &self.panel.scene
    }

    /// The colour behind the scene.
    pub fn clear() -> Color {
        Color::srgb8(214, 222, 228, 255)
    }

    /// Loads what the scene draws with into `renderer`.
    pub fn load(&self, gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
        renderer.add_shape(
            gpu,
            UNIT_BOX,
            Shape {
                parts: vec![Part::fill(
                    Path::rect(0.0, 0.0, 1.0, 1.0),
                    Paint::Solid(Color::WHITE),
                )],
                pen: None,
            },
        )?;
        for (id, shape) in &self.panel.shapes {
            renderer.add_shape(gpu, *id, shape.clone())?;
        }
        Ok(())
    }

    fn place(&mut self) {
        let a = &self.actor;
        let at = (
            a.pos.x as f64 + a.remainder.x,
            a.pos.y as f64 + a.remainder.y,
        );
        self.panel.scene.set_transform(
            self.body,
            Transform {
                translation: at,
                rotation: 0.0,
                scale: BODY,
            },
        );
    }
}

impl Playable for Course {
    fn actions(&self) -> Vec<String> {
        ACTIONS.map(String::from).to_vec()
    }

    fn conditions(&self) -> Vec<String> {
        CONDITIONS.map(String::from).to_vec()
    }

    fn events(&self) -> Vec<String> {
        EVENTS.map(String::from).to_vec()
    }

    fn condition(&self, name: &str) -> bool {
        let m = &self.motion;
        match name {
            "blocked" => self.grounded && against_wall(&self.actor, m.facing, &self.solids),
            "on-ground" => self.grounded,
            _ => false,
        }
    }

    fn step(&mut self, held: &[String], pressed: &[String]) -> Vec<String> {
        let has = |list: &[String], name: &str| list.iter().any(|n| n == name);
        let controls = Controls {
            run: f64::from(u8::from(has(held, "right"))) - f64::from(u8::from(has(held, "left"))),
            jump_pressed: has(pressed, "jump"),
            jump_held: has(held, "jump"),
            dash_pressed: has(pressed, "dash"),
            ..Controls::default()
        };
        let happened = self.motion.step(
            &mut self.actor,
            &controls,
            self.powers,
            &self.tuning,
            &self.solids,
            DT,
        );
        self.place();
        let grounded = self.motion.on_ground;
        let landed = grounded && !self.grounded;
        self.grounded = grounded;
        let mut out: Vec<String> = happened
            .iter()
            .filter_map(|e| match e {
                Event::Jumped => Some("jumped"),
                Event::DoubleJumped => Some("double-jumped"),
                Event::WallJumped(_) => Some("wall-jumped"),
                Event::Dashed => Some("dashed"),
                Event::Clung(_) => Some("clung"),
                // The course has no hazards (track B5b).
                Event::Landed(_) | Event::Hazard(_) => None,
            })
            .map(String::from)
            .collect();
        if landed {
            out.push("landed".into());
        }
        out
    }
}
