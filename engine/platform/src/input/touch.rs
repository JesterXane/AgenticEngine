//! On-screen touch controls (track G, M2): a filter between the window host's events and the
//! [`ActionMap`]. It claims the fingers that land on its controls and turns them into virtual
//! sources (a button down or up, a stick value, a look drag's motion, a tap), so a game binds
//! an action to a key, a pad button and an on-screen button alike, and the step's
//! [`InputFrame`](super::InputFrame) carries the result (`DECISIONS.md`, "Track G wave 2: M2,
//! M5, M6 rest, M7, M9 and M13"; design `docs/design/g-controls-fpview.md`, M2-Q1 to Q6).
//! Drawing them is `engine-ui`'s.
//!
//! - **Who gets a finger:** the UI first (a finger landing in a reserved area,
//!   [`TouchControls::set_reserved`], is left alone), then the layout's buttons, then its
//!   sticks, then its look zones, each in layout order; anything else is the world's and
//!   passes through. A finger stays with whatever it landed on until it lifts.
//! - **A claimed finger never reaches the map:** it is no pointer in the frame and never
//!   matches `Button::Touch`. The map hears [`InputEvent::DeviceUsed`] instead, so the last
//!   device is still touch. If the map saw the finger arrive before it landed (the host
//!   reports a touch entering as a move), it is told the pointer is gone at the claim.
//! - **Buttons** press when the finger lands and release when it lifts, wherever it has slid
//!   to. A [`Hold::Toggle`] button turns on with one touch and off with the next. A button
//!   with `slide_on` is also pressed by a button's or the world's finger for as long as it is
//!   over it.
//! - **Sticks** are fixed (a touch inside the radius drives it from the base's centre),
//!   floating (the base appears where the thumb lands in the stick's zone) or following (as
//!   floating, and the base is dragged along past the radius). The offset over the radius
//!   goes through [`dead_zone_2d`].
//! - **Look zones** report each move's motion as a delta. A touch that lifts within the tap
//!   time without straying past the tap slop is also a tap, where it landed.
//! - **Mice and pens** pass through: these controls are for fingers.
//!
//! - **Hiding** (design M2-Q8): the controls are hidden while the last device used is a
//!   gamepad, the keyboard or a mouse, and return with the next touch, which acts as well:
//!   hidden controls still claim fingers. A stick at rest and buttons left idle are drawn
//!   fainter ([`Fade`]). The game turns the whole set off and on by its own state
//!   ([`TouchControls::set_enabled`]); off, nothing is claimed.
//!
//! Lengths in a layout are in points; [`TouchControls::set_point`] says how many logical
//! pixels a point is, and [`TouchControls::set_scale`] is the player's UI scale.

use super::{
    ActionMap, DEFAULT_DEAD_ZONE, Device, InputEvent, PointerKind, check_dead_zone, dead_zone_2d,
    device_of,
};
use crate::viewport::Viewport;
use engine_core::math::sqrt;
use engine_core::state_hash::{StateHash, StateHasher};
use std::collections::{BTreeMap, BTreeSet};

/// A rectangle in logical pixels, top-left origin, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    /// Whether `(x, y)` is inside: left and top edges in, right and bottom out.
    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

/// A part of the whole view, as fractions of its width and height (0 to 1): where a floating
/// stick or a look zone takes fingers. Zones cover the view, not just its safe rectangle, so a
/// thumb beside a notch still counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Span {
    /// The whole view.
    pub const FULL: Span = Span::new(0.0, 0.0, 1.0, 1.0);

    pub const fn new(left: f64, top: f64, right: f64, bottom: f64) -> Span {
        Span {
            left,
            top,
            right,
            bottom,
        }
    }

    /// This span swapped left for right.
    pub fn mirrored(&self) -> Span {
        Span::new(1.0 - self.right, self.top, 1.0 - self.left, self.bottom)
    }

    /// This part of `view`.
    pub fn of(&self, view: Area) -> Area {
        Area::new(
            view.x + self.left * view.width,
            view.y + self.top * view.height,
            (self.right - self.left) * view.width,
            (self.bottom - self.top) * view.height,
        )
    }
}

/// Where a control sits on the view's safe rectangle, as M1's `Place::At` does for widgets:
/// the control's own `anchor` point (0 to 1 each way) sits at the same point of the safe
/// rectangle, moved by `offset` points. `((1.0, 1.0), (-20.0, -20.0))` is 20 points in from
/// the bottom-right corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub anchor: (f64, f64),
    pub offset: (f64, f64),
}

impl Place {
    pub const fn new(anchor: (f64, f64), offset: (f64, f64)) -> Place {
        Place { anchor, offset }
    }

    /// Where a box of `size` logical pixels sits on `safe`, at `unit` logical pixels a point.
    fn area(&self, safe: Area, size: (f64, f64), unit: f64) -> Area {
        let x = safe.x + self.anchor.0 * safe.width + self.offset.0 * unit;
        let y = safe.y + self.anchor.1 * safe.height + self.offset.1 * unit;
        Area::new(
            x - self.anchor.0 * size.0,
            y - self.anchor.1 * size.1,
            size.0,
            size.1,
        )
    }
}

/// How a stick's base behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickMode {
    /// The base stays at its place; a touch inside its radius drives it.
    Fixed,
    /// The base appears where the thumb lands in the stick's zone and stays until it lifts.
    Floating,
    /// As `Floating`, and the base is dragged along once the thumb goes past the radius.
    Following,
}

/// A virtual stick, feeding `StickSource::Virtual(id)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickSpec {
    pub id: u32,
    pub mode: StickMode,
    /// Where the base rests: its circle's box is placed like a button's. A fixed stick is
    /// touched here; a floating or following one is only drawn here while at rest.
    pub place: Place,
    /// Where a thumb landing starts a floating or following stick.
    pub zone: Span,
    /// The knob's travel in points: full deflection at this distance from the base.
    pub radius: f64,
    /// The dead zone, as a part of the radius in [0, 1).
    pub dead_zone: f64,
    /// Used all the time (the default): its diameter must be at least
    /// [`MIN_FREQUENT_POINTS`].
    pub frequent: bool,
}

impl StickSpec {
    /// A floating stick with the default dead zone ([`DEFAULT_DEAD_ZONE`]).
    pub fn floating(id: u32, zone: Span, place: Place, radius: f64) -> StickSpec {
        StickSpec {
            id,
            mode: StickMode::Floating,
            place,
            zone,
            radius,
            dead_zone: DEFAULT_DEAD_ZONE,
            frequent: true,
        }
    }

    /// A following stick with the default dead zone.
    pub fn following(id: u32, zone: Span, place: Place, radius: f64) -> StickSpec {
        StickSpec {
            mode: StickMode::Following,
            ..StickSpec::floating(id, zone, place, radius)
        }
    }

    /// A fixed stick with the default dead zone.
    pub fn fixed(id: u32, place: Place, radius: f64) -> StickSpec {
        StickSpec {
            mode: StickMode::Fixed,
            ..StickSpec::floating(id, Span::FULL, place, radius)
        }
    }

    pub fn dead_zone(mut self, dead_zone: f64) -> StickSpec {
        self.dead_zone = dead_zone;
        self
    }

    /// Not a frequent control: its floor is the lower [`MIN_OCCASIONAL_POINTS`].
    pub fn occasional(mut self) -> StickSpec {
        self.frequent = false;
        self
    }
}

