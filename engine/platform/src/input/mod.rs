//! Input action map: the window host reports [`InputEvent`]s in engine terms, games bind their
//! own action enum to keys, buttons, pointers, axes and sticks, and each simulation step takes
//! one [`InputFrame`], a plain snapshot that replays can record and hash.
//!
//! Button behavior follows Meat Grinder's `src/input.js`: an action is held while any bound
//! source is held; every new source press counts (key auto-repeat does not), so a tap shorter
//! than a step still registers; losing focus releases everything.
//!
//! Coordinates are logical, with the origin top-left and y down; stick up is -1 to match (as in
//! the W3C Gamepad "Standard Gamepad" layout). When several sources drive one axis or stick,
//! the one with the largest magnitude wins, as in Unity's legacy Input Manager ("the query
//! returns the axis with the largest absolute value"); opposite keys cancel first. Sticks and
//! triggers use Josh Sutphin's scaled radial dead zone ("Doing Thumbstick Dead Zones Right",
//! 2013), with the output magnitude clamped to 1.
//!
//! **Virtual sources** (track G, M2; `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9
//! and M13"): a button, a stick or a relative motion that something other than a device
//! drives, by id. On-screen touch controls turn the fingers they claim into these at event
//! time, so a game binds an action to a key, a pad button and an on-screen button alike.
//! **Deltas** are a fourth action kind beside buttons, axes and sticks: relative motion (a look
//! drag, or mouse motion while the pointer is locked) summed per step, in logical pixels.
//!
//! **Text input** (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input"): characters
//! typed or committed by an input method, editing keys, and the input method's composition, in
//! the frame for a text field ([`InputFrame::text`], [`InputFrame::composition`]). They press no
//! button and name no device. A frame without any hashes as before, so earlier goldens hold.

mod keys;
pub mod touch;

pub use keys::Key;

use engine_core::math::sqrt;
use engine_core::state_hash::{StateHash, StateHasher};
use std::collections::{BTreeMap, BTreeSet};

/// Default dead zone for sticks and triggers: 0.25, Josh Sutphin's example value.
pub const DEFAULT_DEAD_ZONE: f64 = 0.25;

/// Buttons of the W3C Gamepad "Standard Gamepad" layout (https://www.w3.org/TR/gamepad/),
/// named by position, in its index order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PadButton {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    Select,
    Start,
    LeftStick,
    RightStick,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    Home,
}

/// Analog gamepad axes. Sticks are in [-1, 1] with left and up negative; triggers in [0, 1].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}

/// A gamepad stick: two axes read together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stick {
    Left,
    Right,
}

impl Stick {
    fn axes(self) -> (PadAxis, PadAxis) {
        match self {
            Stick::Left => (PadAxis::LeftX, PadAxis::LeftY),
            Stick::Right => (PadAxis::RightX, PadAxis::RightY),
        }
    }
}

/// Which gamepad a binding listens to: any of them, or the pad the host numbered `n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PadSlot {
    Any,
    Index(u32),
}

impl PadSlot {
    fn accepts(self, pad: u32) -> bool {
        match self {
            PadSlot::Any => true,
            PadSlot::Index(n) => n == pad,
        }
    }
}

/// Mouse and pen buttons. A finger is a touch pointer pressing `Left`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PointerKind {
    Mouse,
    Pen,
    Touch,
}

/// A digital input that can drive a button action. `Mouse` also matches pens; `Touch` matches
/// any finger the map is told about; `Virtual` is the virtual button with that id
/// ([`InputEvent::VirtualDown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Key(Key),
    Mouse(MouseButton),
    Touch,
    Pad(PadSlot, PadButton),
    Virtual(u32),
}

/// What drives a one-dimensional axis action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisSource {
    /// -1 while `negative` is held, +1 while `positive` is; 0 for both or neither.
    Keys { negative: Button, positive: Button },
    /// A gamepad axis through a 1D scaled dead zone.
    Pad {
        slot: PadSlot,
        axis: PadAxis,
        dead_zone: f64,
    },
}

