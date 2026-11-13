//! Drawing the tuning scene: flat shapes in the screen pass, placed through the first-person
//! view's projection (`engine_render::first_person`), and the debug overlay. Plain on purpose:
//! the scene is for judging how assist feels, not how the hunt looks.

use crate::hunt::{DEER, Hunt, Preset, TREES, deer_at};
use engine_core::first_person::floor_to_render;
use engine_core::math::{cos, sin, tan};
use engine_core::vec::Vec3;
use engine_render::color::Color;
use engine_render::first_person::{focal_for_fov, view_from_pose};
use engine_render::image::Image;
use engine_render::scene::{NodeId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_ui::SpriteStyle;
use engine_ui::touch::TouchLook;
use std::f64::consts::TAU;

/// A 4 by 4 white texture, tinted for every shape.
pub const WHITE: TextureId = TextureId(1);
/// A white disc on clear, for the touch controls' knob and button.
pub const DISC: TextureId = TextureId(2);
/// A white ring on clear, for the touch stick's base.
pub const RING: TextureId = TextureId(3);
/// The textures the touch controls draw from.
pub const TOUCH_TEXTURES: [TextureId; 2] = [DISC, RING];
/// The touch controls' screen-pass layer, above everything [`Drawing`] draws (it numbers its
/// shapes up from 0, a few hundred a frame).
pub const TOUCH_LAYER: i32 = 1 << 20;
/// The side of the disc and ring images, in texels.
const ROUND: u32 = 64;

/// A `ROUND`-texel white disc (`hole` 0) or ring (the clear middle's radius as a part of the
/// outer one), its edge smoothed over a texel. Straight alpha, as atlases take.
pub fn round_image(hole: f64) -> Image {
    let r = f64::from(ROUND) / 2.0;
    let mut rgba = Vec::with_capacity((ROUND * ROUND * 4) as usize);
    for y in 0..ROUND {
        for x in 0..ROUND {
            let (dx, dy) = (f64::from(x) + 0.5 - r, f64::from(y) + 0.5 - r);
            let d = (dx * dx + dy * dy).sqrt();
            let outer = (r - 1.0 - d + 0.5).clamp(0.0, 1.0);
            let inner = if hole > 0.0 {
                (d - hole * r + 0.5).clamp(0.0, 1.0)
            } else {
                1.0
            };
            rgba.extend([255, 255, 255, (255.0 * outer * inner).round() as u8]);
        }
    }
    Image::new((ROUND, ROUND), rgba).expect("a square image")
}

fn round(texture: TextureId, tint: Color) -> SpriteStyle {
    SpriteStyle {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: f64::from(ROUND),
            height: f64::from(ROUND),
        },
        tint,
    }
}

/// How the touch controls look (M2's `TouchLook`): a ring for the stick's base, a disc for
/// its knob, and a dark disc for the fire button (lighter while pressed) with a small light
/// dot on it, the button with id `fire`.
pub fn touch_look(fire: u32) -> TouchLook {
    TouchLook {
        stick_base: round(RING, srgb(255, 255, 255, 200)),
        stick_knob: round(DISC, srgb(255, 255, 255, 200)),
        knob_scale: 0.5,
        button: round(DISC, srgb(40, 40, 40, 170)),
        button_pressed: round(DISC, srgb(200, 60, 40, 220)),
        icons: vec![(fire, round(DISC, srgb(255, 255, 255, 230)))],
        icon_scale: 0.35,
    }
}

fn srgb(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::srgb8(r, g, b, a)
}

/// The scene and the nodes drawn last frame (all redrawn each frame).
#[derive(Debug, Default)]
pub struct Drawing {
    pub scene: Scene,
    nodes: Vec<NodeId>,
}

struct Painter<'a> {
    scene: &'a mut Scene,
    nodes: &'a mut Vec<NodeId>,
    layer: i32,
}

impl Painter<'_> {
    /// A rectangle `w` by `h` with its top-left at (`x`, `y`), logical pixels.
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, tint: Color) {
        if !(w > 0.0 && h > 0.0) {
            return;
        }
        let visual = Visual::Sprite(Sprite {
            texture: WHITE,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 4.0,
            },
            size: (w, h),
            anchor: (0.0, 0.0),
            tint,
        });
        let node = self
            .scene
            .add(Pass::Screen, None, self.layer, visual, Transform::at(x, y));
        self.nodes.push(node);
        self.layer += 1;
    }

    /// A ring of dots of radius `r` round (`x`, `y`).
    fn ring(&mut self, x: f64, y: f64, r: f64, tint: Color) {
        let dots = 40;
        for i in 0..dots {
            let a = TAU * f64::from(i) / f64::from(dots);
            self.rect(x + r * cos(a) - 1.5, y + r * sin(a) - 1.5, 3.0, 3.0, tint);
        }
    }
}

/// Where a floor-plan point is drawn, and its view depth.
fn at(view: &View, size: (f64, f64), p: Vec3) -> Option<((f64, f64), f64)> {
    view.project(floor_to_render(p), size)
}

