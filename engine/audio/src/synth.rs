//! The synth kit's modules: oscillators, biquad filters and automated values (`DECISIONS.md`,
//! 2026-11-09, "Track G wave 2, M3 audio parts C and E": "PolyBLEP oscillators and Cookbook
//! biquad filters with Web Audio's automation curves", M3C-Q2 (b)). `crate::patch` wires them
//! into patches.
//!
//! Sources (both opened Nov 11, 2026):
//! - Web Audio API, Editor's Draft of 6 November 2026, https://webaudio.github.io/web-audio-api/:
//!   "Basic Waveform Phase" for the four wave shapes, and the `AudioParam` methods
//!   `setValueAtTime`, `linearRampToValueAtTime`, `exponentialRampToValueAtTime` and
//!   `setTargetAtTime` for the automation curves.
//! - Audio EQ Cookbook (Robert Bristow-Johnson; W3C Working Group Note, 08 June 2021),
//!   https://www.w3.org/TR/audio-eq-cookbook/: the LPF, HPF, BPF (constant 0 dB peak gain)
//!   and notch coefficients, with `alpha = sin(w0) / (2 Q)`.
//!
//! **Q is the Cookbook's plain Q for every filter kind.** Web Audio's own lowpass and highpass
//! read Q in dB instead (`alpha = sin(w0) / (2 * 10^(Q / 20))`, the same draft), so a port of a
//! Web Audio lowpass or highpass converts with [`q_from_web_audio_db`].
//!
//! **PolyBLEP** (my derivation; I opened no paper for it): a saw or square sampled as it stands
//! aliases, because its jumps hold energy far above half the sample rate. Smoothing the wave
//! with a triangle two samples wide before sampling it turns each jump of 2 into two
//! parabolas, one sample each side: `(x + 1)^2` before the jump and `2x - x^2 - 1` after it,
//! `x` being the distance from the jump in samples. That scales harmonic `k` at frequency `f`
//! by `sinc^2(f / rate)`, which is nearly 1 in the audible band and nearly 0 near multiples of
//! the sample rate, where the aliases that fold lowest come from. The sine and triangle are
//! sampled as they stand.

/// An oscillator's shape. Each is the Web Audio waveform of the same name: an odd function
/// with a positive slope at phase 0 and a peak of 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Sine,
    /// 0 at phase 0, 1 at a quarter, -1 at three quarters.
    Triangle,
    /// Rises from 0 at phase 0 to 1 at a half, drops to -1 and rises back to 0.
    Saw,
    /// 1 for the first half of the cycle, -1 for the second.
    Square,
}