/// What drives a two-dimensional stick action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StickSource {
    /// Four buttons; diagonals are scaled to length 1.
    Keys {
        left: Button,
        right: Button,
        up: Button,
        down: Button,
    },
    /// A gamepad stick through the scaled radial dead zone.
    Pad {
        slot: PadSlot,
        stick: Stick,
        dead_zone: f64,
    },
    /// The virtual stick with this id ([`InputEvent::VirtualStick`]), taken as given: whatever
    /// drives it applies its own dead zone.
    Virtual(u32),
}

/// What drives a delta action: relative motion, summed per step, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeltaSource {
    /// The virtual delta with this id ([`InputEvent::VirtualDelta`]), such as a look drag.
    Virtual(u32),
    /// Mouse motion reported as [`InputEvent::MouseMotion`], which the host sends while the
    /// pointer is locked (mouse look).
    MouseMotion,
}

/// What the window host reports, already in engine terms and logical coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputEvent {
    KeyDown {
        key: Key,
        repeat: bool,
    },
    KeyUp {
        key: Key,
    },
    PointerMoved {
        id: u64,
        kind: PointerKind,
        x: f64,
        y: f64,
    },
    PointerDown {
        id: u64,
        kind: PointerKind,
        button: MouseButton,
        x: f64,
        y: f64,
    },
    PointerUp {
        id: u64,
        kind: PointerKind,
        button: MouseButton,
        x: f64,
        y: f64,
    },
    /// The pointer left, or its contact was cancelled: release its buttons and forget it.
    PointerGone {
        id: u64,
    },
    Wheel {
        dx: f64,
        dy: f64,
    },
    PadButtonDown {
        pad: u32,
        button: PadButton,
    },
    PadButtonUp {
        pad: u32,
        button: PadButton,
    },
    PadAxisMoved {
        pad: u32,
        axis: PadAxis,
        value: f64,
    },
    PadDisconnected {
        pad: u32,
    },
    FocusLost,
    /// A virtual button went down.
    VirtualDown {
        id: u32,
    },
    /// A virtual button came up.
    VirtualUp {
        id: u32,
    },
    /// A virtual stick's value now; it stays until the next one. Longer than 1 is scaled to
    /// length 1, and a value that isn't finite counts as (0, 0).
    VirtualStick {
        id: u32,
        x: f64,
        y: f64,
    },
    /// Relative motion from a virtual source, in logical pixels; it adds to the step's total.
    VirtualDelta {
        id: u32,
        dx: f64,
        dy: f64,
    },
    /// A tap from a virtual source (a short, still touch in a look zone), where it landed.
    VirtualTap {
        id: u32,
        x: f64,
        y: f64,
    },
    /// Relative mouse motion in logical pixels, sent while the pointer is locked.
    MouseMotion {
        dx: f64,
        dy: f64,
    },
    /// The player used `device` in a way no other event shows: on-screen controls send it for
    /// the fingers they claim, whose pointer events never reach the map.
    DeviceUsed {
        device: Device,
    },
    /// A character typed, or committed by the input method, for a text field. Control
    /// characters are dropped. It ends any composition.
    Text {
        ch: char,
    },
    /// An editing key for a text field (a key press or its auto-repeat, or a phone keyboard's
    /// delete).
    Edit {
        edit: TextEdit,
    },
    /// The input method's composition starts again empty, its caret hidden: the host sends
    /// this, then each [`InputEvent::ComposeChar`], then any [`InputEvent::ComposeCaret`],
    /// whenever the composition changes (so the event stays `Copy`).
    ComposeClear,
    /// The next character of the composition.
    ComposeChar {
        ch: char,
    },
    /// The composition's caret or selection, in characters from its start.
    ComposeCaret {
        start: u32,
        end: u32,
    },
}

/// Where a text field being edited is, in logical pixels: what a game tells the host while it
/// wants text, so the input method's candidate box can sit beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// An editing key for a text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TextEdit {
    /// Deletes the character before the caret.
    Backspace,
    /// Deletes the character after the caret.
    Delete,
    Left,
    Right,
    Home,
    End,
}

/// A step's text input, in order ([`InputFrame::text`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInput {
    Char(char),
    Edit(TextEdit),
}

/// What the input method is composing (not yet typed), for the text field to show: empty when
/// nothing is. `caret` is in characters from its start, `start <= end <= length`; `None` hides
/// it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Composition {
    pub text: String,
    pub caret: Option<(usize, usize)>,
}

