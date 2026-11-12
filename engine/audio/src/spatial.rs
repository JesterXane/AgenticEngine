//! Positional audio as pure functions: a listener and an emitter in, a gain, a pan and a
//! low-pass cutoff out (`DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E":
//! M3E-Q1 (a) to Q7). Nothing here touches the graph; the `Spatializer` helper (step 9) turns
//! the results into commands.
//!
//! **One 3D model, as in Web Audio** (M3E-Q2 (a)): positions, and a listener with a forward
//! and an up vector. World units are whatever the game's are. Sources: the Web Audio API
//! Editor's Draft of 6 November 2026, https://webaudio.github.io/web-audio-api/ (opened Nov
//! 11, 2026): the "Azimuth and elevation" algorithm, "PannerNode equal-power panning" (which
//! ignores elevation and folds an azimuth behind the listener into the front), and the
//! `DistanceModelType` formulas.
//!
//! **Beyond the spec** (decided in outline; the amounts and curves are mine, and are settings
//! the game passes in):
//! - an audible-range cut-off past the max distance and a custom distance curve (M3E-Q3 (b));
//! - a rear cue, because equal-power panning plays a source behind exactly like its mirror
//!   in front: a few dB down and a low-pass, growing from the side to straight behind, and a
//!   pan-strength setting (M3E-Q4 (b));
//! - an occlusion amount the game sets per emitter, mapped to a gain and a low-pass, and an
//!   optional low-pass that closes with distance (M3E-Q6 (b)).
//!
//! There is no Doppler (M3E-Q7 (a)).

use crate::gain::Gain;
use engine_core::vec::Vec2;

/// The low-pass cutoff that means "no filter": a voice at or above it is not filtered.
pub const LOWPASS_OPEN: f32 = 20_000.0;

type V3 = [f64; 3];

fn wide(v: [f32; 3]) -> V3 {
    [v[0] as f64, v[1] as f64, v[2] as f64]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(v: V3) -> f64 {
    libm::sqrt(dot(v, v))
}

/// The unit vector along `v`, or `None` if it has no length (or isn't finite).
fn unit(v: V3) -> Option<V3> {
    let len = length(v);
    if len > 0.0 && len.is_finite() {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

/// Which way a 2D plane's second axis points when the plane is drawn with its first axis to
/// the right: needed to tell a listener's right from its left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaneY {
    /// Up the page, away from the viewer (maths axes): facing +y, +x is on the right.
    Up,
    /// Down the page (screen axes): facing -y, +x is on the right.
    Down,
}

/// A point of a 2D plane (M8's, say: x and depth, height left out) as a 3D position.
pub fn plane_point(point: Vec2, y: PlaneY) -> [f32; 3] {
    let z = match y {
        PlaneY::Up => -point.y,
        PlaneY::Down => point.y,
    };
    [point.x as f32, 0.0, z as f32]
}

/// Where the player hears from: a position, the direction faced and which way is up. The
/// vectors needn't be unit length. The listener follows the camera (M3E-Q5 (a)): the game
/// passes it in each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
}

impl Default for Listener {
    /// The Web Audio default: at the origin, facing -z, +y up (so +x is to its right).
    fn default() -> Listener {
        Listener {
            position: [0.0, 0.0, 0.0],
            forward: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
        }
    }
}

impl Listener {
    pub fn new(position: [f32; 3], forward: [f32; 3], up: [f32; 3]) -> Listener {
        Listener {
            position,
            forward,
            up,
        }
    }

    /// A listener standing on a 2D plane at `position`, facing along `facing` on the plane
    /// (the 2D helper of M3E-Q2 (a)). Use [`plane_point`] with the same `y` for emitters.
    pub fn on_plane(position: Vec2, facing: Vec2, y: PlaneY) -> Listener {
        let mut forward = plane_point(facing, y);
        // A point's height is 0; so is a direction's.
        forward[1] = 0.0;
        Listener {
            position: plane_point(position, y),
            forward,
            up: [0.0, 1.0, 0.0],
        }
    }
}

/// How gain falls with distance. The first three are Web Audio's `DistanceModelType`.
#[derive(Clone, Debug, PartialEq)]
pub enum DistanceModel {
    /// `1 - f (clamp(d, ref, max) - ref) / (max - ref)`: reaches `1 - f` at the max distance.
    Linear,
    /// `ref / (ref + f (max(d, ref) - ref))`: halves with each doubling (for f = 1), and
    /// never reaches silence.
    Inverse,
    /// `(max(d, ref) / ref)^-f`.
    Exponential,
    /// Points of (distance, gain) in rising distance, read in straight lines between them
    /// and held flat before the first and after the last. The reference, max and rolloff
    /// don't apply.
    Custom(Vec<(f32, f32)>),
}

/// How sound is placed: the game's settings (`SPEC.md`, principle 3). The defaults are Web
/// Audio's for the distance model; the rear and occlusion amounts are mine.
#[derive(Clone, Debug, PartialEq)]
pub struct SpatialSettings {
    pub model: DistanceModel,
    /// The distance up to which nothing falls off (1 by default).
    pub ref_distance: f32,
    /// The distance past which the linear model stops falling, and where the audible range
    /// ends if `cutoff` is set (10,000 by default: the game sets it).
    pub max_distance: f32,
    /// How fast gain falls (1 by default).
    pub rolloff: f32,
    /// The audible-range cut-off: past the max distance, the gain falls in a straight line
    /// to silence over this much more distance (0: silent at once). `None`: no cut-off.
    pub cutoff: Option<f32>,
    /// How far sources pan: 1 is the full equal-power pan, 0 keeps everything in the centre.
    pub pan_strength: f32,
    /// The rear cue's gain for a source straight behind (-3 dB by default).
    pub rear_gain: Gain,
    /// The rear cue's low-pass cutoff for a source straight behind (4,000 Hz by default).
    pub rear_lowpass_hz: f32,
    /// The gain of a fully occluded source (-12 dB by default).
    pub occlusion_gain: Gain,
    /// The low-pass cutoff of a fully occluded source (1,000 Hz by default).
    pub occlusion_lowpass_hz: f32,
    /// If set, a low-pass that closes with distance, from open at the reference distance to
    /// this cutoff at the max distance. Off by default.
    pub distance_lowpass_hz: Option<f32>,
}

impl Default for SpatialSettings {
    fn default() -> SpatialSettings {
        SpatialSettings {
            model: DistanceModel::Inverse,
            ref_distance: 1.0,
            max_distance: 10_000.0,
            rolloff: 1.0,
            cutoff: None,
            pan_strength: 1.0,
            rear_gain: Gain::db(-3.0),
            rear_lowpass_hz: 4000.0,
            occlusion_gain: Gain::db(-12.0),
            occlusion_lowpass_hz: 1000.0,
            distance_lowpass_hz: None,
        }
    }
}

/// A sound's place in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    pub position: [f32; 3],
    /// How much stands between it and the listener, from 0 (nothing) to 1 (M3E-Q6 (b)). The
    /// game works it out (a line-of-sight test against its own solids, say) and sets it.
    pub occlusion: f32,
}