/// The smallest a frequent control may be, in points each way: Apple's Human Interface
/// Guidelines give frequent game controls "a minimum size of 44x44 pt" (design
/// `docs/design/g-controls-fpview.md`, M2.2, source S1).
pub const MIN_FREQUENT_POINTS: f64 = 44.0;

/// The smallest an occasional control may be, in points each way: the same guideline gives
/// less important controls 28x28 pt (`DECISIONS.md`, 2026-11-11, "Track G, M2 on-screen
/// controls as built").
pub const MIN_OCCASIONAL_POINTS: f64 = 28.0;

/// The floor for a control, by whether it is frequent.
fn floor_points(frequent: bool) -> f64 {
    if frequent {
        MIN_FREQUENT_POINTS
    } else {
        MIN_OCCASIONAL_POINTS
    }
}

/// A control written smaller than its floor: its place in the layout, its virtual id, its
/// size in points (a stick's is its diameter), and the floor it is under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooSmall {
    pub index: usize,
    pub id: u32,
    pub size: (f64, f64),
    pub floor: f64,
}

/// How a button holds its action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Down while a finger is on it.
    Hold,
    /// One touch turns it on, the next turns it off.
    Toggle,
}

/// A virtual button, feeding `Button::Virtual(id)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonSpec {
    pub id: u32,
    pub place: Place,
    /// Its size in points: what is drawn and what a finger hits.
    pub size: (f64, f64),
    pub hold: Hold,
    /// Whether a finger that slides onto it presses it (off by default).
    pub slide_on: bool,
    /// Used all the time (the default): it must be at least [`MIN_FREQUENT_POINTS`] each way.
    pub frequent: bool,
}

impl ButtonSpec {
    /// A button held while touched, which fingers can't slide onto.
    pub fn new(id: u32, place: Place, size: (f64, f64)) -> ButtonSpec {
        ButtonSpec {
            id,
            place,
            size,
            hold: Hold::Hold,
            slide_on: false,
            frequent: true,
        }
    }

    /// Not a frequent control (a pause or map button, say): its floor is the lower
    /// [`MIN_OCCASIONAL_POINTS`].
    pub fn occasional(mut self) -> ButtonSpec {
        self.frequent = false;
        self
    }

    pub fn toggle(mut self) -> ButtonSpec {
        self.hold = Hold::Toggle;
        self
    }

    pub fn slide_on(mut self) -> ButtonSpec {
        self.slide_on = true;
        self
    }
}

/// A look zone, feeding `DeltaSource::Virtual(id)` and the frame's taps with the same id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookSpec {
    pub id: u32,
    pub zone: Span,
}

impl LookSpec {
    pub const fn new(id: u32, zone: Span) -> LookSpec {
        LookSpec { id, zone }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Stick(StickSpec),
    Button(ButtonSpec),
    Look(LookSpec),
}

/// One set of controls, as Rust values (`DECISIONS.md`: named layouts as Rust values). A game
/// adds several by name and switches between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TouchLayout {
    pub controls: Vec<Control>,
}

impl TouchLayout {
    pub fn new() -> TouchLayout {
        TouchLayout::default()
    }

    pub fn stick(mut self, stick: StickSpec) -> TouchLayout {
        self.controls.push(Control::Stick(stick));
        self
    }

    pub fn button(mut self, button: ButtonSpec) -> TouchLayout {
        self.controls.push(Control::Button(button));
        self
    }

    pub fn look(mut self, look: LookSpec) -> TouchLayout {
        self.controls.push(Control::Look(look));
        self
    }

    /// The frequent controls smaller than [`MIN_FREQUENT_POINTS`] either way, as written in
    /// the layout (before the player's UI scale). [`TouchControls::add_layout`] refuses a
    /// layout that has any.
    pub fn too_small(&self) -> Vec<TooSmall> {
        self.controls
            .iter()
            .enumerate()
            .filter_map(|(index, control)| {
                let (id, size, frequent) = match *control {
                    Control::Button(b) => (b.id, b.size, b.frequent),
                    Control::Stick(s) => (s.id, (2.0 * s.radius, 2.0 * s.radius), s.frequent),
                    Control::Look(_) => return None,
                };
                let floor = floor_points(frequent);
                (size.0 < floor || size.1 < floor).then_some(TooSmall {
                    index,
                    id,
                    size,
                    floor,
                })
            })
            .collect()
    }
}

/// The game's settings for its on-screen controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchConfig {
    /// The game's fixed step in seconds, which times taps.
    pub step_seconds: f64,
    /// The longest a touch in a look zone may last and still be a tap, rounded to whole steps.
    pub tap_seconds: f64,
    /// How far, in points, a touch may stray from where it landed and still be a tap.
    pub tap_slop: f64,
    /// How the controls fade.
    pub fade: Fade,
}

/// How the controls fade (design M2-Q8): a stick at rest and buttons left idle are drawn
/// fainter, and hiding and showing take a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    /// The opacity (0 to 1) of a stick nobody holds, and of buttons left idle.
    pub rest_opacity: f64,
    /// How long, with no finger on the screen, until buttons dim. Infinity never dims them.
    pub idle_seconds: f64,
    /// How long a fade from nothing to full takes; 0 switches at once. Rounded to whole steps.
    pub fade_seconds: f64,
}

impl Fade {
    /// The default resting opacity, a half.
    pub const REST_OPACITY: f64 = 0.5;
    /// The default idle time before buttons dim, 3 s.
    pub const IDLE_SECONDS: f64 = 3.0;
    /// The default fade time, 0.25 s.
    pub const FADE_SECONDS: f64 = 0.25;

    pub const DEFAULT: Fade = Fade {
        rest_opacity: Self::REST_OPACITY,
        idle_seconds: Self::IDLE_SECONDS,
        fade_seconds: Self::FADE_SECONDS,
    };
}

impl Default for Fade {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl TouchConfig {
    /// The default tap time, 0.3 s.
    pub const TAP_SECONDS: f64 = 0.3;
    /// The default tap slop, 10 points.
    pub const TAP_SLOP: f64 = 10.0;

    /// The defaults at a fixed step of `step_seconds`.
    pub const fn new(step_seconds: f64) -> TouchConfig {
        TouchConfig {
            step_seconds,
            tap_seconds: Self::TAP_SECONDS,
            tap_slop: Self::TAP_SLOP,
            fade: Fade::DEFAULT,
        }
    }
}

/// The kinds of control a player can move and resize.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ControlKind {
    Stick,
    Button,
}

/// One control's changes: a move in points (before any mirror) and a size factor.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ControlPref {
    offset: (f64, f64),
    scale: f64,
}

impl ControlPref {
    const DEFAULT: ControlPref = ControlPref {
        offset: (0.0, 0.0),
        scale: 1.0,
    };
}

/// The player's own changes to the on-screen controls (design M2-Q7): each control moved and
/// resized, the whole set's opacity, and a left-handed mirror. A control is known by its kind
/// and virtual id, so its changes follow it into every layout. The game stores
/// [`TouchPrefs::to_bytes`] with its settings, as it does `UiSettings`.
#[derive(Clone, Debug, PartialEq)]
pub struct TouchPrefs {
    mirror: bool,
    opacity: f64,
    controls: BTreeMap<(ControlKind, u32), ControlPref>,
}

impl Default for TouchPrefs {
    fn default() -> Self {
        TouchPrefs {
            mirror: false,
            opacity: 1.0,
            controls: BTreeMap::new(),
        }
    }
}

impl TouchPrefs {
    /// The range of a control's size factor.
    pub const SCALE: (f64, f64) = (0.5, 2.0);
    /// The range of the whole set's opacity: never invisible.
    pub const OPACITY: (f64, f64) = (0.25, 1.0);