/// A button action during one step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonState {
    /// Held at the end of the step.
    pub held: bool,
    /// New presses of bound sources since the previous step.
    pub presses: u32,
    /// Releases of bound sources since the previous step.
    pub releases: u32,
}

/// The kind of device an input came from: what the player used last, for button prompts
/// (track G, M1 input, Nov 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Device {
    Keyboard,
    Mouse,
    Pen,
    Touch,
    Gamepad,
}

impl Device {
    fn of(kind: PointerKind) -> Device {
        match kind {
            PointerKind::Mouse => Device::Mouse,
            PointerKind::Pen => Device::Pen,
            PointerKind::Touch => Device::Touch,
        }
    }
}

/// A pointer button pressed (`down`) or released during a step, where it happened. A step's
/// presses are listed in order, so a tap shorter than one step still shows (track G, M1
/// input, Nov 9). A pointer gone without lifting (a cancelled touch) lists no release.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerPress {
    pub id: u64,
    pub kind: PointerKind,
    pub button: MouseButton,
    pub x: f64,
    pub y: f64,
    pub down: bool,
}

/// A tap reported by a virtual source during a step ([`InputEvent::VirtualTap`]): which source,
/// and where in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tap {
    pub id: u32,
    pub x: f64,
    pub y: f64,
}

/// A pointer the host knows about. `buttons` has bit `MouseButton as u8` set per held button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub id: u64,
    pub kind: PointerKind,
    pub x: f64,
    pub y: f64,
    pub buttons: u8,
}

/// Everything the simulation sees of input for one step.
#[derive(Clone, Debug, PartialEq)]
pub struct InputFrame<A> {
    buttons: Vec<(A, ButtonState)>,
    axes: Vec<(A, f64)>,
    sticks: Vec<(A, (f64, f64))>,
    pointers: Vec<Pointer>,
    wheel: (f64, f64),
    pointer_presses: Vec<PointerPress>,
    last_device: Option<Device>,
    deltas: Vec<(A, (f64, f64))>,
    taps: Vec<Tap>,
    text: Vec<TextInput>,
    composition: Composition,
}

fn lookup<A: Ord, V: Copy>(list: &[(A, V)], action: A) -> Option<V> {
    list.binary_search_by(|(a, _)| a.cmp(&action))
        .ok()
        .map(|i| list[i].1)
}

impl<A: Copy + Ord> InputFrame<A> {
    /// A button action's state; idle if the action has no button binding.
    pub fn button(&self, action: A) -> ButtonState {
        lookup(&self.buttons, action).unwrap_or_default()
    }

    pub fn held(&self, action: A) -> bool {
        self.button(action).held
    }

    pub fn presses(&self, action: A) -> u32 {
        self.button(action).presses
    }

    pub fn releases(&self, action: A) -> u32 {
        self.button(action).releases
    }

    /// An axis action in [-1, 1]; 0 if unbound.
    pub fn axis(&self, action: A) -> f64 {
        lookup(&self.axes, action).unwrap_or(0.0)
    }

    /// A stick action, with length at most 1; (0, 0) if unbound.
    pub fn stick(&self, action: A) -> (f64, f64) {
        lookup(&self.sticks, action).unwrap_or((0.0, 0.0))
    }

    /// A delta action: the relative motion of its sources during the step, added together, in
    /// logical pixels; (0, 0) if unbound.
    pub fn delta(&self, action: A) -> (f64, f64) {
        lookup(&self.deltas, action).unwrap_or((0.0, 0.0))
    }

    /// Taps reported by virtual sources during the step, in order.
    pub fn taps(&self) -> &[Tap] {
        &self.taps
    }

    /// Every known pointer, by id.
    pub fn pointers(&self) -> &[Pointer] {
        &self.pointers
    }

    pub fn pointer(&self, id: u64) -> Option<&Pointer> {
        self.pointers
            .binary_search_by(|p| p.id.cmp(&id))
            .ok()
            .map(|i| &self.pointers[i])
    }

    /// Wheel movement since the previous step.
    pub fn wheel(&self) -> (f64, f64) {
        self.wheel
    }

