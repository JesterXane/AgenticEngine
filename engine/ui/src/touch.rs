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
use crate::spec::{Arrange, Axis, Kind, Length, Place, Spec, TextAlign, WidgetId};
use crate::style::{NineSlice, Rect, SpriteStyle};
use crate::ui::{ScreenId, ScreenSpec, Ui, UiEvent};
use engine_platform::input::touch::{Drawn, TouchControls, TouchPrefs};
use engine_platform::input::{InputFrame, MouseButton};
use engine_platform::viewport::Insets;
use engine_render::color::Color;
use engine_render::scene::{NodeId, Pass, Rect as Source, Scene, TextureId};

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

impl TouchLook {
    /// Every sub-rectangle the look draws from, for the gutter lint
    /// (`engine_render::atlas::AtlasBuilder::gutter_lints`): the stick's base and knob, the
    /// button and its pressed look, then each icon in order.
    pub fn sources(&self) -> Vec<(TextureId, Source)> {
        let pieces = [
            &self.stick_base,
            &self.stick_knob,
            &self.button,
            &self.button_pressed,
        ];
        pieces
            .into_iter()
            .chain(self.icons.iter().map(|(_, icon)| icon))
            .map(|style| (style.texture, style.source))
            .collect()
    }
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

// The edit screen (design M2-Q7).

/// How the edit screen looks (logical pixels at UI scale 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditLook {
    pub panel: NineSlice,
    /// Stretched over the selected control (a frame, usually).
    pub selected: SpriteStyle,
    pub width: f64,
    pub spacing: f64,
    pub padding: Insets,
}

/// The edit screen's words, from the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditText<'a> {
    pub title: &'a str,
    pub size: &'a str,
    pub opacity: &'a str,
    pub mirror: &'a str,
    pub reset: &'a str,
    pub done: &'a str,
}

/// What an edit step did: whether the player's prefs changed (so the game may save them), and
/// whether the player is done (the Done button, or the back action).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edited {
    pub changed: bool,
    pub done: bool,
}

/// The screen where a player arranges the on-screen controls, from the UI's widgets: a panel
/// at the top with a size slider (for the selected control), an opacity slider, a left-handed
/// toggle, Reset and Done. The controls themselves stay where they are, drawn in full by the
/// game's [`TouchDraw`]; a press on one selects it, and dragging moves it. The game opens it,
/// steps it after each [`Ui::step`], and stores [`TouchPrefs::to_bytes`] when it is done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchEditor {
    pub screen: ScreenId,
    pub panel: WidgetId,
    pub size: WidgetId,
    pub opacity: WidgetId,
    pub mirror: WidgetId,
    pub reset: WidgetId,
    pub done: WidgetId,
    /// The frame over the selected control.
    pub highlight: WidgetId,
    look: EditLook,
    selected: Option<usize>,
    /// The pointer dragging the selected control, and where on the control it took hold.
    drag: Option<(u64, (f64, f64))>,
}

/// The sliders' step.
const EDIT_STEP: f64 = 0.05;

fn set_slider(ui: &mut Ui, id: WidgetId, to: f64) {
    let mut spec = ui.spec(id).clone();
    if let Kind::Slider { value, .. } = &mut spec.kind
        && *value != to
    {
        *value = to;
        ui.set_spec(id, spec);
    }
}

fn set_toggle(ui: &mut Ui, id: WidgetId, to: bool) {
    let mut spec = ui.spec(id).clone();
    if let Kind::Toggle { on, .. } = &mut spec.kind
        && *on != to
    {
        *on = to;
        ui.set_spec(id, spec);
    }
}

impl TouchEditor {
    /// Builds the screen (closed).
    pub fn new(ui: &mut Ui, look: &EditLook, text: &EditText) -> TouchEditor {
        let screen = ui.add_screen(ScreenSpec::default());
        let root = ui.root(screen);
        // Under the panel, so the panel covers it where they meet.
        let highlight = ui.add(root, Spec::image(look.selected, (0.0, 0.0)).hidden());
        let panel = ui.add(
            root,
            Spec::panel(look.panel)
                .at((0.5, 0.0), (0.0, 0.0))
                .size(Length::Px(look.width), Length::Fit)
                .padding(look.padding)
                .arrange(Arrange::stack(Axis::Vertical, look.spacing)),
        );
        ui.add(
            panel,
            Spec::label(text.title).text_layout(TextAlign::Center, false),
        );
        ui.add(panel, Spec::label(text.size));
        let (low, high) = TouchPrefs::SCALE;
        let size = ui.add(panel, Spec::slider(1.0, low, high, EDIT_STEP).disabled());
        ui.add(panel, Spec::label(text.opacity));
        let (low, high) = TouchPrefs::OPACITY;
        let opacity = ui.add(panel, Spec::slider(1.0, low, high, EDIT_STEP));
        let mirror = ui.add(panel, Spec::toggle(text.mirror, false));
        let reset = ui.add(panel, Spec::button(text.reset));
        let done = ui.add(panel, Spec::button(text.done));
        TouchEditor {
            screen,
            panel,
            size,
            opacity,
            mirror,
            reset,
            done,
            highlight,
            look: *look,
            selected: None,
            drag: None,
        }
    }

