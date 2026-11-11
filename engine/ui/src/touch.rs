//! On-screen touch controls drawn in the scene's screen pass (track G, M2; `DECISIONS.md`,
//! "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13": the controls' logic is in
//! engine-platform, their drawing here). A [`TouchDraw`] turns what
//! [`TouchControls::drawn`] reports into sprites: a stick's base and knob, and each button's
//! panel with its icon. Look zones draw nothing.
//!
//! The look is passed in by the game in code, like the rest of the UI's (styled in code until
//! M15). Pieces move with `set_transform`, so the scene blends a knob between steps; a stick
//! picked up or let go, and anything that was hidden, jumps instead, so a floating base never
//! sweeps across the screen from its resting place.

use crate::draw::{Piece, sprite};
use crate::style::{Rect, SpriteStyle};
use engine_platform::input::touch::{Drawn, TouchControls};
use engine_render::color::Color;
use engine_render::scene::{NodeId, Pass, Scene};

/// How the controls look: sprites from the game's atlas, each stretched over its control.
#[derive(Clone, Debug, PartialEq)]
pub struct TouchLook {
    /// Stretched over the square around a stick's base circle.
    pub stick_base: SpriteStyle,
    pub stick_knob: SpriteStyle,
    /// The knob's width as a part of the base's.
    pub knob_scale: f64,
    /// A button's panel, and the one drawn while it is pressed (or, for a toggle, on).
    pub button: SpriteStyle,
    pub button_pressed: SpriteStyle,
    /// Icons drawn centred on buttons, by the button's virtual id.
    pub icons: Vec<(u32, SpriteStyle)>,
    /// An icon's side as a part of its button's shorter side.
    pub icon_scale: f64,
}

/// What a piece is: the control's kind and id, and which of its sprites.
type Role = (u8, u32);

const BASE: u8 = 0;
const KNOB: u8 = 1;
const PANEL: u8 = 2;
const ICON: u8 = 3;

/// One piece's scene node and what it last showed.
#[derive(Clone, Copy, Debug)]
struct Shown {
    handle: NodeId,
    role: Role,
    visible: bool,
    held: bool,
}

/// Draws a game's [`TouchControls`] as screen-pass nodes on one layer.
#[derive(Debug)]
pub struct TouchDraw {
    look: TouchLook,
    layer: i32,
    shown: Vec<Shown>,
}

/// `style` at `opacity`: its tint scaled (colors are premultiplied).
fn faded(style: &SpriteStyle, opacity: f64) -> SpriteStyle {
    let o = opacity.clamp(0.0, 1.0) as f32;
    SpriteStyle {
        tint: style.tint.multiply(Color::linear(1.0, 1.0, 1.0, o)),
        ..*style
    }
}

/// A square of `side` centred on `center`.
fn square(center: (f64, f64), side: f64) -> Rect {
    Rect::new(center.0 - side / 2.0, center.1 - side / 2.0, side, side)
}

impl TouchDraw {
    /// A drawer with the game's `look`, on screen-pass layer `layer` (below the UI's own, so
    /// menus cover the controls).
    pub fn new(look: TouchLook, layer: i32) -> TouchDraw {
        TouchDraw {
            look,
            layer,
            shown: Vec::new(),
        }
    }

    pub fn look(&self) -> &TouchLook {
        &self.look
    }

    pub fn set_look(&mut self, look: TouchLook) {
        self.look = look;
    }

    /// What to draw for `drawn`, in order: each piece, its role, and whether its stick is held.
    fn pieces(&self, drawn: &[Drawn]) -> Vec<(Piece, Role, bool)> {
        let mut pieces = Vec::new();
        for control in drawn {
            match *control {
                Drawn::Stick {
                    id,
                    base,
                    knob,
                    radius,
                    held,
                    opacity,
                } => {
                    let side = 2.0 * radius;
                    let parts = [
                        (BASE, &self.look.stick_base, square(base, side)),
                        (
                            KNOB,
                            &self.look.stick_knob,
                            square(knob, side * self.look.knob_scale),
                        ),
                    ];
                    for (part, style, rect) in parts {
                        let mut piece = sprite(&faded(style, opacity), rect);
                        piece.visible &= opacity > 0.0;
                        pieces.push((piece, (part, id), held));
                    }
                }
                Drawn::Button {
                    id,
                    area,
                    pressed,
                    opacity,
                } => {
                    let rect = Rect::new(area.x, area.y, area.width, area.height);
                    let panel = if pressed {
                        &self.look.button_pressed
                    } else {
                        &self.look.button
                    };
                    let mut piece = sprite(&faded(panel, opacity), rect);
                    piece.visible &= opacity > 0.0;
                    pieces.push((piece, (PANEL, id), false));
                    if let Some((_, icon)) = self.look.icons.iter().find(|(i, _)| *i == id) {
                        let side = area.width.min(area.height) * self.look.icon_scale;
                        let mut piece = sprite(&faded(icon, opacity), square(rect.center(), side));
                        piece.visible &= opacity > 0.0;
                        pieces.push((piece, (ICON, id), false));
                    }
                }
            }
        }
        pieces
    }

    /// Brings the game's scene up to date with the controls: call it once per fixed step, after
    /// the scene's `begin_step` and the step's input.
    pub fn sync(&mut self, scene: &mut Scene, controls: &TouchControls) {
        let pieces = self.pieces(&controls.drawn());
        let same = pieces.len() == self.shown.len()
            && pieces
                .iter()
                .zip(&self.shown)
                .all(|((_, role, _), shown)| *role == shown.role);
        if !same {
            // Another layout's controls: new nodes, in place from their first frame.
            for shown in self.shown.drain(..) {
                scene.remove(shown.handle);
            }
            for (piece, role, held) in &pieces {
                let handle = scene.add(
                    Pass::Screen,
                    None,
                    self.layer,
                    piece.visual,
                    piece.transform,
                );
                scene.set_visible(handle, piece.visible);
                self.shown.push(Shown {
                    handle,
                    role: *role,
                    visible: piece.visible,
                    held: *held,
                });
            }
            return;
        }
        for (shown, (piece, _, held)) in self.shown.iter_mut().zip(&pieces) {
            scene.set_visual(shown.handle, piece.visual);
            if shown.visible && shown.held == *held {
                scene.set_transform(shown.handle, piece.transform);
            } else {
                scene.teleport(shown.handle, piece.transform);
            }
            scene.set_visible(shown.handle, piece.visible);
            shown.visible = piece.visible;
            shown.held = *held;
        }
    }

    /// Removes the controls' nodes from `scene` (they are added again on the next sync).
    pub fn clear(&mut self, scene: &mut Scene) {
        for shown in self.shown.drain(..) {
            scene.remove(shown.handle);
        }
    }
}
