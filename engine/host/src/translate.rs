//! winit and gilrs events, in engine terms: keys by physical code, pointers in logical
//! coordinates, the wheel in logical pixels with the browser's sign, gamepads by Standard
//! Gamepad position with stick up negative.

use engine_platform::input::{
    InputEvent, Key, MouseButton, PadAxis, PadButton, PointerKind, TextEdit,
};
use engine_platform::viewport::Viewport;
use std::collections::BTreeMap;
use winit::dpi::PhysicalPosition;
use winit::event::{
    ButtonSource, ElementState, FingerId, Ime, MouseButton as WinitMouseButton, MouseScrollDelta,
    PointerKind as WinitPointerKind, PointerSource, WindowEvent,
};
use winit::keyboard::{KeyCode, PhysicalKey};

/// The mouse's pointer id.
pub const MOUSE_ID: u64 = 0;
/// The pen's pointer id. Tablets report one tool at a time.
pub const PEN_ID: u64 = 1;
/// Touches get ids from here up, never reused.
const FIRST_TOUCH_ID: u64 = 2;

/// The engine key for a winit key code. Both are named by the W3C KeyboardEvent `code`
/// values (winit 0.31 uses the keyboard-types crate's `Code`).
pub fn key_code(code: KeyCode) -> Option<Key> {
    Key::from_code(&code.to_string())
}

/// The engine button for a gilrs button. gilrs's `LeftTrigger` is the shoulder button and
/// `LeftTrigger2` the trigger.
pub fn pad_button(button: gilrs::Button) -> Option<PadButton> {
    use gilrs::Button as G;
    Some(match button {
        G::South => PadButton::South,
        G::East => PadButton::East,
        G::West => PadButton::West,
        G::North => PadButton::North,
        G::LeftTrigger => PadButton::LeftShoulder,
        G::RightTrigger => PadButton::RightShoulder,
        G::LeftTrigger2 => PadButton::LeftTrigger,
        G::RightTrigger2 => PadButton::RightTrigger,
        G::Select => PadButton::Select,
        G::Start => PadButton::Start,
        G::LeftThumb => PadButton::LeftStick,
        G::RightThumb => PadButton::RightStick,
        G::DPadUp => PadButton::DPadUp,
        G::DPadDown => PadButton::DPadDown,
        G::DPadLeft => PadButton::DPadLeft,
        G::DPadRight => PadButton::DPadRight,
        G::Mode => PadButton::Home,
        G::C | G::Z | G::Unknown => return None,
    })
}

/// The engine axis and value for a gilrs stick axis. gilrs reports up as positive on every
/// platform (`gilrs_core::IS_Y_AXIS_REVERSED` corrects the ones that don't); the engine's up
/// is -1. D-pad axes arrive as buttons through gilrs's dpad filter, and triggers through
/// [`pad_event`]'s button values.
pub fn pad_axis(axis: gilrs::Axis, value: f32) -> Option<(PadAxis, f64)> {
    use gilrs::Axis as A;
    let value = value as f64;
    Some(match axis {
        A::LeftStickX => (PadAxis::LeftX, value),
        A::LeftStickY => (PadAxis::LeftY, 0.0 - value),
        A::RightStickX => (PadAxis::RightX, value),
        A::RightStickY => (PadAxis::RightY, 0.0 - value),
        A::LeftZ | A::RightZ | A::DPadX | A::DPadY | A::Unknown => return None,
    })
}

/// A gilrs event for the pad in slot `pad`.
pub fn pad_event(pad: u32, event: &gilrs::EventType) -> Option<InputEvent> {
    use gilrs::EventType as E;
    match *event {
        E::ButtonPressed(button, _) => {
            pad_button(button).map(|button| InputEvent::PadButtonDown { pad, button })
        }
        E::ButtonReleased(button, _) => {
            pad_button(button).map(|button| InputEvent::PadButtonUp { pad, button })
        }
        E::ButtonChanged(button, value, _) => {
            let axis = match button {
                gilrs::Button::LeftTrigger2 => PadAxis::LeftTrigger,
                gilrs::Button::RightTrigger2 => PadAxis::RightTrigger,
                _ => return None,
            };
            Some(InputEvent::PadAxisMoved {
                pad,
                axis,
                value: value as f64,
            })
        }
        E::AxisChanged(axis, value, _) => {
            pad_axis(axis, value).map(|(axis, value)| InputEvent::PadAxisMoved { pad, axis, value })
        }
        E::Disconnected => Some(InputEvent::PadDisconnected { pad }),
        _ => None,
    }
}

fn mouse_button(button: WinitMouseButton) -> Option<MouseButton> {
    Some(match button {
        WinitMouseButton::Left => MouseButton::Left,
        WinitMouseButton::Right => MouseButton::Right,
        WinitMouseButton::Middle => MouseButton::Middle,
        WinitMouseButton::Back => MouseButton::Back,
        WinitMouseButton::Forward => MouseButton::Forward,
        _ => return None,
    })
}