    /// Pointer buttons pressed and released during the step, in order.
    pub fn pointer_presses(&self) -> &[PointerPress] {
        &self.pointer_presses
    }

    /// The device the player used last, in this step or before: a key or pad button pressed,
    /// a pointer moved or pressed, the wheel turned, or a pad stick pushed past
    /// [`DEFAULT_DEAD_ZONE`]. Releases don't count. `None` until something is used.
    pub fn last_device(&self) -> Option<Device> {
        self.last_device
    }

    /// Characters typed and editing keys during the step, in order, for a text field.
    pub fn text(&self) -> &[TextInput] {
        &self.text
    }

    /// What the input method is composing at the end of the step (empty when nothing is).
    pub fn composition(&self) -> &Composition {
        &self.composition
    }
}

impl StateHash for TextInput {
    fn hash_state(&self, hasher: &mut StateHasher) {
        match *self {
            TextInput::Char(ch) => {
                0u8.hash_state(hasher);
                (ch as u32).hash_state(hasher);
            }
            TextInput::Edit(edit) => {
                1u8.hash_state(hasher);
                (edit as u8).hash_state(hasher);
            }
        }
    }
}

impl StateHash for ButtonState {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.held.hash_state(hasher);
        self.presses.hash_state(hasher);
        self.releases.hash_state(hasher);
    }
}

impl StateHash for PointerPress {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.id.hash_state(hasher);
        (self.kind as u8).hash_state(hasher);
        (self.button as u8).hash_state(hasher);
        self.x.hash_state(hasher);
        self.y.hash_state(hasher);
        self.down.hash_state(hasher);
    }
}

impl StateHash for Tap {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.id.hash_state(hasher);
        self.x.hash_state(hasher);
        self.y.hash_state(hasher);
    }
}

impl StateHash for Pointer {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.id.hash_state(hasher);
        (self.kind as u8).hash_state(hasher);
        self.x.hash_state(hasher);
        self.y.hash_state(hasher);
        self.buttons.hash_state(hasher);
    }
}

impl<A: StateHash> StateHash for InputFrame<A> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.buttons.hash_state(hasher);
        self.axes.hash_state(hasher);
        self.sticks.hash_state(hasher);
        self.pointers.hash_state(hasher);
        self.wheel.hash_state(hasher);
        self.pointer_presses.hash_state(hasher);
        let device: u8 = match self.last_device {
            None => 0,
            Some(d) => d as u8 + 1,
        };
        device.hash_state(hasher);
        self.deltas.hash_state(hasher);
        self.taps.hash_state(hasher);
        // Text input is hashed only when there is some, so a frame without any hashes as it did
        // before text input existed and every earlier golden holds.
        if !self.text.is_empty() || self.composition != Composition::default() {
            self.text.hash_state(hasher);
            let chars: Vec<u32> = self.composition.text.chars().map(|c| c as u32).collect();
            chars.hash_state(hasher);
            match self.composition.caret {
                None => 0u8.hash_state(hasher),
                Some((start, end)) => {
                    1u8.hash_state(hasher);
                    (start as u64, end as u64).hash_state(hasher);
                }
            }
        }
    }
}

/// Sutphin's scaled dead zone in one dimension: 0 within `dead_zone` of the centre, then
/// rescaled so the output still runs smoothly to ±1, clamped there.
pub fn dead_zone_1d(value: f64, dead_zone: f64) -> f64 {
    let magnitude = value.abs();
    if magnitude <= dead_zone {
        return 0.0;
    }
    value.signum() * ((magnitude - dead_zone) / (1.0 - dead_zone)).min(1.0)
}

/// Sutphin's scaled radial dead zone: 0 inside a circle of radius `dead_zone`, then the
/// direction kept and the magnitude rescaled from `dead_zone..1` to `0..1`, clamped to 1.
pub fn dead_zone_2d(x: f64, y: f64, dead_zone: f64) -> (f64, f64) {
    let magnitude = sqrt(x * x + y * y);
    if magnitude <= dead_zone {
        return (0.0, 0.0);
    }
    let scaled = ((magnitude - dead_zone) / (1.0 - dead_zone)).min(1.0);
    let factor = scaled / magnitude;
    (x * factor, y * factor)
}