    /// Whether left and right are swapped (for left-handed play).
    pub fn mirror(&self) -> bool {
        self.mirror
    }

    pub fn set_mirror(&mut self, mirror: bool) {
        self.mirror = mirror;
    }

    /// The whole set's opacity, which multiplies every control's own.
    pub fn opacity(&self) -> f64 {
        self.opacity
    }

    /// Sets the opacity, clamped to [`TouchPrefs::OPACITY`]; a value that isn't finite is 1.
    pub fn set_opacity(&mut self, opacity: f64) {
        self.opacity = if opacity.is_finite() {
            opacity.clamp(Self::OPACITY.0, Self::OPACITY.1)
        } else {
            1.0
        };
    }

    /// How far the player moved a control, in points, as the layout is written (a mirror
    /// swaps it with the rest).
    pub fn offset(&self, kind: ControlKind, id: u32) -> (f64, f64) {
        self.controls
            .get(&(kind, id))
            .map_or((0.0, 0.0), |c| c.offset)
    }

    /// The player's size factor for a control.
    pub fn scale(&self, kind: ControlKind, id: u32) -> f64 {
        self.controls.get(&(kind, id)).map_or(1.0, |c| c.scale)
    }

    /// Sets a control's move; one that isn't finite is no move.
    pub fn set_offset(&mut self, kind: ControlKind, id: u32, offset: (f64, f64)) {
        let offset = if offset.0.is_finite() && offset.1.is_finite() {
            offset
        } else {
            (0.0, 0.0)
        };
        self.change(kind, id, |c| c.offset = offset);
    }

    /// Sets a control's size factor, clamped to [`TouchPrefs::SCALE`]; one that isn't finite
    /// is 1.
    pub fn set_scale(&mut self, kind: ControlKind, id: u32, scale: f64) {
        let scale = if scale.is_finite() {
            scale.clamp(Self::SCALE.0, Self::SCALE.1)
        } else {
            1.0
        };
        self.change(kind, id, |c| c.scale = scale);
    }

    /// Changes one control's entry, dropping it when it is back to no change.
    fn change(&mut self, kind: ControlKind, id: u32, edit: impl FnOnce(&mut ControlPref)) {
        let mut pref = self
            .controls
            .get(&(kind, id))
            .copied()
            .unwrap_or(ControlPref::DEFAULT);
        edit(&mut pref);
        if pref == ControlPref::DEFAULT {
            self.controls.remove(&(kind, id));
        } else {
            self.controls.insert((kind, id), pref);
        }
    }

    /// The bytes a game saves under its settings key: a `touch-prefs 1 <mirror> <opacity>`
    /// line, then a `<stick|button> <id> <dx> <dy> <scale>` line per changed control.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut text = format!("touch-prefs 1 {} {}\n", self.mirror as u8, self.opacity);
        for (&(kind, id), pref) in &self.controls {
            let kind = match kind {
                ControlKind::Stick => "stick",
                ControlKind::Button => "button",
            };
            let (dx, dy) = pref.offset;
            text.push_str(&format!("{kind} {id} {dx} {dy} {}\n", pref.scale));
        }
        text.into_bytes()
    }

    /// Prefs saved by [`TouchPrefs::to_bytes`]; `None` for anything else, another version's
    /// included. Values out of range are clamped, as by the setters.
    pub fn from_bytes(bytes: &[u8]) -> Option<TouchPrefs> {
        let text = std::str::from_utf8(bytes).ok()?;
        let mut lines = text.lines();
        let mut prefs = TouchPrefs::default();
        let header: Vec<&str> = lines.next()?.split(' ').collect();
        let &["touch-prefs", "1", mirror, opacity] = header.as_slice() else {
            return None;
        };
        prefs.mirror = match mirror {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        let number = |field: &str| field.parse::<f64>().ok().filter(|v| v.is_finite());
        prefs.set_opacity(number(opacity)?);
        for line in lines {
            let fields: Vec<&str> = line.split(' ').collect();
            let &[kind, id, dx, dy, scale] = fields.as_slice() else {
                return None;
            };
            let kind = match kind {
                "stick" => ControlKind::Stick,
                "button" => ControlKind::Button,
                _ => return None,
            };
            let id: u32 = id.parse().ok()?;
            prefs.set_offset(kind, id, (number(dx)?, number(dy)?));
            prefs.set_scale(kind, id, number(scale)?);
        }
        Some(prefs)
    }
}

/// What a finger belongs to, by the control's virtual id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    /// Nothing claimed it: it passes through to the map.
    World,
    /// It landed in a reserved area: it passes through, for the UI.
    Ui,
    Button(u32),
    Stick(u32),
    Look(u32),
    /// What it held is gone (a layout switch, or focus was lost): it does nothing more until
    /// it lifts.
    Dropped,
}

/// What one control looks like now, in logical pixels, for whatever draws it (`engine-ui`).
/// Look zones aren't drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drawn {
    Button {
        id: u32,
        area: Area,
        /// A finger is on it, or it is a toggle that is on.
        pressed: bool,
        /// 0 (not drawn) to 1.
        opacity: f64,
    },
    Stick {
        id: u32,
        /// The base's centre: under the thumb while held, at its place while at rest.
        base: (f64, f64),
        /// The knob's centre, never further than `radius` from the base.
        knob: (f64, f64),
        radius: f64,
        held: bool,
        opacity: f64,
    },
}

/// What a finger belongs to, by the control's place in the current layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    World,
    Ui,
    Button(usize),
    Stick(usize),
    Look(usize),
    Dropped,
}

impl Owner {
    fn claimed(self) -> bool {
        !matches!(self, Owner::World | Owner::Ui)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Finger {
    owner: Owner,
    start: (f64, f64),
    last: (f64, f64),
    /// It has been further than the tap slop from where it landed.
    strayed: bool,
    /// Fixed steps since it landed.
    age: u32,
    /// The slide-on buttons it is pressing now, by place in the layout.
    over: Vec<usize>,
}

/// A stick being driven.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Thumb {
    base: (f64, f64),
    knob: (f64, f64),
    value: (f64, f64),
}

const TOUCH_USED: InputEvent = InputEvent::DeviceUsed {
    device: Device::Touch,
};

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (a.0 - b.0, a.1 - b.1);
    sqrt(dx * dx + dy * dy)
}

/// The on-screen controls' state. The host passes every input event through
/// [`TouchControls::handle`] (or [`TouchControls::feed`]) on its way to the map; the game calls
/// [`TouchControls::step`] once in each fixed step.
#[derive(Clone, Debug)]
pub struct TouchControls {
    config: TouchConfig,
    layouts: BTreeMap<String, TouchLayout>,
    current: Option<String>,
    /// The current layout's controls.
    active: Vec<Control>,
    view: Area,
    safe: Area,
    point: f64,
    scale: f64,
    reserved: Vec<Area>,
    fingers: BTreeMap<u64, Finger>,
    /// How many fingers hold each hold button, by virtual id.
    pressed: BTreeMap<u32, u32>,
    /// The toggle buttons that are on, by virtual id.
    toggled: BTreeSet<u32>,
    /// The sticks being driven, by place in the layout.
    sticks: BTreeMap<usize, Thumb>,
    /// Events made outside `handle` (a layout switch's releases), waiting to go out.
    pending: Vec<InputEvent>,
    /// The game's own switch ([`TouchControls::set_enabled`]).
    enabled: bool,
    /// The device the player used last, from every event passed through.
    device: Option<Device>,
    /// The whole set's opacity, 0 hidden to 1 shown, moving by the fade each step.
    visibility: f64,
    /// The buttons' opacity, between the resting opacity and 1.
    button_level: f64,
    /// Each stick's opacity, between the resting opacity and 1, by place in the layout.
    stick_levels: BTreeMap<usize, f64>,
    /// Fixed steps since a finger was last on the screen.
    idle: u32,
    /// The player's own layout changes.
    prefs: TouchPrefs,
    /// The edit screen is open ([`TouchControls::set_editing`]).
    editing: bool,
}