impl Drawing {
    /// Redraws the whole frame for a view `size` logical pixels big.
    pub fn draw(&mut self, hunt: &Hunt, size: (f64, f64), overlay: bool) {
        for node in self.nodes.drain(..) {
            self.scene.remove(node);
        }
        let view = view_from_pose(&hunt.pose, size.1);
        let focal = focal_for_fov(hunt.pose.fov, size.1);
        let mut p = Painter {
            scene: &mut self.scene,
            nodes: &mut self.nodes,
            layer: 0,
        };
        // Sky and ground, split at the horizon.
        let horizon = size.1 / 2.0 + focal * tan(hunt.pose.pitch);
        p.rect(0.0, 0.0, size.0, horizon.max(0.0), srgb(150, 185, 215, 255));
        p.rect(
            0.0,
            horizon.max(0.0),
            size.0,
            size.1 - horizon.max(0.0),
            srgb(96, 120, 62, 255),
        );

        // Trees, deer and arrows, far first (each by the depth of its foot, or for an arrow its
        // centre), so a trunk hides what is behind it.
        let t = f64::from(hunt.step) * crate::hunt::DT;
        let mut things: Vec<(f64, Vec3, f64, f64, Color)> = Vec::new();
        for (x, y) in TREES {
            let base = Vec3::new(f64::from(x) + 0.5, f64::from(y) + 0.5, 0.0);
            things.push((0.0, base, 1.0, 9.0, srgb(70, 52, 38, 255)));
        }
        for k in 0..DEER {
            let feet = deer_at(k, t);
            let chosen = hunt.target.is_some_and(|c| c.key == k);
            let tint = if overlay && chosen {
                srgb(200, 120, 60, 255)
            } else {
                srgb(140, 96, 60, 255)
            };
            things.push((0.0, feet, 1.6, 1.6, tint));
        }
        let mut placed: Vec<(f64, f64, f64, f64, f64, Color)> = things
            .into_iter()
            .filter_map(|(_, base, width, height, tint)| {
                let ((x, y), depth) = at(&view, size, base)?;
                let ((_, top), _) = at(&view, size, base + Vec3::new(0.0, 0.0, height))?;
                let w = focal * width / depth;
                Some((depth, x - w / 2.0, top, w, y - top, tint))
            })
            .collect();
        for arrow in &hunt.arrows {
            if let Some(((x, y), depth)) = at(&view, size, arrow.flight.position()) {
                let s = (focal * 0.12 / depth).clamp(2.0, 8.0);
                let tint = if overlay && arrow.bent {
                    srgb(255, 230, 80, 255)
                } else {
                    srgb(30, 30, 30, 255)
                };
                placed.push((depth, x - s / 2.0, y - s / 2.0, s, s, tint));
            }
        }
        // A stable sort: at equal depths, trees, then deer, then arrows.
        placed.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, x, y, w, h, tint) in placed {
            p.rect(x, y, w, h, tint);
        }

        let (cx, cy) = (size.0 / 2.0, size.1 / 2.0);
        if overlay {
            // Hidden candidates get a red mark; the chosen one its window's edges.
            for c in &hunt.candidates {
                if !c.visible
                    && let Some(((x, y), _)) = at(&view, size, c.point)
                {
                    p.rect(x - 3.0, y - 3.0, 6.0, 6.0, srgb(220, 40, 40, 255));
                }
            }
            if let Some(target) = hunt.target
                && let Some(((x, y), _)) = at(&view, size, target.point)
            {
                let a = (255.0 * target.weight()).clamp(60.0, 255.0) as u8;
                p.ring(x, y, focal * tan(target.outer), srgb(255, 255, 255, a));
                p.ring(x, y, focal * tan(target.inner), srgb(255, 200, 0, 255));
            }
            // The bend cone round the reticle, and magnetism's turn as a line of dots.
            if hunt.cone > 0.0 {
                p.ring(cx, cy, focal * tan(hunt.cone), srgb(120, 200, 255, 200));
            }
            for i in 1..=6 {
                // Twenty times the turn, so a step's small turn shows.
                let s = 20.0 * focal * f64::from(i) / 6.0;
                p.rect(
                    cx + hunt.added.x * s - 1.0,
                    cy - hunt.added.y * s - 1.0,
                    2.0,
                    2.0,
                    srgb(255, 80, 200, 255),
                );
            }
            // Settings: a square for each preset (Off, Gentle, Strong), the chosen one lit;
            // then the mouse and lock-on.
            let lit = |on: bool| {
                if on {
                    srgb(255, 255, 255, 230)
                } else {
                    srgb(40, 40, 40, 160)
                }
            };
            for (i, preset) in [Preset::Off, Preset::Gentle, Preset::Strong]
                .into_iter()
                .enumerate()
            {
                let x = 12.0 + 18.0 * i as f64;
                p.rect(x, 12.0, 14.0, 14.0, lit(hunt.preset == preset));
            }
            p.rect(80.0, 12.0, 14.0, 14.0, lit(hunt.mouse_assist));
            p.rect(98.0, 12.0, 14.0, 14.0, lit(hunt.settings.strength.lock_on));
        }
        // The reticle, tinted while a target is chosen (Q10 B).
        let tint = if hunt.target.is_some() {
            srgb(255, 90, 60, 255)
        } else {
            srgb(255, 255, 255, 255)
        };
        p.rect(cx - 8.0, cy - 1.0, 16.0, 2.0, tint);
        p.rect(cx - 1.0, cy - 8.0, 2.0, 16.0, tint);
    }
}