/// A held digital input, as the map tracks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Key(Key),
    Pointer {
        id: u64,
        kind: PointerKind,
        button: MouseButton,
    },
    Pad(u32, PadButton),
    Virtual(u32),
}

impl Button {
    fn matches(self, source: Source) -> bool {
        match (self, source) {
            (Button::Key(k), Source::Key(s)) => k == s,
            (Button::Mouse(b), Source::Pointer { kind, button, .. }) => {
                b == button && kind != PointerKind::Touch
            }
            (Button::Touch, Source::Pointer { kind, .. }) => kind == PointerKind::Touch,
            (Button::Pad(slot, b), Source::Pad(pad, button)) => slot.accepts(pad) && b == button,
            (Button::Virtual(id), Source::Virtual(s)) => id == s,
            _ => false,
        }
    }
}

fn check_dead_zone(dead_zone: f64) {
    assert!(
        (0.0..1.0).contains(&dead_zone),
        "dead_zone must be in [0, 1), got {dead_zone}"
    );
}

/// Bindings plus the live state of every input; produces one [`InputFrame`] per step.
#[derive(Clone, Debug)]
pub struct ActionMap<A> {
    buttons: Vec<(A, Button)>,
    axes: Vec<(A, AxisSource)>,
    sticks: Vec<(A, StickSource)>,
    held: BTreeSet<Source>,
    pad_axes: BTreeMap<(u32, PadAxis), f64>,
    pointers: BTreeMap<u64, Pointer>,
    wheel: (f64, f64),
    counts: BTreeMap<A, (u32, u32)>,
    pointer_presses: Vec<PointerPress>,
    last_device: Option<Device>,
    deltas: Vec<(A, DeltaSource)>,
    /// Virtual sticks away from rest, already clamped to length 1.
    virtual_sticks: BTreeMap<u32, (f64, f64)>,
    /// Motion since the last step, per delta source.
    motion: BTreeMap<DeltaSource, (f64, f64)>,
    taps: Vec<Tap>,
    /// Text typed and edits since the last step, in order.
    text: Vec<TextInput>,
    composition: Composition,
}

impl<A: Copy + Ord> Default for ActionMap<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: Copy + Ord> ActionMap<A> {
    pub fn new() -> Self {
        ActionMap {
            buttons: Vec::new(),
            axes: Vec::new(),
            sticks: Vec::new(),
            held: BTreeSet::new(),
            pad_axes: BTreeMap::new(),
            pointers: BTreeMap::new(),
            wheel: (0.0, 0.0),
            counts: BTreeMap::new(),
            pointer_presses: Vec::new(),
            last_device: None,
            deltas: Vec::new(),
            virtual_sticks: BTreeMap::new(),
            motion: BTreeMap::new(),
            taps: Vec::new(),
            text: Vec::new(),
            composition: Composition::default(),
        }
    }

    /// Adds `source` to the button action `action`.
    pub fn bind_button(&mut self, action: A, source: Button) {
        self.buttons.push((action, source));
    }

    /// The buttons bound to `action`, in the order they were bound (for button prompts; track L
    /// step 2, `DECISIONS.md`, 2026-11-19, "Track L step 2, glyphs").
    pub fn buttons_of(&self, action: A) -> Vec<Button> {
        self.buttons
            .iter()
            .filter(|(a, _)| *a == action)
            .map(|(_, b)| *b)
            .collect()
    }

    /// Adds `source` to the axis action `action`.
    pub fn bind_axis(&mut self, action: A, source: AxisSource) {
        if let AxisSource::Pad { dead_zone, .. } = source {
            check_dead_zone(dead_zone);
        }
        self.axes.push((action, source));
    }

    /// Adds `source` to the stick action `action`.
    pub fn bind_stick(&mut self, action: A, source: StickSource) {
        if let StickSource::Pad { dead_zone, .. } = source {
            check_dead_zone(dead_zone);
        }
        self.sticks.push((action, source));
    }

    /// Adds `source` to the delta action `action`. An action's sources add together; the same
    /// source bound twice counts once.
    pub fn bind_delta(&mut self, action: A, source: DeltaSource) {
        if !self.deltas.contains(&(action, source)) {
            self.deltas.push((action, source));
        }
    }