impl TouchControls {
    /// Controls with no layout over a 0x0 view: give them the view with
    /// [`TouchControls::set_view`], and a layout with [`TouchControls::add_layout`] and
    /// [`TouchControls::set_layout`]. Until then every event passes through.
    pub fn new(config: TouchConfig) -> TouchControls {
        assert!(
            config.step_seconds > 0.0 && config.step_seconds.is_finite(),
            "step_seconds must be above 0, got {}",
            config.step_seconds
        );
        assert!(
            config.tap_seconds >= 0.0 && config.tap_seconds.is_finite(),
            "tap_seconds must be 0 or more, got {}",
            config.tap_seconds
        );
        assert!(
            config.tap_slop >= 0.0 && config.tap_slop.is_finite(),
            "tap_slop must be 0 or more, got {}",
            config.tap_slop
        );
        let fade = config.fade;
        assert!(
            (0.0..=1.0).contains(&fade.rest_opacity),
            "rest_opacity must be in [0, 1], got {}",
            fade.rest_opacity
        );
        assert!(
            fade.idle_seconds >= 0.0,
            "idle_seconds must be 0 or more, got {}",
            fade.idle_seconds
        );
        assert!(
            fade.fade_seconds >= 0.0 && fade.fade_seconds.is_finite(),
            "fade_seconds must be 0 or more, got {}",
            fade.fade_seconds
        );
        TouchControls {
            config,
            layouts: BTreeMap::new(),
            current: None,
            active: Vec::new(),
            view: Area::default(),
            safe: Area::default(),
            point: 1.0,
            scale: 1.0,
            reserved: Vec::new(),
            fingers: BTreeMap::new(),
            pressed: BTreeMap::new(),
            toggled: BTreeSet::new(),
            sticks: BTreeMap::new(),
            pending: Vec::new(),
            enabled: true,
            device: None,
            visibility: 1.0,
            button_level: 1.0,
            stick_levels: BTreeMap::new(),
            idle: 0,
            prefs: TouchPrefs::default(),
            editing: false,
        }
    }

    /// The player's own changes to the controls.
    pub fn prefs(&self) -> &TouchPrefs {
        &self.prefs
    }

    /// Applies the player's changes (loaded from the game's settings, or edited). A frequent
    /// control is never drawn under [`MIN_FREQUENT_POINTS`], whatever size was saved.
    pub fn set_prefs(&mut self, prefs: TouchPrefs) {
        self.prefs = prefs;
    }

    /// Back to the game's own layout: no moves, sizes, mirror or opacity.
    pub fn reset_prefs(&mut self) {
        self.prefs = TouchPrefs::default();
    }

    /// Whether the edit screen has the controls ([`TouchControls::set_editing`]).
    pub fn editing(&self) -> bool {
        self.editing
    }

    /// For the edit screen: while editing, everything held is released, the controls claim
    /// nothing (fingers pass through, for the screen to drag controls with) and every control
    /// is drawn in full, whatever the last device or the fades.
    pub fn set_editing(&mut self, editing: bool) {
        if editing && !self.editing {
            self.release_all();
        }
        self.editing = editing;
    }

    /// The current layout's button or stick whose box holds `at`, by place in the layout:
    /// buttons before sticks, as fingers are claimed. Look zones aren't found.
    pub fn control_at(&self, at: (f64, f64)) -> Option<usize> {
        let button =
            |c: &Control| matches!(c, Control::Button(b) if self.button_area(b).contains(at));
        let stick = |c: &Control| matches!(c, Control::Stick(s) if self.stick_box(s).contains(at));
        self.active
            .iter()
            .position(button)
            .or_else(|| self.active.iter().position(stick))
    }

    /// The kind and virtual id of the layout's control `index`, if it is one the player can
    /// move and resize (a button or a stick): the key of its [`TouchPrefs`].
    pub fn control_id(&self, index: usize) -> Option<(ControlKind, u32)> {
        self.editable(index).map(|(kind, id, ..)| (kind, id))
    }

    /// The kind, id, size in points and frequency of the layout's control `index`, if it is
    /// one the player can move and resize.
    fn editable(&self, index: usize) -> Option<(ControlKind, u32, (f64, f64), bool)> {
        match *self.active.get(index)? {
            Control::Button(b) => Some((ControlKind::Button, b.id, b.size, b.frequent)),
            Control::Stick(s) => {
                let side = 2.0 * s.radius;
                Some((ControlKind::Stick, s.id, (side, side), s.frequent))
            }
            Control::Look(_) => None,
        }
    }

    /// Moves the layout's control `index` by `(dx, dy)` logical pixels on screen, as far as
    /// its box stays inside the view. The move is kept in the player's prefs, in points.
    pub fn move_control(&mut self, index: usize, dx: f64, dy: f64) {
        let (Some((kind, id, ..)), Some(area)) = (self.editable(index), self.area(index)) else {
            return;
        };
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let view = self.view;
        let within =
            |at: f64, size: f64, start: f64, length: f64| at.min(start + length - size).max(start);
        let x = within(area.x + dx, area.width, view.x, view.width);
        let y = within(area.y + dy, area.height, view.y, view.height);
        let unit = self.unit();
        let side = if self.prefs.mirror { -1.0 } else { 1.0 };
        let (was_x, was_y) = self.prefs.offset(kind, id);
        self.prefs.set_offset(
            kind,
            id,
            (
                was_x + side * (x - area.x) / unit,
                was_y + (y - area.y) / unit,
            ),
        );
    }

    /// Sets the size factor of the layout's control `index`, within [`TouchPrefs::SCALE`] and,
    /// for a frequent control, never under [`MIN_FREQUENT_POINTS`]. Its hit area follows.
    pub fn resize_control(&mut self, index: usize, scale: f64) {
        let Some((kind, id, size, frequent)) = self.editable(index) else {
            return;
        };
        self.prefs.set_scale(kind, id, scale);
        let held = self.player_scale(kind, id, size, frequent);
        self.prefs.set_scale(kind, id, held);
    }

    /// The player's size factor for a control, held up so a frequent control of `size` points
    /// is never under the floor.
    fn player_scale(&self, kind: ControlKind, id: u32, size: (f64, f64), frequent: bool) -> f64 {
        let scale = self.prefs.scale(kind, id);
        let least = size.0.min(size.1);
        if least > 0.0 {
            scale.max((floor_points(frequent) / least).min(1.0))
        } else {
            scale
        }
    }

    /// How many logical pixels one point of a control's written size is drawn at: the
    /// player's size factor times the UI scale, held up so the control is never under its
    /// floor in points (44 for a frequent control, 28 for an occasional one), whatever the UI
    /// scale. What the player chose isn't changed; a larger UI scale lets it show again.
    fn size_unit(&self, kind: ControlKind, id: u32, size: (f64, f64), frequent: bool) -> f64 {
        let wanted = self.prefs.scale(kind, id) * self.scale;
        let least = size.0.min(size.1);
        let held = if least > 0.0 {
            wanted.max((floor_points(frequent) / least).min(1.0))
        } else {
            wanted
        };
        self.point * held
    }

