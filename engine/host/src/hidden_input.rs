//! The web's hidden input, its logic without a page (track G; `DECISIONS.md`, 2026-11-15,
//! "Track G, text input as built, and the web keyboard"). On the web the host keeps a
//! transparent `<input>` over the field being edited, so a phone shows its own keyboard and the
//! browser keeps the field above it (answer 1). The canvas's own tap handler focuses it when a
//! tap lands on a field the game reported ahead of time (`Game::text_field_areas`), inside the
//! tap, since iPhones open the keyboard only then (answer 2; WebKit bug 195884; not confirmed
//! on a real iPhone).
//!
//! While it has focus the page's key events go to it, not the canvas, so its events are turned
//! into the engine's here: typed text from `beforeinput` (the input is kept empty), editing keys
//! from `keydown`, the input method's composition from its composition events, and other keys
//! (Enter, Escape, Tab, up, down, shortcuts) as key presses for the game. The page glue is the
//! window host's (`app.rs`).

use crate::text_entry::DeviceArea;
use engine_platform::input::{InputEvent, Key, TextEdit};

/// A rectangle in CSS pixels in the page's viewport (what `getBoundingClientRect` and a pointer
/// event's `clientX` use).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CssArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl CssArea {
    /// Whether `(x, y)` is inside: left and top edges in, right and bottom out (as M1's).
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// An area in the canvas's device pixels ([`crate::text_entry::TextEntry`]'s) in CSS pixels:
/// over `scale_factor` (device pixels per CSS pixel), moved by the canvas's place in the page.
/// A scale factor that isn't above 0 and finite counts as 1.
pub fn css_area(device: DeviceArea, scale_factor: f64, canvas_at: (f64, f64)) -> CssArea {
    let k = if scale_factor > 0.0 && scale_factor.is_finite() {
        scale_factor
    } else {
        1.0
    };
    CssArea {
        x: canvas_at.0 + device.x / k,
        y: canvas_at.1 + device.y / k,
        width: device.width / k,
        height: device.height / k,
    }
}

/// Whether a tap at `(x, y)` lands on one of `areas`.
pub fn tap_lands(areas: &[CssArea], x: f64, y: f64) -> bool {
    areas.iter().any(|a| a.contains(x, y))
}

/// What a page event gives the engine, and whether its default is stopped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Handled {
    pub events: Vec<InputEvent>,
    pub prevent: bool,
}

/// A `keydown` on the hidden input: its `code`, `key`, modifiers, `isComposing` (or a key of
/// "Process", which browsers give a key an input method takes) and `repeat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyDown<'a> {
    pub code: &'a str,
    pub key: &'a str,
    pub ctrl: bool,
    pub meta: bool,
    pub alt: bool,
    pub composing: bool,
    pub repeat: bool,
}

fn edit_for(key: &str) -> Option<TextEdit> {
    Some(match key {
        "Backspace" => TextEdit::Backspace,
        "Delete" => TextEdit::Delete,
        "ArrowLeft" => TextEdit::Left,
        "ArrowRight" => TextEdit::Right,
        "Home" => TextEdit::Home,
        "End" => TextEdit::End,
        _ => return None,
    })
}

/// A key pressed on the hidden input. An editing key is an edit, its default stopped (so no
/// `beforeinput` repeats it). A key that types is left to `beforeinput`, so input methods and
/// dead keys work. A key an input method is taking, and an "Unidentified" one (Android
/// keyboards'), are the browser's. Anything else goes to the game as a key press (Enter,
/// Escape, Tab, up, down, function keys, and Control or command shortcuts); its default is
/// stopped, except a shortcut's, so paste still pastes.
pub fn key_down(k: KeyDown) -> Handled {
    if k.composing || k.key == "Process" || k.key == "Unidentified" || k.key.is_empty() {
        return Handled::default();
    }
    if let Some(edit) = edit_for(k.key) {
        return Handled {
            events: vec![InputEvent::Edit { edit }],
            prevent: true,
        };
    }
    let shortcut = (k.ctrl && !k.alt) || k.meta;
    let types = k.key.chars().count() == 1 && !k.key.chars().any(char::is_control);
    if types && !shortcut {
        return Handled::default();
    }
    let events = Key::from_code(k.code)
        .map(|key| InputEvent::KeyDown {
            key,
            repeat: k.repeat,
        })
        .into_iter()
        .collect();
    Handled {
        events,
        prevent: !shortcut,
    }
}