    /// Adds motion to a delta source's total for the step; motion that isn't finite is dropped.
    fn add_motion(&mut self, source: DeltaSource, dx: f64, dy: f64) {
        if dx.is_finite() && dy.is_finite() {
            let total = self.motion.entry(source).or_insert((0.0, 0.0));
            total.0 += dx;
            total.1 += dy;
        }
    }

    /// Applies one host event.
    pub fn handle(&mut self, event: InputEvent) {
        self.note_device(event);
        match event {
            InputEvent::KeyDown { key, repeat } => {
                if !repeat {
                    self.press(Source::Key(key));
                }
            }
            InputEvent::KeyUp { key } => self.release(Source::Key(key)),
            InputEvent::PointerMoved { id, kind, x, y } => {
                self.place_pointer(id, kind, x, y);
            }
            InputEvent::PointerDown {
                id,
                kind,
                button,
                x,
                y,
            } => {
                self.place_pointer(id, kind, x, y).buttons |= 1 << (button as u8);
                self.pointer_presses.push(PointerPress {
                    id,
                    kind,
                    button,
                    x,
                    y,
                    down: true,
                });
                self.press(Source::Pointer { id, kind, button });
            }
            InputEvent::PointerUp {
                id,
                kind,
                button,
                x,
                y,
            } => {
                self.place_pointer(id, kind, x, y).buttons &= !(1 << (button as u8));
                self.pointer_presses.push(PointerPress {
                    id,
                    kind,
                    button,
                    x,
                    y,
                    down: false,
                });
                self.release(Source::Pointer { id, kind, button });
                if kind == PointerKind::Touch {
                    self.pointers.remove(&id);
                }
            }
            InputEvent::PointerGone { id } => {
                let gone: Vec<Source> = self
                    .held
                    .iter()
                    .copied()
                    .filter(|s| matches!(s, Source::Pointer { id: p, .. } if *p == id))
                    .collect();
                for source in gone {
                    self.release(source);
                }
                self.pointers.remove(&id);
            }
            InputEvent::Wheel { dx, dy } => {
                self.wheel.0 += dx;
                self.wheel.1 += dy;
            }
            InputEvent::PadButtonDown { pad, button } => self.press(Source::Pad(pad, button)),
            InputEvent::PadButtonUp { pad, button } => self.release(Source::Pad(pad, button)),
            InputEvent::PadAxisMoved { pad, axis, value } => {
                self.pad_axes.insert((pad, axis), value);
            }
            InputEvent::PadDisconnected { pad } => {
                let gone: Vec<Source> = self
                    .held
                    .iter()
                    .copied()
                    .filter(|s| matches!(s, Source::Pad(p, _) if *p == pad))
                    .collect();
                for source in gone {
                    self.release(source);
                }
                self.pad_axes.retain(|&(p, _), _| p != pad);
            }
            InputEvent::FocusLost => {
                let all: Vec<Source> = self.held.iter().copied().collect();
                for source in all {
                    self.release(source);
                }
                self.pointers.retain(|_, p| p.kind != PointerKind::Touch);
                for pointer in self.pointers.values_mut() {
                    pointer.buttons = 0;
                }
                self.pad_axes.clear();
                self.virtual_sticks.clear();
                // Motion from before the blur isn't played when the game returns.
                self.motion.clear();
                // The input method lets go of its composition; text already typed stays.
                self.composition = Composition::default();
            }
            InputEvent::VirtualDown { id } => self.press(Source::Virtual(id)),
            InputEvent::VirtualUp { id } => self.release(Source::Virtual(id)),
            InputEvent::VirtualStick { id, x, y } => {
                let (x, y) = unit_clamped(x, y);
                if x == 0.0 && y == 0.0 {
                    self.virtual_sticks.remove(&id);
                } else {
                    self.virtual_sticks.insert(id, (x, y));
                }
            }
            InputEvent::VirtualDelta { id, dx, dy } => {
                self.add_motion(DeltaSource::Virtual(id), dx, dy);
            }
            InputEvent::VirtualTap { id, x, y } => self.taps.push(Tap { id, x, y }),
            InputEvent::MouseMotion { dx, dy } => {
                self.add_motion(DeltaSource::MouseMotion, dx, dy);
            }
            InputEvent::DeviceUsed { .. } => {}
            InputEvent::Text { ch } => {
                if !ch.is_control() {
                    // Committed text replaces whatever was being composed.
                    self.composition = Composition::default();
                    self.text.push(TextInput::Char(ch));
                }
            }
            InputEvent::Edit { edit } => self.text.push(TextInput::Edit(edit)),
            InputEvent::ComposeClear => self.composition = Composition::default(),
            InputEvent::ComposeChar { ch } => {
                if !ch.is_control() {
                    self.composition.text.push(ch);
                }
            }
            InputEvent::ComposeCaret { start, end } => {
                let length = self.composition.text.chars().count();
                let (start, end) = (start.min(end) as usize, start.max(end) as usize);
                self.composition.caret = Some((start.min(length), end.min(length)));
            }
        }
    }