    /// A control's place with the player's move, mirrored if they asked.
    fn placed(&self, place: Place, kind: ControlKind, id: u32) -> Place {
        let (dx, dy) = self.prefs.offset(kind, id);
        let offset = (place.offset.0 + dx, place.offset.1 + dy);
        if self.prefs.mirror {
            Place::new(
                (1.0 - place.anchor.0, place.anchor.1),
                (-offset.0, offset.1),
            )
        } else {
            Place::new(place.anchor, offset)
        }
    }

    /// A zone on the view, mirrored if the player asked.
    fn zone(&self, span: Span) -> Area {
        if self.prefs.mirror {
            span.mirrored().of(self.view)
        } else {
            span.of(self.view)
        }
    }

    /// A stick's radius in logical pixels, at the player's size.
    fn stick_radius(&self, stick: &StickSpec) -> f64 {
        let side = 2.0 * stick.radius;
        stick.radius * self.size_unit(ControlKind::Stick, stick.id, (side, side), stick.frequent)
    }

    /// Lets go of everything as if the layout had gone, keeping it for drawing.
    fn release_all(&mut self) {
        let controls = self.active.clone();
        let levels = self.stick_levels.clone();
        self.retarget(Vec::new());
        self.active = controls;
        self.stick_levels = levels;
    }