/// The text field's edit for a logical key, if it is an editing key.
fn text_edit(key: &winit::keyboard::Key) -> Option<TextEdit> {
    use winit::keyboard::{Key as Logical, NamedKey};
    let Logical::Named(named) = key else {
        return None;
    };
    Some(match named {
        NamedKey::Backspace => TextEdit::Backspace,
        NamedKey::Delete => TextEdit::Delete,
        NamedKey::ArrowLeft => TextEdit::Left,
        NamedKey::ArrowRight => TextEdit::Right,
        NamedKey::Home => TextEdit::Home,
        NamedKey::End => TextEdit::End,
        _ => return None,
    })
}

/// Translates window events, keeping the touch id table.
#[derive(Debug)]
pub struct Translator {
    touches: BTreeMap<usize, u64>,
    next_touch_id: u64,
    /// The surface's size against the window's in device pixels (below 1 for a clamped web
    /// canvas, `engine_render::scale::clamp_side`).
    surface_scale: f64,
    /// The game wants text: keys that type are text ([`Translator::set_text_input`]).
    text_input: bool,
    /// The input method is composing something, so turning text off clears it.
    composing: bool,
    /// Control without Alt (AltGr reads as both on Windows), or the command or Windows key, is
    /// held, so a letter is a shortcut, not text.
    shortcut_held: bool,
}

impl Default for Translator {
    fn default() -> Self {
        Self::new()
    }
}

impl Translator {
    pub fn new() -> Self {
        Translator {
            touches: BTreeMap::new(),
            next_touch_id: FIRST_TOUCH_ID,
            surface_scale: 1.0,
            text_input: false,
            composing: false,
            shortcut_held: false,
        }
    }

    /// Whether the game wants text now (track G; `DECISIONS.md`, 2026-11-15, "Track G, text
    /// input"). While it does, [`Translator::window_events`] gives a key that types as
    /// `InputEvent::Text` and an editing key (Backspace, Delete, the left and right arrows,
    /// Home, End; by logical key, with their repeats) as `InputEvent::Edit`, not as key
    /// presses, so typing never triggers the game's keys; the input method's composition and
    /// commits come through too. Other keys (Enter, Escape, Tab, up and down) and every
    /// release stay keys.
    pub fn set_text_input(&mut self, on: bool) {
        self.set_text_input_into(on, &mut Vec::new());
    }

    /// [`Translator::set_text_input`], with what that sends: turning text off while the input
    /// method was composing ends the composition (`InputEvent::ComposeClear` onto `out`).
    pub fn set_text_input_into(&mut self, on: bool, out: &mut Vec<InputEvent>) {
        if !on && self.composing {
            out.push(InputEvent::ComposeClear);
            self.composing = false;
        }
        self.text_input = on;
    }

    pub fn text_input(&self) -> bool {
        self.text_input
    }