/// A key released on the hidden input: always a key release, so a key held from before lets go.
pub fn key_up(code: &str) -> Vec<InputEvent> {
    Key::from_code(code)
        .map(|key| InputEvent::KeyUp { key })
        .into_iter()
        .collect()
}

/// A `beforeinput` on the hidden input: its `inputType`, its `data` (or, for a paste, the
/// pasted text), and `isComposing`. Typed and pasted text is text and a delete an edit, each
/// stopped so the input stays empty; what an input method composes is left to the composition
/// events (the browser shows it in the input meanwhile); anything else is stopped and does
/// nothing.
pub fn before_input(input_type: &str, data: Option<&str>, composing: bool) -> Handled {
    let composition = matches!(
        input_type,
        "insertCompositionText" | "deleteCompositionText" | "insertFromComposition"
    );
    if composing || composition {
        return Handled::default();
    }
    let events = match input_type {
        "insertText" | "insertFromPaste" | "insertFromDrop" => data
            .unwrap_or("")
            .chars()
            .map(|ch| InputEvent::Text { ch })
            .collect(),
        "deleteContentBackward"
        | "deleteWordBackward"
        | "deleteSoftLineBackward"
        | "deleteHardLineBackward" => vec![InputEvent::Edit {
            edit: TextEdit::Backspace,
        }],
        "deleteContentForward"
        | "deleteWordForward"
        | "deleteSoftLineForward"
        | "deleteHardLineForward" => vec![InputEvent::Edit {
            edit: TextEdit::Delete,
        }],
        _ => Vec::new(),
    };
    Handled {
        events,
        prevent: true,
    }
}

/// A UTF-16 offset into `text` in characters.
fn chars_at(text: &str, units: u32) -> u32 {
    let mut seen = 0u32;
    let mut chars = 0u32;
    for ch in text.chars() {
        if seen >= units {
            break;
        }
        seen += ch.len_utf16() as u32;
        chars += 1;
    }
    chars
}

/// A `compositionupdate`: the composition is the input's value (kept empty otherwise), its caret
/// the input's selection in UTF-16 units (`selectionStart`, `selectionEnd`).
pub fn composition_update(value: &str, selection: Option<(u32, u32)>) -> Vec<InputEvent> {
    let mut events = vec![InputEvent::ComposeClear];
    events.extend(value.chars().map(|ch| InputEvent::ComposeChar { ch }));
    if !value.is_empty()
        && let Some((start, end)) = selection
    {
        events.push(InputEvent::ComposeCaret {
            start: chars_at(value, start),
            end: chars_at(value, end),
        });
    }
    events
}

/// A `compositionend`: what was composed is typed (the glue empties the input after).
pub fn composition_end(data: &str) -> Vec<InputEvent> {
    let mut events = vec![InputEvent::ComposeClear];
    events.extend(data.chars().map(|ch| InputEvent::Text { ch }));
    events
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tap {
    None,
    /// The canvas focused the input for a tap whose step hasn't run.
    Waiting,
    /// A step has run since.
    Stepped,
}

/// Whether the hidden input, holding focus while the game wants no text, should be let go. A tap
/// on a field focuses it before the game has stepped the tap and started editing, so it is kept
/// until a step has run; then, if the game still wants no text (the tap was a drag), it goes.
#[derive(Clone, Debug)]
pub struct TapFocus {
    tap: Tap,
}

impl Default for TapFocus {
    fn default() -> Self {
        Self::new()
    }
}

impl TapFocus {
    pub fn new() -> Self {
        TapFocus { tap: Tap::None }
    }

    /// The canvas's tap handler focused the input.
    pub fn tapped(&mut self) {
        self.tap = Tap::Waiting;
    }

    /// A frame ran `steps` steps.
    pub fn stepped(&mut self, steps: u32) {
        if self.tap == Tap::Waiting && steps > 0 {
            self.tap = Tap::Stepped;
        }
    }

    /// At a frame's start: whether an input holding focus should be let go, given whether the
    /// game wants text now.
    pub fn release(&mut self, wanted: bool) -> bool {
        if wanted {
            self.tap = Tap::None;
            return false;
        }
        match self.tap {
            Tap::Waiting => false,
            Tap::Stepped | Tap::None => {
                self.tap = Tap::None;
                true
            }
        }
    }
}