    /// Whether the game has the controls on ([`TouchControls::set_enabled`]).
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The game's context switch: off (a menu is open, a cutscene plays), everything held is
    /// released, nothing is claimed and the controls fade out; on, they return. The layout
    /// stays. The releases go out with the next event or [`TouchControls::flush`].
    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled == self.enabled {
            return;
        }
        self.enabled = enabled;
        if !enabled {
            self.release_all();
        }
    }

    /// The device the player used last, as far as the controls have seen.
    pub fn last_device(&self) -> Option<Device> {
        self.device
    }

    /// Whether the controls are hidden (or fading out): the game has them off, or the last
    /// device used is a gamepad, the keyboard or a mouse.
    pub fn hidden(&self) -> bool {
        !self.enabled
            || matches!(
                self.device,
                Some(Device::Gamepad | Device::Keyboard | Device::Mouse)
            )
    }

    /// The whole set's opacity now: 0 hidden, 1 shown, in between while fading.
    pub fn visibility(&self) -> f64 {
        self.visibility
    }

    /// How far a fade moves in one step.
    fn fade_rate(&self) -> f64 {
        let steps = (self.config.fade.fade_seconds / self.config.step_seconds).round();
        if steps >= 1.0 {
            1.0 / steps
        } else {
            f64::INFINITY
        }
    }

    /// A stick's opacity before the whole set's: its level, or the resting one.
    fn stick_level(&self, index: usize) -> f64 {
        self.stick_levels
            .get(&index)
            .copied()
            .unwrap_or(self.config.fade.rest_opacity)
    }

    pub fn config(&self) -> TouchConfig {
        self.config
    }

    /// The whole view (for zones) and its safe part (where controls are placed), in logical
    /// pixels.
    pub fn set_view(&mut self, view: Area, safe: Area) {
        self.view = view;
        self.safe = safe;
    }

    /// [`TouchControls::set_view`] and [`TouchControls::set_point`] from the host's viewport:
    /// the view, its safe rectangle, and how big a point is in it.
    pub fn set_viewport(&mut self, viewport: &Viewport) {
        let (x, y, width, height) = viewport.safe_rect();
        self.set_view(
            Area::new(0.0, 0.0, viewport.width, viewport.height),
            Area::new(x, y, width, height),
        );
        self.set_point(viewport.point);
    }

    /// How many logical pixels a point is (1 until told). A value that isn't above 0 and
    /// finite counts as 1.
    pub fn set_point(&mut self, logical_per_point: f64) {
        self.point = positive_or_one(logical_per_point);
    }

    /// The player's UI scale (M1's `UiSettings::ui_scale`), which multiplies every length. A
    /// value that isn't above 0 and finite counts as 1.
    pub fn set_scale(&mut self, ui_scale: f64) {
        self.scale = positive_or_one(ui_scale);
    }

    /// Logical pixels per point of a layout's lengths.
    fn unit(&self) -> f64 {
        self.point * self.scale
    }

    /// The areas where the UI takes fingers first, in logical pixels: a finger landing in one
    /// passes through untouched. Fingers already down keep what they have.
    pub fn set_reserved(&mut self, areas: &[Area]) {
        self.reserved = areas.to_vec();
    }

    /// Adds a layout under `name`, replacing one already there (the current one too, as a
    /// switch to the new version).
    pub fn add_layout(&mut self, name: &str, layout: TouchLayout) {
        for control in &layout.controls {
            match control {
                Control::Stick(stick) => {
                    check_dead_zone(stick.dead_zone);
                    assert!(
                        stick.radius > 0.0 && stick.radius.is_finite(),
                        "a stick's radius must be above 0, got {}",
                        stick.radius
                    );
                }
                Control::Button(button) => {
                    let (w, h) = button.size;
                    assert!(
                        w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite(),
                        "a button's size must be above 0, got {w} x {h}"
                    );
                }
                Control::Look(_) => {}
            }
        }
        let small = layout.too_small();
        assert!(
            small.is_empty(),
            "a frequent touch control must be at least 44 points each way, and an occasional \
             one 28: {small:?}"
        );
        if self.current.as_deref() == Some(name) {
            self.retarget(layout.controls.clone());
        }
        self.layouts.insert(name.to_string(), layout);
    }

    /// The current layout's name.
    pub fn layout(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// Switches to the layout added as `name`. A finger keeps its control if the new layout
    /// has one of the same kind and id (a held stick stays held); otherwise what it held is
    /// released and it does nothing more until it lifts. A toggle that is on is released if
    /// the new layout has no such toggle. The releases go out with the next event or
    /// [`TouchControls::flush`].
    pub fn set_layout(&mut self, name: &str) {
        let Some(layout) = self.layouts.get(name) else {
            panic!("no touch layout named {name:?}");
        };
        if self.current.as_deref() == Some(name) {
            return;
        }
        let controls = layout.controls.clone();
        self.current = Some(name.to_string());
        self.retarget(controls);
    }

    /// No layout: everything held is released and every new finger passes through.
    pub fn clear_layout(&mut self) {
        if self.current.take().is_some() {
            self.retarget(Vec::new());
        }
    }

    /// Where the current layout's control `index` is, in logical pixels: a button's box, a
    /// stick's resting box, or a look zone.
    pub fn area(&self, index: usize) -> Option<Area> {
        Some(match self.active.get(index)? {
            Control::Button(button) => self.button_area(button),
            Control::Stick(stick) => self.stick_box(stick),
            Control::Look(look) => self.zone(look.zone),
        })
    }

    /// The current layout's buttons and sticks as they are now, in layout order.
    pub fn drawn(&self) -> Vec<Drawn> {
        self.active
            .iter()
            .enumerate()
            .filter_map(|(i, control)| match control {
                Control::Button(button) => Some(Drawn::Button {
                    id: button.id,
                    area: self.button_area(button),
                    pressed: match button.hold {
                        Hold::Hold => self.pressed.contains_key(&button.id),
                        Hold::Toggle => self.toggled.contains(&button.id),
                    },
                    opacity: self.opacity(self.button_level),
                }),
                Control::Stick(stick) => {
                    let rest = self.stick_box(stick).center();
                    let thumb = self.sticks.get(&i);
                    Some(Drawn::Stick {
                        id: stick.id,
                        base: thumb.map_or(rest, |t| t.base),
                        knob: thumb.map_or(rest, |t| t.knob),
                        radius: self.stick_radius(stick),
                        held: thumb.is_some(),
                        opacity: self.opacity(self.stick_level(i)),
                    })
                }
                Control::Look(_) => None,
            })
            .collect()
    }

    /// What finger `id` belongs to; `None` if it isn't down.
    pub fn claim(&self, id: u64) -> Option<Claim> {
        let finger = self.fingers.get(&id)?;
        let virtual_id = |index: usize| match self.active.get(index) {
            Some(Control::Button(b)) => b.id,
            Some(Control::Stick(s)) => s.id,
            Some(Control::Look(l)) => l.id,
            None => 0,
        };
        Some(match finger.owner {
            Owner::World => Claim::World,
            Owner::Ui => Claim::Ui,
            Owner::Button(i) => Claim::Button(virtual_id(i)),
            Owner::Stick(i) => Claim::Stick(virtual_id(i)),
            Owner::Look(i) => Claim::Look(virtual_id(i)),
            Owner::Dropped => Claim::Dropped,
        })
    }

    /// One fixed step: fingers age (which times taps), and the fades move.
    pub fn step(&mut self) {
        for finger in self.fingers.values_mut() {
            finger.age = finger.age.saturating_add(1);
        }
        let fade = self.config.fade;
        let rate = self.fade_rate();
        let shown = if self.hidden() { 0.0 } else { 1.0 };
        self.visibility = approach(self.visibility, shown, rate);
        // Buttons dim once no finger has been on the screen for the idle time.
        self.idle = if self.fingers.is_empty() {
            self.idle.saturating_add(1)
        } else {
            0
        };
        let idle_steps = (fade.idle_seconds / self.config.step_seconds).round();
        let buttons = if self.idle as f64 >= idle_steps {
            fade.rest_opacity
        } else {
            1.0
        };
        self.button_level = approach(self.button_level, buttons, rate);
        // A stick is at full while held and at its resting opacity otherwise.
        for (i, control) in self.active.iter().enumerate() {
            if matches!(control, Control::Stick(_)) {
                let level = self.stick_level(i);
                let to = if self.sticks.contains_key(&i) {
                    1.0
                } else {
                    fade.rest_opacity
                };
                self.stick_levels.insert(i, approach(level, to, rate));
            }
        }
    }

    /// Passes one host event through: what the map should be told goes onto `out`, in order
    /// (first anything waiting from a layout switch).
    pub fn handle(&mut self, event: InputEvent, out: &mut Vec<InputEvent>) {
        out.append(&mut self.pending);
        if let Some(device) = device_of(event) {
            self.device = Some(device);
            if device == Device::Touch {
                self.idle = 0;
            }
        }
        match event {
            InputEvent::PointerDown {
                id,
                kind: PointerKind::Touch,
                x,
                y,
                ..
            } => self.finger_down(id, (x, y), event, out),
            InputEvent::PointerMoved {
                id,
                kind: PointerKind::Touch,
                x,
                y,
            } => self.finger_moved(id, (x, y), event, out),
            InputEvent::PointerUp {
                id,
                kind: PointerKind::Touch,
                x,
                y,
                ..
            } => self.finger_up(id, (x, y), event, out),
            InputEvent::PointerGone { id } => self.finger_gone(id, event, out),
            InputEvent::FocusLost => {
                // The map releases everything itself; fingers still down do nothing more.
                self.pressed.clear();
                self.toggled.clear();
                self.sticks.clear();
                for finger in self.fingers.values_mut() {
                    finger.over.clear();
                    if finger.owner.claimed() {
                        finger.owner = Owner::Dropped;
                    }
                }
                out.push(event);
            }
            _ => out.push(event),
        }
    }

    /// Whatever is waiting from a layout switch goes onto `out`. The host calls this before
    /// each step's frame is taken, so a release never waits for the next event.
    pub fn flush(&mut self, out: &mut Vec<InputEvent>) {
        out.append(&mut self.pending);
    }

    /// [`TouchControls::handle`] straight into a map.
    pub fn feed<A: Copy + Ord>(&mut self, event: InputEvent, map: &mut ActionMap<A>) {
        let mut out = Vec::new();
        self.handle(event, &mut out);
        for event in out {
            map.handle(event);
        }
    }

    /// [`TouchControls::flush`] straight into a map.
    pub fn flush_into<A: Copy + Ord>(&mut self, map: &mut ActionMap<A>) {
        for event in std::mem::take(&mut self.pending) {
            map.handle(event);
        }
    }

    /// A control's opacity as drawn: its own level under the whole set's fade (in full while
    /// editing), times the player's.
    fn opacity(&self, level: f64) -> f64 {
        let shown = if self.editing {
            1.0
        } else {
            self.visibility * level
        };
        shown * self.prefs.opacity()
    }

    fn button_area(&self, button: &ButtonSpec) -> Area {
        let unit = self.unit();
        let kind = ControlKind::Button;
        let scale = self.size_unit(kind, button.id, button.size, button.frequent);
        self.placed(button.place, kind, button.id).area(
            self.safe,
            (button.size.0 * scale, button.size.1 * scale),
            unit,
        )
    }

    /// The box around a stick's resting base.
    fn stick_box(&self, stick: &StickSpec) -> Area {
        let side = 2.0 * self.stick_radius(stick);
        self.placed(stick.place, ControlKind::Stick, stick.id).area(
            self.safe,
            (side, side),
            self.unit(),
        )
    }

    fn tap_steps(&self) -> u32 {
        (self.config.tap_seconds / self.config.step_seconds).round() as u32
    }

    fn tap_slop(&self) -> f64 {
        self.config.tap_slop * self.unit()
    }

    /// What a finger landing at `at` belongs to.
    fn owner_at(&self, at: (f64, f64)) -> Owner {
        if self.reserved.iter().any(|area| area.contains(at)) {
            return Owner::Ui;
        }
        if !self.enabled || self.editing {
            return Owner::World;
        }
        for (i, control) in self.active.iter().enumerate() {
            if let Control::Button(button) = control
                && self.button_area(button).contains(at)
            {
                return Owner::Button(i);
            }
        }
        for (i, control) in self.active.iter().enumerate() {
            if let Control::Stick(stick) = control
                && !self.sticks.contains_key(&i)
            {
                let takes = match stick.mode {
                    StickMode::Fixed => {
                        distance(at, self.stick_box(stick).center()) <= self.stick_radius(stick)
                    }
                    StickMode::Floating | StickMode::Following => {
                        self.zone(stick.zone).contains(at)
                    }
                };
                if takes {
                    return Owner::Stick(i);
                }
            }
        }
        for (i, control) in self.active.iter().enumerate() {
            if let Control::Look(look) = control
                && self.zone(look.zone).contains(at)
            {
                return Owner::Look(i);
            }
        }
        Owner::World
    }

    fn finger_down(
        &mut self,
        id: u64,
        at: (f64, f64),
        event: InputEvent,
        out: &mut Vec<InputEvent>,
    ) {
        if let Some(finger) = self.fingers.get(&id) {
            // A second landing without a lift: nothing new for a claimed finger.
            if !finger.owner.claimed() {
                out.push(event);
            }
            return;
        }
        let owner = self.owner_at(at);
        self.fingers.insert(
            id,
            Finger {
                owner,
                start: at,
                last: at,
                strayed: false,
                age: 0,
                over: Vec::new(),
            },
        );
        if !owner.claimed() {
            out.push(event);
            return;
        }
        // The map may have seen this finger arrive (the host reports a touch entering as a
        // move before its press): it forgets the pointer, so a claimed finger is never one.
        out.push(InputEvent::PointerGone { id });
        out.push(TOUCH_USED);
        match owner {
            Owner::Button(i) => {
                if let Control::Button(button) = self.active[i] {
                    self.engage(button, out);
                }
            }
            Owner::Stick(i) => {
                if let Control::Stick(stick) = self.active[i] {
                    let base = match stick.mode {
                        StickMode::Fixed => self.stick_box(&stick).center(),
                        StickMode::Floating | StickMode::Following => at,
                    };
                    self.sticks.insert(
                        i,
                        Thumb {
                            base,
                            knob: base,
                            value: (0.0, 0.0),
                        },
                    );
                    self.drive_stick(i, at, out);
                }
            }
            _ => {}
        }
    }

    fn finger_moved(
        &mut self,
        id: u64,
        at: (f64, f64),
        event: InputEvent,
        out: &mut Vec<InputEvent>,
    ) {
        let slop = self.tap_slop();
        let Some(finger) = self.fingers.get_mut(&id) else {
            // A finger never seen landing: not ours.
            out.push(event);
            return;
        };
        let (owner, last) = (finger.owner, finger.last);
        finger.last = at;
        if distance(finger.start, at) > slop {
            finger.strayed = true;
        }
        match owner {
            Owner::World => {
                out.push(event);
                self.slide(id, at, out);
            }
            Owner::Ui => out.push(event),
            Owner::Dropped => {}
            Owner::Button(_) => {
                out.push(TOUCH_USED);
                self.slide(id, at, out);
            }
            Owner::Stick(i) => {
                out.push(TOUCH_USED);
                self.drive_stick(i, at, out);
            }
            Owner::Look(i) => {
                out.push(TOUCH_USED);
                self.look(i, last, at, out);
            }
        }
    }

    fn finger_up(&mut self, id: u64, at: (f64, f64), event: InputEvent, out: &mut Vec<InputEvent>) {
        let Some(finger) = self.fingers.remove(&id) else {
            out.push(event);
            return;
        };
        match finger.owner {
            Owner::World | Owner::Ui => out.push(event),
            Owner::Dropped => {}
            Owner::Button(i) => {
                if let Control::Button(button) = self.active[i] {
                    self.disengage(button, out);
                }
            }
            Owner::Stick(i) => self.rest_stick(i, out),
            Owner::Look(i) => {
                self.look(i, finger.last, at, out);
                let still = !finger.strayed && distance(finger.start, at) <= self.tap_slop();
                if still
                    && finger.age <= self.tap_steps()
                    && let Control::Look(look) = self.active[i]
                {
                    out.push(InputEvent::VirtualTap {
                        id: look.id,
                        x: finger.start.0,
                        y: finger.start.1,
                    });
                }
            }
        }
        self.leave(&finger.over, out);
    }

    /// A finger left or was cancelled: what it held is released, without a tap. One already
    /// lifted (the host reports a lifted finger as up, then gone) passes through, and the map
    /// ignores it.
    fn finger_gone(&mut self, id: u64, event: InputEvent, out: &mut Vec<InputEvent>) {
        let Some(finger) = self.fingers.remove(&id) else {
            out.push(event);
            return;
        };
        match finger.owner {
            Owner::World | Owner::Ui => out.push(event),
            Owner::Dropped | Owner::Look(_) => {}
            Owner::Button(i) => {
                if let Control::Button(button) = self.active[i] {
                    self.disengage(button, out);
                }
            }
            Owner::Stick(i) => self.rest_stick(i, out),
        }
        self.leave(&finger.over, out);
    }

    /// A look zone's finger moved from `from` to `to`.
    fn look(&mut self, index: usize, from: (f64, f64), to: (f64, f64), out: &mut Vec<InputEvent>) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        if (dx != 0.0 || dy != 0.0)
            && let Control::Look(look) = self.active[index]
        {
            out.push(InputEvent::VirtualDelta {
                id: look.id,
                dx,
                dy,
            });
        }
    }

    /// The stick at `index` follows its thumb to `at`.
    fn drive_stick(&mut self, index: usize, at: (f64, f64), out: &mut Vec<InputEvent>) {
        let Control::Stick(stick) = self.active[index] else {
            return;
        };
        let radius = self.stick_radius(&stick);
        let rest = self.stick_box(&stick).center();
        let Some(thumb) = self.sticks.get_mut(&index) else {
            return;
        };
        if stick.mode == StickMode::Fixed {
            // Wherever the layout puts it now.
            thumb.base = rest;
        }
        let (mut dx, mut dy) = (at.0 - thumb.base.0, at.1 - thumb.base.1);
        let mut length = sqrt(dx * dx + dy * dy);
        if !length.is_finite() {
            return;
        }
        if length > radius {
            let k = radius / length;
            if stick.mode == StickMode::Following {
                // The base stays one radius behind the thumb.
                thumb.base = (at.0 - dx * k, at.1 - dy * k);
                dx *= k;
                dy *= k;
                length = radius;
            }
        }
        let value = dead_zone_2d(dx / radius, dy / radius, stick.dead_zone);
        let reach = if length > radius {
            radius / length
        } else {
            1.0
        };
        thumb.knob = (thumb.base.0 + dx * reach, thumb.base.1 + dy * reach);
        if value != thumb.value {
            thumb.value = value;
            out.push(InputEvent::VirtualStick {
                id: stick.id,
                x: value.0,
                y: value.1,
            });
        }
    }

    /// The stick at `index` is let go.
    fn rest_stick(&mut self, index: usize, out: &mut Vec<InputEvent>) {
        if let Some(thumb) = self.sticks.remove(&index)
            && thumb.value != (0.0, 0.0)
            && let Control::Stick(stick) = self.active[index]
        {
            out.push(InputEvent::VirtualStick {
                id: stick.id,
                x: 0.0,
                y: 0.0,
            });
        }
    }

    /// A button's or the world's finger is at `at`: it presses the slide-on buttons it is over
    /// (not its own), and lets go of the ones it left.
    fn slide(&mut self, id: u64, at: (f64, f64), out: &mut Vec<InputEvent>) {
        if !self.enabled || self.editing {
            return;
        }
        let Some(finger) = self.fingers.get_mut(&id) else {
            return;
        };
        let own = match finger.owner {
            Owner::Button(i) => Some(i),
            _ => None,
        };
        let before = std::mem::take(&mut finger.over);
        let now: Vec<usize> = (0..self.active.len())
            .filter(|&i| {
                Some(i) != own
                    && matches!(self.active[i], Control::Button(b)
                        if b.slide_on && self.button_area(&b).contains(at))
            })
            .collect();
        let left: Vec<usize> = before
            .iter()
            .copied()
            .filter(|i| !now.contains(i))
            .collect();
        self.leave(&left, out);
        for &i in &now {
            if !before.contains(&i)
                && let Control::Button(button) = self.active[i]
            {
                self.engage(button, out);
            }
        }
        if let Some(finger) = self.fingers.get_mut(&id) {
            finger.over = now;
        }
    }

    /// A finger is no longer over these slide-on buttons.
    fn leave(&mut self, over: &[usize], out: &mut Vec<InputEvent>) {
        for &i in over {
            if let Some(&Control::Button(button)) = self.active.get(i) {
                self.disengage(button, out);
            }
        }
    }

    /// A finger starts pressing `button`.
    fn engage(&mut self, button: ButtonSpec, out: &mut Vec<InputEvent>) {
        let id = button.id;
        match button.hold {
            Hold::Hold => {
                let fingers = self.pressed.entry(id).or_insert(0);
                *fingers += 1;
                if *fingers == 1 {
                    out.push(InputEvent::VirtualDown { id });
                }
            }
            Hold::Toggle => {
                if self.toggled.remove(&id) {
                    out.push(InputEvent::VirtualUp { id });
                } else {
                    self.toggled.insert(id);
                    out.push(InputEvent::VirtualDown { id });
                }
            }
        }
    }

    /// A finger stops pressing `button`; a toggle stays as it is.
    fn disengage(&mut self, button: ButtonSpec, out: &mut Vec<InputEvent>) {
        let id = button.id;
        if button.hold == Hold::Hold
            && let Some(fingers) = self.pressed.get_mut(&id)
        {
            *fingers -= 1;
            if *fingers == 0 {
                self.pressed.remove(&id);
                out.push(InputEvent::VirtualUp { id });
            }
        }
    }

    /// The current layout's controls become `controls`: each finger keeps its control if the
    /// new set has one of the same kind and id, and otherwise lets go and is dropped.
    fn retarget(&mut self, controls: Vec<Control>) {
        let old = std::mem::replace(&mut self.active, controls);
        let mut out = std::mem::take(&mut self.pending);
        let mut sticks = BTreeMap::new();
        // A stick the new layout keeps stays as bright as it was.
        let mut levels = BTreeMap::new();
        let ids: Vec<u64> = self.fingers.keys().copied().collect();
        for id in ids {
            let Some(finger) = self.fingers.get_mut(&id) else {
                continue;
            };
            let owner = finger.owner;
            // Slide-on presses are found again on the finger's next move.
            for i in std::mem::take(&mut finger.over) {
                if let Some(&Control::Button(button)) = old.get(i) {
                    self.disengage(button, &mut out);
                }
            }
            let owner = match owner {
                Owner::Button(i) => match old.get(i) {
                    Some(&Control::Button(was)) => {
                        let same = |c: &Control| matches!(c, Control::Button(b) if b.id == was.id && b.hold == was.hold);
                        match self.active.iter().position(same) {
                            Some(j) => Owner::Button(j),
                            None => {
                                self.disengage(was, &mut out);
                                Owner::Dropped
                            }
                        }
                    }
                    _ => Owner::Dropped,
                },
                Owner::Stick(i) => match old.get(i) {
                    Some(&Control::Stick(was)) => {
                        let found = (0..self.active.len()).find(|j| {
                            !sticks.contains_key(j)
                                && matches!(self.active[*j], Control::Stick(s) if s.id == was.id)
                        });
                        match (found, self.sticks.remove(&i)) {
                            (Some(j), Some(thumb)) => {
                                sticks.insert(j, thumb);
                                levels.insert(j, self.stick_level(i));
                                Owner::Stick(j)
                            }
                            (_, thumb) => {
                                if thumb.is_some_and(|t| t.value != (0.0, 0.0)) {
                                    out.push(InputEvent::VirtualStick {
                                        id: was.id,
                                        x: 0.0,
                                        y: 0.0,
                                    });
                                }
                                Owner::Dropped
                            }
                        }
                    }
                    _ => Owner::Dropped,
                },
                Owner::Look(i) => match old.get(i) {
                    Some(&Control::Look(was)) => {
                        let same = |c: &Control| matches!(c, Control::Look(l) if l.id == was.id);
                        match self.active.iter().position(same) {
                            Some(j) => Owner::Look(j),
                            None => Owner::Dropped,
                        }
                    }
                    _ => Owner::Dropped,
                },
                other => other,
            };
            if let Some(finger) = self.fingers.get_mut(&id) {
                finger.owner = owner;
            }
        }
        self.sticks = sticks;
        self.stick_levels = levels;
        // A toggle left on with no button to turn it off again is released.
        let on: Vec<u32> = self.toggled.iter().copied().collect();
        for id in on {
            let kept = self
                .active
                .iter()
                .any(|c| matches!(c, Control::Button(b) if b.id == id && b.hold == Hold::Toggle));
            if !kept {
                self.toggled.remove(&id);
                out.push(InputEvent::VirtualUp { id });
            }
        }
        self.pending = out;
    }
}