/// The correction around a rising jump of 2 at phase 0, for a phase in [0, 1) that moves `dt`
/// a sample: the difference between the smoothed jump and the bare one (module docs).
fn poly_blep(phase: f64, dt: f64) -> f64 {
    if dt <= 0.0 {
        0.0
    } else if phase < dt {
        let x = phase / dt;
        x + x - x * x - 1.0
    } else if phase > 1.0 - dt {
        let x = (phase - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// `phase + 0.5`, wrapped into [0, 1).
fn half_on(phase: f64) -> f64 {
    let p = phase + 0.5;
    if p >= 1.0 { p - 1.0 } else { p }
}

/// One sample of a wave at `phase` in [0, 1), for an oscillator whose phase moves `dt` (its
/// frequency over the sample rate) each sample. The saw and square are PolyBLEP-corrected;
/// with `dt` 0 they are the bare shapes.
pub fn wave_sample(wave: Wave, phase: f64, dt: f64) -> f64 {
    match wave {
        Wave::Sine => libm::sin(std::f64::consts::TAU * phase),
        Wave::Triangle => {
            if phase < 0.25 {
                4.0 * phase
            } else if phase < 0.75 {
                2.0 - 4.0 * phase
            } else {
                4.0 * phase - 4.0
            }
        }
        Wave::Saw => {
            // A ramp from -1 to 1 that drops by 2 where `t` wraps, half a cycle in.
            let t = half_on(phase);
            2.0 * t - 1.0 - poly_blep(t, dt)
        }
        Wave::Square => {
            let bare = if phase < 0.5 { 1.0 } else { -1.0 };
            bare + poly_blep(phase, dt) - poly_blep(half_on(phase), dt)
        }
    }
}

/// A biquad filter's kind. Each is the Audio EQ Cookbook's filter of that name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    /// Passes below the frequency; its gain at the frequency is Q.
    Lowpass,
    /// Passes above the frequency; its gain at the frequency is Q.
    Highpass,
    /// Passes a band around the frequency, with a gain of 1 at it; a higher Q is narrower.
    Bandpass,
    /// Removes a band around the frequency.
    Notch,
}

/// The plain Q that gives a Cookbook lowpass or highpass the response Web Audio's gives for
/// a Q of `db` (Web Audio reads those two filters' Q in dB): `10^(db / 20)`.
pub fn q_from_web_audio_db(db: f32) -> f32 {
    libm::pow(10.0, db as f64 / 20.0) as f32
}

/// A biquad's coefficients `[b0, b1, b2, a1, a2]`, already divided by the Cookbook's `a0`,
/// for `y[n] = b0 x[n] + b1 x[n-1] + b2 x[n-2] - a1 y[n-1] - a2 y[n-2]`.
///
/// The frequency is clamped to [1 Hz, 0.49 of the sample rate] and Q to [0.001, 1000]; a
/// frequency that isn't finite counts as 1 Hz and a Q that is NaN as 0.001 (my details). So
/// every input gives a stable filter.
pub fn biquad_coefficients(kind: FilterKind, hz: f64, q: f64, sample_rate: f64) -> [f64; 5] {
    let hz = if hz.is_finite() {
        hz.clamp(1.0, 0.49 * sample_rate)
    } else {
        1.0
    };
    let q = if q.is_nan() {
        0.001
    } else {
        q.clamp(0.001, 1000.0)
    };
    let w0 = std::f64::consts::TAU * hz / sample_rate;
    let (cos, sin) = (libm::cos(w0), libm::sin(w0));
    let alpha = sin / (2.0 * q);
    let (b0, b1, b2) = match kind {
        FilterKind::Lowpass => ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0),
        FilterKind::Highpass => ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0),
        FilterKind::Bandpass => (alpha, 0.0, -alpha),
        FilterKind::Notch => (1.0, -2.0 * cos, 1.0),
    };
    let a0 = 1.0 + alpha;
    [
        b0 / a0,
        b1 / a0,
        b2 / a0,
        -2.0 * cos / a0,
        (1.0 - alpha) / a0,
    ]
}

/// A running biquad, in the transposed direct form II (two state values), which behaves well
/// while its coefficients move.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Biquad {
    coefficients: [f64; 5],
    z1: f64,
    z2: f64,
    /// The frequency and Q the coefficients were last worked out for.
    hz: f64,
    q: f64,
}

impl Biquad {
    pub(crate) fn new() -> Biquad {
        Biquad {
            coefficients: [1.0, 0.0, 0.0, 0.0, 0.0],
            z1: 0.0,
            z2: 0.0,
            hz: f64::NAN,
            q: f64::NAN,
        }
    }

    /// Sets the filter, working the coefficients out again only if the values changed.
    pub(crate) fn set(&mut self, kind: FilterKind, hz: f64, q: f64, sample_rate: f64) {
        if hz != self.hz || q != self.q {
            self.coefficients = biquad_coefficients(kind, hz, q, sample_rate);
            self.hz = hz;
            self.q = q;
        }
    }

    pub(crate) fn process(&mut self, x: f64) -> f64 {
        let [b0, b1, b2, a1, a2] = self.coefficients;
        let y = b0 * x + self.z1;
        self.z1 = b1 * x - a1 * y + self.z2;
        self.z2 = b2 * x - a2 * y;
        y
    }
}

/// One step of a value's automation, each the Web Audio `AudioParam` method of the same
/// name. Times are in seconds from the start of the voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamEvent {
    /// `setValueAtTime`: the value jumps to `value` at `at`.
    Set { at: f32, value: f32 },
    /// `linearRampToValueAtTime`: a straight line from the previous event's time and value to
    /// `value` at `end`.
    Linear { end: f32, value: f32 },
    /// `exponentialRampToValueAtTime`: from the previous event's time `T0` and value `V0`,
    /// `V0 * (value / V0)^((t - T0) / (end - T0))`. If `V0` is 0 or the two have opposite
    /// signs, the value holds at `V0` and jumps at `end`. `value` must not be 0.
    Exponential { end: f32, value: f32 },
    /// `setTargetAtTime`: from `at`, the value closes on `value` as
    /// `value + (V0 - value) * e^(-(t - at) / time_constant)`, until the next event. A time
    /// constant of 0 jumps.
    Target {
        at: f32,
        value: f32,
        time_constant: f32,
    },
}