    /// Every input event for `event`, onto `out`: [`Translator::window_event`]'s, or, while
    /// the game wants text ([`Translator::set_text_input`]), the text, edits and composition a
    /// key or the input method gives.
    pub fn window_events(
        &mut self,
        event: &WindowEvent,
        viewport: &Viewport,
        wheel_line_px: f64,
        out: &mut Vec<InputEvent>,
    ) {
        match event {
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.shortcut_held = (state.control_key() && !state.alt_key()) || state.meta_key();
                return;
            }
            WindowEvent::Ime(ime) => {
                if self.text_input {
                    self.ime(ime, out);
                }
                return;
            }
            WindowEvent::KeyboardInput {
                event: key,
                is_synthetic: false,
                ..
            } if self.text_input && key.state == ElementState::Pressed => {
                if let Some(edit) = text_edit(&key.logical_key) {
                    out.push(InputEvent::Edit { edit });
                    return;
                }
                let typed = key.text.as_deref().unwrap_or("");
                if !self.shortcut_held && typed.chars().any(|c| !c.is_control()) {
                    out.extend(
                        typed
                            .chars()
                            .filter(|c| !c.is_control())
                            .map(|ch| InputEvent::Text { ch }),
                    );
                    return;
                }
            }
            _ => {}
        }
        out.extend(self.window_event(event, viewport, wheel_line_px));
    }

    /// The input method's events: its composition, with byte offsets turned into characters,
    /// and its commits as text.
    fn ime(&mut self, ime: &Ime, out: &mut Vec<InputEvent>) {
        match ime {
            Ime::Preedit(text, caret) => {
                out.push(InputEvent::ComposeClear);
                out.extend(text.chars().map(|ch| InputEvent::ComposeChar { ch }));
                if let Some((start, end)) = caret {
                    let chars = |bytes: usize| text.get(..bytes).map_or(0, |s| s.chars().count());
                    out.push(InputEvent::ComposeCaret {
                        start: chars(*start) as u32,
                        end: chars(*end) as u32,
                    });
                }
                self.composing = !text.is_empty();
            }
            Ime::Commit(text) => {
                out.push(InputEvent::ComposeClear);
                out.extend(text.chars().map(|ch| InputEvent::Text { ch }));
                self.composing = false;
            }
            Ime::Disabled => {
                out.push(InputEvent::ComposeClear);
                self.composing = false;
            }
            // Deleting around the caret needs the field's text, which the host doesn't have.
            Ime::Enabled | Ime::DeleteSurrounding { .. } => {}
        }
    }

    /// Scales pointer positions by `scale` before the viewport: the surface's size against the
    /// window's, below 1 when the web canvas is clamped.
    pub fn set_surface_scale(&mut self, scale: f64) {
        self.surface_scale = scale;
    }

    /// A finger's id, assigning one if it is new.
    fn touch(&mut self, finger: FingerId) -> u64 {
        let next = &mut self.next_touch_id;
        *self.touches.entry(finger.into_raw()).or_insert_with(|| {
            let id = *next;
            *next += 1;
            id
        })
    }

    /// A finger that just touched down: always a new id, since the system may reuse finger
    /// ids.
    fn new_touch(&mut self, finger: FingerId) -> u64 {
        self.touches.remove(&finger.into_raw());
        self.touch(finger)
    }

    fn pointer(&mut self, source: &PointerSource) -> Option<(u64, PointerKind)> {
        match source {
            PointerSource::Mouse => Some((MOUSE_ID, PointerKind::Mouse)),
            PointerSource::Touch { finger_id, .. } => {
                Some((self.touch(*finger_id), PointerKind::Touch))
            }
            PointerSource::TabletTool { .. } => Some((PEN_ID, PointerKind::Pen)),
            // Unknown sources, and any winit adds (its enums are non-exhaustive).
            _ => None,
        }
    }

    /// The input event for `event`, if it is input. Pointer positions use `viewport`; wheel
    /// line steps count `wheel_line_px` logical pixels.
    pub fn window_event(
        &mut self,
        event: &WindowEvent,
        viewport: &Viewport,
        wheel_line_px: f64,
    ) -> Option<InputEvent> {
        let s = self.surface_scale;
        let logical = |p: &PhysicalPosition<f64>| viewport.to_logical(p.x * s, p.y * s);
        match event {
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                // Synthetic presses come for keys already held when focus returns; they would
                // count as new presses. Focus loss already released everything.
                if *is_synthetic {
                    return None;
                }
                let PhysicalKey::Code(code) = event.physical_key else {
                    return None;
                };
                let key = key_code(code)?;
                Some(match event.state {
                    ElementState::Pressed => InputEvent::KeyDown {
                        key,
                        repeat: event.repeat,
                    },
                    ElementState::Released => InputEvent::KeyUp { key },
                })
            }
            WindowEvent::PointerEntered { position, kind, .. } => {
                let (id, kind) = match kind {
                    WinitPointerKind::Mouse => (MOUSE_ID, PointerKind::Mouse),
                    WinitPointerKind::Touch(finger) => {
                        (self.new_touch(*finger), PointerKind::Touch)
                    }
                    WinitPointerKind::TabletTool(_) => (PEN_ID, PointerKind::Pen),
                    _ => return None,
                };
                let (x, y) = logical(position);
                Some(InputEvent::PointerMoved { id, kind, x, y })
            }
            WindowEvent::PointerMoved {
                position, source, ..
            } => {
                let (id, kind) = self.pointer(source)?;
                let (x, y) = logical(position);
                Some(InputEvent::PointerMoved { id, kind, x, y })
            }
            WindowEvent::PointerButton {
                state,
                position,
                button,
                ..
            } => {
                let (id, kind, button) = match button {
                    ButtonSource::Mouse(b) => (MOUSE_ID, PointerKind::Mouse, mouse_button(*b)?),
                    ButtonSource::Touch { finger_id, .. } => (
                        self.touch(*finger_id),
                        PointerKind::Touch,
                        MouseButton::Left,
                    ),
                    ButtonSource::TabletTool { button, .. } => {
                        let b: Option<WinitMouseButton> = (*button).into();
                        (PEN_ID, PointerKind::Pen, mouse_button(b?)?)
                    }
                    _ => return None,
                };
                let (x, y) = logical(position);
                Some(match state {
                    ElementState::Pressed => InputEvent::PointerDown {
                        id,
                        kind,
                        button,
                        x,
                        y,
                    },
                    ElementState::Released => InputEvent::PointerUp {
                        id,
                        kind,
                        button,
                        x,
                        y,
                    },
                })
            }
            WindowEvent::PointerLeft { kind, .. } => {
                let id = match kind {
                    WinitPointerKind::Mouse => MOUSE_ID,
                    WinitPointerKind::Touch(finger) => self.touches.remove(&finger.into_raw())?,
                    WinitPointerKind::TabletTool(_) => PEN_ID,
                    _ => return None,
                };
                Some(InputEvent::PointerGone { id })
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // winit's positive moves the content right and down; the browser's (and the
                // engine's) scrolls toward the right and bottom. `0.0 - v` never gives -0.0.
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        (*x as f64 * wheel_line_px, *y as f64 * wheel_line_px)
                    }
                    MouseScrollDelta::PixelDelta(p) => (
                        viewport.length_to_logical(p.x),
                        viewport.length_to_logical(p.y),
                    ),
                    _ => return None,
                };
                Some(InputEvent::Wheel {
                    dx: 0.0 - dx,
                    dy: 0.0 - dy,
                })
            }
            _ => None,
        }
    }
}