/// `value` moved toward `target` by at most `rate`.
fn approach(value: f64, target: f64, rate: f64) -> f64 {
    if value < target {
        (value + rate).min(target)
    } else {
        (value - rate).max(target)
    }
}

fn hash_point(point: (f64, f64), hasher: &mut StateHasher) {
    point.0.hash_state(hasher);
    point.1.hash_state(hasher);
}

/// The controls' state for replay goldens: the layout's name, the game's switch, the last
/// device, the fades, the view and scale, every finger and what it holds, the buttons and
/// toggles that are down, and each held stick. Layout definitions and settings are not state.
impl StateHash for TouchControls {
    fn hash_state(&self, hasher: &mut StateHasher) {
        match &self.current {
            None => 0u8.hash_state(hasher),
            Some(name) => {
                1u8.hash_state(hasher);
                name.as_bytes().hash_state(hasher);
            }
        }
        self.enabled.hash_state(hasher);
        let device: u8 = match self.device {
            None => 0,
            Some(d) => d as u8 + 1,
        };
        device.hash_state(hasher);
        self.visibility.hash_state(hasher);
        self.button_level.hash_state(hasher);
        self.idle.hash_state(hasher);
        (self.stick_levels.len() as u64).hash_state(hasher);
        for (&index, &level) in &self.stick_levels {
            (index as u64).hash_state(hasher);
            level.hash_state(hasher);
        }
        for area in [self.view, self.safe] {
            hash_point((area.x, area.y), hasher);
            hash_point((area.width, area.height), hasher);
        }
        hash_point((self.point, self.scale), hasher);
        (self.fingers.len() as u64).hash_state(hasher);
        for (&id, finger) in &self.fingers {
            id.hash_state(hasher);
            let (kind, index): (u8, usize) = match finger.owner {
                Owner::World => (0, 0),
                Owner::Ui => (1, 0),
                Owner::Button(i) => (2, i),
                Owner::Stick(i) => (3, i),
                Owner::Look(i) => (4, i),
                Owner::Dropped => (5, 0),
            };
            kind.hash_state(hasher);
            (index as u64).hash_state(hasher);
            hash_point(finger.start, hasher);
            hash_point(finger.last, hasher);
            finger.strayed.hash_state(hasher);
            finger.age.hash_state(hasher);
            (finger.over.len() as u64).hash_state(hasher);
            for &i in &finger.over {
                (i as u64).hash_state(hasher);
            }
        }
        (self.pressed.len() as u64).hash_state(hasher);
        for (&id, &fingers) in &self.pressed {
            id.hash_state(hasher);
            fingers.hash_state(hasher);
        }
        (self.toggled.len() as u64).hash_state(hasher);
        for &id in &self.toggled {
            id.hash_state(hasher);
        }
        (self.sticks.len() as u64).hash_state(hasher);
        for (&index, thumb) in &self.sticks {
            (index as u64).hash_state(hasher);
            hash_point(thumb.base, hasher);
            hash_point(thumb.knob, hasher);
            hash_point(thumb.value, hasher);
        }
    }
}

fn positive_or_one(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        1.0
    }
}