/// A value of a patch that can move over the voice's life: where it starts and the events
/// that move it, in time order.
///
/// As in Web Audio, a ramp runs from the previous event (or from the start of the voice and
/// the starting value, if it is the first), and a ramp that follows a `Target` takes its
/// place, starting at the target's time from the value just before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub start: f32,
    pub events: Vec<ParamEvent>,
}

impl Param {
    /// A value that never moves.
    pub fn constant(value: f32) -> Param {
        Param {
            start: value,
            events: Vec::new(),
        }
    }

    pub fn set(mut self, at: f32, value: f32) -> Param {
        self.events.push(ParamEvent::Set { at, value });
        self
    }

    pub fn linear_to(mut self, value: f32, end: f32) -> Param {
        self.events.push(ParamEvent::Linear { end, value });
        self
    }

    pub fn exponential_to(mut self, value: f32, end: f32) -> Param {
        self.events.push(ParamEvent::Exponential { end, value });
        self
    }

    pub fn target(mut self, at: f32, value: f32, time_constant: f32) -> Param {
        self.events.push(ParamEvent::Target {
            at,
            value,
            time_constant,
        });
        self
    }

    /// Why this value can't be used, if it can't: a value or time that isn't finite, a time
    /// below 0 or before the event ahead of it, a negative time constant, or an exponential
    /// ramp to 0.
    pub(crate) fn fault(&self) -> Option<String> {
        if !self.start.is_finite() {
            return Some(format!("a starting value of {}", self.start));
        }
        let mut last = 0.0f32;
        for event in &self.events {
            let (time, value) = match *event {
                ParamEvent::Set { at, value } => (at, value),
                ParamEvent::Linear { end, value } => (end, value),
                ParamEvent::Exponential { end, value } => {
                    if value == 0.0 {
                        return Some("an exponential ramp to 0".into());
                    }
                    (end, value)
                }
                ParamEvent::Target {
                    at,
                    value,
                    time_constant,
                } => {
                    if !(time_constant.is_finite() && time_constant >= 0.0) {
                        return Some(format!("a time constant of {time_constant}"));
                    }
                    (at, value)
                }
            };
            if !value.is_finite() {
                return Some(format!("an event value of {value}"));
            }
            if !(time.is_finite() && time >= last) {
                return Some(format!("an event at {time} s after one at {last} s"));
            }
            last = time;
        }
        None
    }

