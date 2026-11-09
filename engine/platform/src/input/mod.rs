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

mod keys;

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
/// any finger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Key(Key),
    Mouse(MouseButton),
    Touch,
    Pad(PadSlot, PadButton),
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
        }
    }

    /// Adds `source` to the button action `action`.
    pub fn bind_button(&mut self, action: A, source: Button) {
        self.buttons.push((action, source));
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

        let frame = InputFrame {
            buttons,
            axes,
            sticks,
            pointers: self.pointers.values().copied().collect(),
            wheel: self.wheel,
            pointer_presses: std::mem::take(&mut self.pointer_presses),
            last_device: self.last_device,
        };
        self.counts.clear();
        self.wheel = (0.0, 0.0);
        frame
    }

    /// Notes the device of an event that uses one (not releases).
    fn note_device(&mut self, event: InputEvent) {
        let device = match event {
            InputEvent::KeyDown { .. } => Device::Keyboard,
            InputEvent::PointerMoved { kind, .. } | InputEvent::PointerDown { kind, .. } => {
                Device::of(kind)
            }
            InputEvent::Wheel { .. } => Device::Mouse,
            InputEvent::PadButtonDown { .. } => Device::Gamepad,
            InputEvent::PadAxisMoved { value, .. } if value.abs() > DEFAULT_DEAD_ZONE => {
                Device::Gamepad
            }
            _ => return,
        };
        self.last_device = Some(device);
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
        }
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