    /// Opens the screen and puts `controls` in editing: they let go of everything, claim
    /// nothing, and are drawn in full.
    pub fn open(&mut self, ui: &mut Ui, controls: &mut TouchControls) {
        controls.set_editing(true);
        ui.open(self.screen);
        self.selected = None;
        self.drag = None;
        self.refresh(ui, controls);
    }

    /// Closes the screen (if it is on top) and gives the controls back to play.
    pub fn close(&mut self, ui: &mut Ui, controls: &mut TouchControls) {
        if ui.top() == Some(self.screen) {
            ui.close();
        }
        controls.set_editing(false);
        self.selected = None;
        self.drag = None;
    }

    /// The selected control, by its place in the controls' current layout.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// One fixed step, after [`Ui::step`]: applies the screen's own events from `events`, and
    /// the step's presses and drags on the controls from `input`.
    pub fn step<A: Copy + Ord>(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        input: &InputFrame<A>,
        controls: &mut TouchControls,
    ) -> Edited {
        let mut edited = Edited::default();
        for event in events {
            match *event {
                UiEvent::SliderChanged(id, value) if id == self.size => {
                    if let Some(index) = self.selected {
                        controls.resize_control(index, value);
                        edited.changed = true;
                    }
                }
                UiEvent::SliderChanged(id, value) if id == self.opacity => {
                    let mut prefs = controls.prefs().clone();
                    prefs.set_opacity(value);
                    controls.set_prefs(prefs);
                    edited.changed = true;
                }
                UiEvent::Toggled(id, on) if id == self.mirror => {
                    let mut prefs = controls.prefs().clone();
                    prefs.set_mirror(on);
                    controls.set_prefs(prefs);
                    edited.changed = true;
                }
                UiEvent::Activated(id) if id == self.reset => {
                    controls.reset_prefs();
                    edited.changed = true;
                }
                UiEvent::Activated(id) if id == self.done => edited.done = true,
                UiEvent::Back(screen) if screen == self.screen => edited.done = true,
                _ => {}
            }
        }
        // Presses and lifts, in order, where they happened: a press on a control (not through
        // the panel) selects it and takes hold; the lift lets go.
        let panel = ui.rect(self.panel);
        for press in input.pointer_presses() {
            if press.button != MouseButton::Left {
                continue;
            }
            let at = (press.x, press.y);
            if press.down {
                if self.drag.is_none()
                    && !panel.contains(at)
                    && let Some(index) = controls.control_at(at)
                    && let Some(area) = controls.area(index)
                {
                    self.selected = Some(index);
                    self.drag = Some((press.id, (at.0 - area.x, at.1 - area.y)));
                }
            } else if self.drag.is_some_and(|(id, _)| id == press.id) {
                edited.changed |= self.drag_to(controls, at);
                self.drag = None;
            }
        }
        // A pointer still holding a control carries it; one gone without lifting lets go.
        if let Some((id, _)) = self.drag {
            match input.pointer(id) {
                Some(pointer) => edited.changed |= self.drag_to(controls, (pointer.x, pointer.y)),
                None => self.drag = None,
            }
        }
        self.refresh(ui, controls);
        edited
    }

    /// Moves the held control so the point it was taken by is under `at` (as far as the view
    /// allows); whether it moved.
    fn drag_to(&self, controls: &mut TouchControls, at: (f64, f64)) -> bool {
        let (Some(index), Some((_, hold))) = (self.selected, self.drag) else {
            return false;
        };
        let Some(area) = controls.area(index) else {
            return false;
        };
        controls.move_control(index, at.0 - hold.0 - area.x, at.1 - hold.1 - area.y);
        controls.area(index) != Some(area)
    }

    /// The widgets show the prefs, and the highlight sits on the selected control.
    fn refresh(&self, ui: &mut Ui, controls: &TouchControls) {
        let prefs = controls.prefs();
        set_slider(ui, self.opacity, prefs.opacity());
        set_toggle(ui, self.mirror, prefs.mirror());
        let scale = self
            .selected
            .and_then(|index| controls.control_id(index))
            .map(|(kind, id)| prefs.scale(kind, id));
        set_slider(ui, self.size, scale.unwrap_or(1.0));
        ui.set_enabled(self.size, scale.is_some());
        let area = self.selected.and_then(|index| controls.area(index));
        let mut spec = ui.spec(self.highlight).clone();
        match area {
            Some(area) => {
                // The screen's root is the safe rectangle, and lengths are before the UI scale.
                let s = ui.settings().ui_scale();
                spec.visible = true;
                spec.kind = Kind::Image {
                    sprite: self.look.selected,
                    size: (area.width / s, area.height / s),
                };
                spec.place = Place::At {
                    anchor: (0.0, 0.0),
                    offset: ((area.x - ui.safe.x) / s, (area.y - ui.safe.y) / s),
                };
            }
            None => spec.visible = false,
        }
        if &spec != ui.spec(self.highlight) {
            ui.set_spec(self.highlight, spec);
        }
    }
}