    /// The input for one simulation step. Press and release counts and the wheel restart.
    pub fn take_step(&mut self) -> InputFrame<A> {
        let mut buttons: Vec<(A, ButtonState)> = Vec::new();
        for action in unique(&self.buttons) {
            let (presses, releases) = self.counts.get(&action).copied().unwrap_or((0, 0));
            let held = self
                .buttons
                .iter()
                .any(|&(a, b)| a == action && self.is_held(b));
            buttons.push((
                action,
                ButtonState {
                    held,
                    presses,
                    releases,
                },
            ));
        }

        let mut axes = Vec::new();
        for action in unique(&self.axes) {
            let mut best = 0.0_f64;
            for &(a, source) in &self.axes {
                if a == action {
                    let value = self.axis_value(source);
                    if value.abs() > best.abs() {
                        best = value;
                    }
                }
            }
            axes.push((action, best.clamp(-1.0, 1.0)));
        }

        let mut sticks = Vec::new();
        for action in unique(&self.sticks) {
            let mut best = (0.0_f64, 0.0_f64);
            for &(a, source) in &self.sticks {
                if a == action {
                    let v = self.stick_value(source);
                    if v.0 * v.0 + v.1 * v.1 > best.0 * best.0 + best.1 * best.1 {
                        best = v;
                    }
                }
            }
            sticks.push((action, best));
        }

        let mut deltas = Vec::new();
        for action in unique(&self.deltas) {
            let mut total = (0.0_f64, 0.0_f64);
            for &(a, source) in &self.deltas {
                if a == action
                    && let Some(&(dx, dy)) = self.motion.get(&source)
                {
                    total.0 += dx;
                    total.1 += dy;
                }
            }
            deltas.push((action, total));
        }

        let frame = InputFrame {
            buttons,
            axes,
            sticks,
            pointers: self.pointers.values().copied().collect(),
            wheel: self.wheel,
            pointer_presses: std::mem::take(&mut self.pointer_presses),
            last_device: self.last_device,
            deltas,
            taps: std::mem::take(&mut self.taps),
            text: std::mem::take(&mut self.text),
            composition: self.composition.clone(),
        };
        self.counts.clear();
        self.wheel = (0.0, 0.0);
        self.motion.clear();
        frame
    }

    /// Notes the device of an event that uses one (not releases).
    fn note_device(&mut self, event: InputEvent) {
        if let Some(device) = device_of(event) {
            self.last_device = Some(device);
        }
    }

    fn place_pointer(&mut self, id: u64, kind: PointerKind, x: f64, y: f64) -> &mut Pointer {
        let pointer = self.pointers.entry(id).or_insert(Pointer {
            id,
            kind,
            x,
            y,
            buttons: 0,
        });
        pointer.kind = kind;
        pointer.x = x;
        pointer.y = y;
        pointer
    }

    /// Actions with a button binding matching `source`, each once.
    fn actions_for(&self, source: Source) -> BTreeSet<A> {
        self.buttons
            .iter()
            .filter(|(_, b)| b.matches(source))
            .map(|&(a, _)| a)
            .collect()
    }

    fn press(&mut self, source: Source) {
        if self.held.insert(source) {
            for action in self.actions_for(source) {
                self.counts.entry(action).or_default().0 += 1;
            }
        }
    }