    /// The value as pieces in whole frames at a sample rate. The param must have no fault.
    pub(crate) fn plan(&self, sample_rate: u32) -> ParamPlan {
        let rate = sample_rate as f64;
        let frame = |seconds: f32| libm::round(seconds as f64 * rate) as u64;
        // Pieces by starting frame; each runs until the next starts. The last is always a
        // hold or a target.
        let mut pieces: Vec<(u64, Curve)> = vec![(0, Curve::Hold(self.start as f64))];
        // A piece that starts where the last one does takes its place.
        fn push(pieces: &mut Vec<(u64, Curve)>, at: u64, curve: Curve) {
            if pieces.last().is_some_and(|&(start, _)| start == at) {
                pieces.pop();
            }
            pieces.push((at, curve));
        }
        // Where the last piece's value is at a frame.
        fn value_at(pieces: &[(u64, Curve)], at: u64) -> f64 {
            match pieces.last() {
                Some(&(start, Curve::Target { from, to, tau })) => {
                    to + (from - to) * libm::exp(-((at - start) as f64) / tau)
                }
                Some(&(_, Curve::Hold(value))) => value,
                // Not reached: every ramp is followed by a hold.
                Some(&(_, Curve::Linear { to, .. } | Curve::Exponential { to, .. })) => to,
                None => 0.0,
            }
        }
        // The last event's frame, and the value before it if it was a target (a ramp after a
        // target starts from there).
        let mut last_frame = 0u64;
        let mut before_target: Option<f64> = None;
        for event in &self.events {
            match *event {
                ParamEvent::Set { at, value } => {
                    let at = frame(at);
                    push(&mut pieces, at, Curve::Hold(value as f64));
                    last_frame = at;
                    before_target = None;
                }
                ParamEvent::Target {
                    at,
                    value,
                    time_constant,
                } => {
                    let at = frame(at);
                    let from = value_at(&pieces, at);
                    let tau = time_constant as f64 * rate;
                    let curve = if tau > 0.0 {
                        Curve::Target {
                            from,
                            to: value as f64,
                            tau,
                        }
                    } else {
                        Curve::Hold(value as f64)
                    };
                    push(&mut pieces, at, curve);
                    last_frame = at;
                    before_target = Some(from);
                }
                ParamEvent::Linear { end, value } | ParamEvent::Exponential { end, value } => {
                    let end = frame(end);
                    let to = value as f64;
                    let from = match before_target {
                        Some(value) => value,
                        None => value_at(&pieces, last_frame),
                    };
                    if end > last_frame {
                        let frames = (end - last_frame) as f64;
                        let exponential = matches!(event, ParamEvent::Exponential { .. });
                        let curve = if !exponential {
                            Curve::Linear { from, to, frames }
                        } else if from == 0.0 || (from < 0.0) != (to < 0.0) {
                            Curve::Hold(from)
                        } else {
                            Curve::Exponential { from, to, frames }
                        };
                        push(&mut pieces, last_frame, curve);
                    }
                    push(&mut pieces, end, Curve::Hold(to));
                    last_frame = end;
                    before_target = None;
                }
            }
        }
        let mut plan = Vec::with_capacity(pieces.len());
        for (i, &(start, curve)) in pieces.iter().enumerate() {
            let until = pieces.get(i + 1).map_or(u64::MAX, |&(next, _)| next);
            plan.push(Piece {
                start,
                until,
                curve,
            });
        }
        ParamPlan { pieces: plan }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Curve {
    Hold(f64),
    /// A line from `from` at the piece's start to `to`, `frames` later.
    Linear {
        from: f64,
        to: f64,
        frames: f64,
    },
    /// `from * (to / from)^(n / frames)`, `n` frames into the piece.
    Exponential {
        from: f64,
        to: f64,
        frames: f64,
    },
    /// `to + (from - to) * e^(-n / tau)`, `n` frames into the piece.
    Target {
        from: f64,
        to: f64,
        tau: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    start: u64,
    /// The first frame of the next piece.
    until: u64,
    curve: Curve,
}

/// A [`Param`] at a sample rate: pieces that cover every frame from 0.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ParamPlan {
    pieces: Vec<Piece>,
}

/// Where a voice is in a [`ParamPlan`]. It walks forward a frame at a time. The exponential
/// and target curves are stepped by one multiplication a frame from a factor worked out when
/// the piece is entered, so no frame costs a `pow` or an `exp` (my detail).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ParamState {
    piece: usize,
    /// The running value of an exponential or target piece.
    value: f64,
    factor: f64,
}

impl ParamState {
    /// A placeholder for a voice slot nothing plays yet; `new` replaces it before use.
    pub(crate) fn idle() -> ParamState {
        ParamState {
            piece: 0,
            value: 0.0,
            factor: 1.0,
        }
    }

    pub(crate) fn new(plan: &ParamPlan) -> ParamState {
        let mut state = ParamState {
            piece: 0,
            value: 0.0,
            factor: 1.0,
        };
        state.enter(plan);
        state
    }

    fn enter(&mut self, plan: &ParamPlan) {
        match plan.pieces[self.piece].curve {
            Curve::Exponential { from, to, frames } => {
                self.value = from;
                self.factor = libm::pow(to / from, 1.0 / frames);
            }
            Curve::Target { from, tau, .. } => {
                self.value = from;
                self.factor = libm::exp(-1.0 / tau);
            }
            Curve::Hold(_) | Curve::Linear { .. } => {}
        }
    }

    /// The value at `frame`. Frames must be asked for in order, each once, from 0.
    pub(crate) fn next(&mut self, plan: &ParamPlan, frame: u64) -> f64 {
        while frame >= plan.pieces[self.piece].until {
            self.piece += 1;
            self.enter(plan);
        }
        let piece = &plan.pieces[self.piece];
        match piece.curve {
            Curve::Hold(value) => value,
            Curve::Linear { from, to, frames } => {
                from + (to - from) * ((frame - piece.start) as f64 / frames)
            }
            Curve::Exponential { .. } => {
                let value = self.value;
                self.value *= self.factor;
                value
            }
            Curve::Target { to, .. } => {
                let value = self.value;
                self.value = to + (value - to) * self.factor;
                value
            }
        }
    }
}