impl Emitter {
    /// An emitter in the open.
    pub fn at(position: [f32; 3]) -> Emitter {
        Emitter {
            position,
            occlusion: 0.0,
        }
    }

    pub fn occluded(mut self, occlusion: f32) -> Emitter {
        self.occlusion = occlusion;
        self
    }
}

/// What a placed voice plays at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spatial {
    /// A linear gain to multiply the voice's own by.
    pub gain: f32,
    /// The pan in [-1 (left), 1 (right)].
    pub pan: f32,
    /// The low-pass cutoff in Hz; [`LOWPASS_OPEN`] for none.
    pub lowpass_hz: f32,
}

/// The direction of a position from a listener, in degrees: 0 straight ahead, 90 to the
/// right, -90 to the left, 180 or -180 behind. Height is left out, as in the spec's
/// equal-power panning. This is the spec's "Azimuth and elevation" algorithm; where the spec
/// has no answer (the source is at the listener or straight above it, forward and up are in
/// line, or a value isn't finite) it is 0.
pub fn azimuth(listener: &Listener, position: [f32; 3]) -> f32 {
    let Some(source) = unit(sub(wide(position), wide(listener.position))) else {
        return 0.0;
    };
    let forward = wide(listener.forward);
    let Some(right) = unit(cross(forward, wide(listener.up))) else {
        return 0.0;
    };
    let Some(forward) = unit(forward) else {
        return 0.0;
    };
    // A unit vector at right angles to the listener's right and forward.
    let up = cross(right, forward);
    let up_part = dot(source, up);
    let flat = [
        source[0] - up[0] * up_part,
        source[1] - up[1] * up_part,
        source[2] - up[2] * up_part,
    ];
    let Some(flat) = unit(flat) else {
        return 0.0;
    };
    let mut degrees = libm::acos(dot(flat, right).clamp(-1.0, 1.0)).to_degrees();
    // In front of the listener or behind it.
    if dot(flat, forward) < 0.0 {
        degrees = 360.0 - degrees;
    }
    // Relative to "forward", not "right".
    let degrees = if degrees <= 270.0 {
        90.0 - degrees
    } else {
        450.0 - degrees
    };
    degrees as f32
}

/// `open * (closed / open)^amount`: a cutoff between open and closed, in octaves.
fn close_by(closed: f32, amount: f64) -> f64 {
    let open = LOWPASS_OPEN as f64;
    let closed = (closed as f64).clamp(1.0, open);
    if amount <= 0.0 {
        open
    } else {
        open * libm::pow(closed / open, amount.min(1.0))
    }
}