    fn release(&mut self, source: Source) {
        if self.held.remove(&source) {
            for action in self.actions_for(source) {
                self.counts.entry(action).or_default().1 += 1;
            }
        }
    }

    fn is_held(&self, button: Button) -> bool {
        self.held.iter().any(|&s| button.matches(s))
    }

    fn axis_value(&self, source: AxisSource) -> f64 {
        match source {
            AxisSource::Keys { negative, positive } => {
                let level = |b| if self.is_held(b) { 1.0 } else { 0.0 };
                level(positive) - level(negative)
            }
            AxisSource::Pad {
                slot,
                axis,
                dead_zone,
            } => {
                let mut best = 0.0_f64;
                for (&(pad, a), &raw) in &self.pad_axes {
                    if a == axis && slot.accepts(pad) {
                        let value = dead_zone_1d(raw, dead_zone);
                        if value.abs() > best.abs() {
                            best = value;
                        }
                    }
                }
                best
            }
        }
    }

    fn stick_value(&self, source: StickSource) -> (f64, f64) {
        match source {
            StickSource::Keys {
                left,
                right,
                up,
                down,
            } => {
                let level = |b| if self.is_held(b) { 1.0 } else { 0.0 };
                let x = level(right) - level(left);
                let y = level(down) - level(up);
                if x != 0.0 && y != 0.0 {
                    let length = sqrt(x * x + y * y);
                    (x / length, y / length)
                } else {
                    (x, y)
                }
            }
            StickSource::Pad {
                slot,
                stick,
                dead_zone,
            } => {
                let (ax, ay) = stick.axes();
                let pads: BTreeSet<u32> = self
                    .pad_axes
                    .keys()
                    .map(|&(pad, _)| pad)
                    .filter(|&pad| slot.accepts(pad))
                    .collect();
                let mut best = (0.0_f64, 0.0_f64);
                for pad in pads {
                    let raw = |axis| self.pad_axes.get(&(pad, axis)).copied().unwrap_or(0.0);
                    let v = dead_zone_2d(raw(ax), raw(ay), dead_zone);
                    if v.0 * v.0 + v.1 * v.1 > best.0 * best.0 + best.1 * best.1 {
                        best = v;
                    }
                }
                best
            }
            StickSource::Virtual(id) => self.virtual_sticks.get(&id).copied().unwrap_or((0.0, 0.0)),
        }
    }
}

/// The device an event shows the player using, if it shows one: a key or pad button pressed, a
/// pointer moved or pressed, the wheel turned, the locked mouse moved, a pad stick pushed past
/// [`DEFAULT_DEAD_ZONE`], or an [`InputEvent::DeviceUsed`]. Releases don't count, and virtual
/// sources name no device themselves.
pub(crate) fn device_of(event: InputEvent) -> Option<Device> {
    match event {
        InputEvent::KeyDown { .. } => Some(Device::Keyboard),
        InputEvent::PointerMoved { kind, .. } | InputEvent::PointerDown { kind, .. } => {
            Some(Device::of(kind))
        }
        InputEvent::Wheel { .. } | InputEvent::MouseMotion { .. } => Some(Device::Mouse),
        InputEvent::PadButtonDown { .. } => Some(Device::Gamepad),
        InputEvent::PadAxisMoved { value, .. } if value.abs() > DEFAULT_DEAD_ZONE => {
            Some(Device::Gamepad)
        }
        InputEvent::DeviceUsed { device } => Some(device),
        _ => None,
    }
}

/// A stick value with length at most 1 (longer is scaled down, keeping its direction); (0, 0)
/// if either part isn't finite.
fn unit_clamped(x: f64, y: f64) -> (f64, f64) {
    if !x.is_finite() || !y.is_finite() {
        return (0.0, 0.0);
    }
    let length = sqrt(x * x + y * y);
    if length > 1.0 {
        (x / length, y / length)
    } else {
        (x, y)
    }
}

/// The distinct actions in a binding list, in order.
fn unique<A: Copy + Ord, S>(bindings: &[(A, S)]) -> Vec<A> {
    bindings
        .iter()
        .map(|&(a, _)| a)
        .collect::<BTreeSet<A>>()
        .into_iter()
        .collect()
}