/// `gain^amount`: a part of a gain, in dB.
fn part_of(gain: Gain, amount: f64) -> f64 {
    if amount <= 0.0 {
        1.0
    } else {
        libm::pow(gain.as_linear() as f64, amount.min(1.0))
    }
}

/// The distance model alone: the gain at a distance. A negative distance counts as 0, and
/// one that isn't finite is silent.
pub fn distance_gain(settings: &SpatialSettings, distance: f32) -> f32 {
    if !distance.is_finite() {
        return 0.0;
    }
    let d = distance.max(0.0) as f64;
    let reference = settings.ref_distance.max(0.0) as f64;
    let max = settings.max_distance.max(0.0) as f64;
    let rolloff = settings.rolloff as f64;
    let gain = match &settings.model {
        DistanceModel::Linear => {
            let (near, far) = (reference.min(max), reference.max(max));
            let rolloff = rolloff.clamp(0.0, 1.0);
            if near == far {
                1.0 - rolloff
            } else {
                1.0 - rolloff * (d.clamp(near, far) - near) / (far - near)
            }
        }
        DistanceModel::Inverse => {
            if reference == 0.0 {
                0.0
            } else {
                reference / (reference + rolloff * (d.max(reference) - reference))
            }
        }
        DistanceModel::Exponential => {
            if reference == 0.0 {
                0.0
            } else {
                libm::pow(d.max(reference) / reference, -rolloff)
            }
        }
        DistanceModel::Custom(points) => custom(points, d),
    };
    let fade = match settings.cutoff {
        Some(width) if d > max => {
            let width = width.max(0.0) as f64;
            if d >= max + width {
                0.0
            } else {
                1.0 - (d - max) / width
            }
        }
        _ => 1.0,
    };
    let gain = gain * fade;
    if gain.is_finite() {
        gain.max(0.0) as f32
    } else {
        0.0
    }
}

/// A custom curve at a distance.
fn custom(points: &[(f32, f32)], d: f64) -> f64 {
    let Some(&(first, first_gain)) = points.first() else {
        return 1.0;
    };
    if d <= first as f64 {
        return first_gain as f64;
    }
    for pair in points.windows(2) {
        let ((d0, g0), (d1, g1)) = (pair[0], pair[1]);
        let (d0, d1) = (d0 as f64, d1 as f64);
        if d <= d1 {
            if d1 <= d0 {
                return g1 as f64;
            }
            let t = (d - d0) / (d1 - d0);
            return g0 as f64 + (g1 as f64 - g0 as f64) * t;
        }
    }
    points[points.len() - 1].1 as f64
}

/// Places an emitter for a listener: the gain from distance, the rear cue and occlusion; the
/// pan from the direction; and the low-pass from whichever of the rear cue, occlusion and
/// distance closes it furthest. A position that isn't finite gives silence in the centre.
pub fn spatialize(listener: &Listener, emitter: &Emitter, settings: &SpatialSettings) -> Spatial {
    let silent = Spatial {
        gain: 0.0,
        pan: 0.0,
        lowpass_hz: LOWPASS_OPEN,
    };
    let distance = length(sub(wide(emitter.position), wide(listener.position)));
    if !distance.is_finite() {
        return silent;
    }
    let degrees = azimuth(listener, emitter.position) as f64;

    // Equal-power panning folds a source behind into the front (the spec's own wrap).
    let folded = if degrees < -90.0 {
        -180.0 - degrees
    } else if degrees > 90.0 {
        180.0 - degrees
    } else {
        degrees
    };
    let strength = if settings.pan_strength.is_nan() {
        1.0
    } else {
        settings.pan_strength.clamp(0.0, 1.0) as f64
    };
    let pan = (folded / 90.0 * strength).clamp(-1.0, 1.0);

    // How far round behind: 0 at the sides and in front, 1 straight behind.
    let rear = ((degrees.abs() - 90.0) / 90.0).clamp(0.0, 1.0);
    let occlusion = if emitter.occlusion.is_nan() {
        0.0
    } else {
        emitter.occlusion.clamp(0.0, 1.0) as f64
    };

    let gain = distance_gain(settings, distance as f32) as f64
        * part_of(settings.rear_gain, rear)
        * part_of(settings.occlusion_gain, occlusion);

    let mut lowpass = close_by(settings.rear_lowpass_hz, rear)
        .min(close_by(settings.occlusion_lowpass_hz, occlusion));
    if let Some(far_hz) = settings.distance_lowpass_hz {
        let reference = settings.ref_distance.max(0.0) as f64;
        let max = settings.max_distance.max(0.0) as f64;
        let along = if max > reference {
            ((distance - reference) / (max - reference)).clamp(0.0, 1.0)
        } else if distance >= max {
            1.0
        } else {
            0.0
        };
        lowpass = lowpass.min(close_by(far_hz, along));
    }

    if !(gain.is_finite() && lowpass.is_finite()) {
        return silent;
    }
    Spatial {
        gain: gain as f32,
        pan: pan as f32,
        lowpass_hz: lowpass as f32,
    }
}
