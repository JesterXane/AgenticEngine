//! Synth patches: sounds the game declares as data from a fixed set of modules (`DECISIONS.md`,
//! 2026-11-09, "Track G wave 2, M3 audio parts C and E": "patches as data from a fixed module
//! set", M3C-Q1 (a)). The game lists its patches in
//! [`AudioConfig::patches`](crate::AudioConfig::patches), and a `Play` names one
//! ([`Source::Patch`](crate::Source::Patch)). One build of the graph, and so one worklet
//! module, serves every game.
//!
//! A patch is a mix of layers under one gain envelope (the wiring is my design):
//!
//! ```text
//! layer:  oscillator or noise -> optional biquad filter -> gain (+ LFO)  \
//! layer:  ...                                                             +-> patch gain -> voice
//! ```
//!
//! Every frequency, Q and gain is a [`Param`], so each can be automated with Web Audio's
//! curves (`crate::synth`). An LFO adds its output, times its depth, to its layer's gain or
//! to its oscillator's frequency in Hz, as a Web Audio oscillator connected to an
//! `AudioParam` does. A patch voice is mono; the voice's playback rate is its pitch (it
//! scales every oscillator's frequency, every noise layer's rate and every filter's cutoff,
//! so a slowed patch is the same sound played slower: `DECISIONS.md`, 2026-11-12, "Track G,
//! M3's demo: music prefill and rate on filters"). A filter's Q is a ratio, not a frequency,
//! so the rate leaves it alone.

use crate::synth::{Biquad, FilterKind, Param, ParamPlan, ParamState, Wave, wave_sample};
use engine_core::rng::Pcg32;

/// A patch, by its index in [`AudioConfig::patches`](crate::AudioConfig::patches).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PatchId(pub u16);

/// Filters work their coefficients out again at most once in this many frames while their
/// frequency or Q is moving (my detail: two trig calls a frame for every filter is too much).
const FILTER_CONTROL_FRAMES: u64 = 16;
/// The most new noise values a noise layer draws in one frame (my detail).
const MOST_NOISE_RATE: f64 = 64.0;

/// One sound as data.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub name: String,
    /// At least one.
    pub layers: Vec<Layer>,
    /// The envelope the mix of the layers passes through.
    pub gain: Param,
    /// How long the voice plays before it ends by itself; `None` holds until it is stopped.
    pub seconds: Option<f32>,
}

impl Patch {
    /// A held patch with no layers yet and a gain of 1.
    pub fn new(name: &str) -> Patch {
        Patch {
            name: name.to_string(),
            layers: Vec::new(),
            gain: Param::constant(1.0),
            seconds: None,
        }
    }

    pub fn layer(mut self, layer: Layer) -> Patch {
        self.layers.push(layer);
        self
    }

    pub fn gain(mut self, gain: Param) -> Patch {
        self.gain = gain;
        self
    }

    pub fn seconds(mut self, seconds: f32) -> Patch {
        self.seconds = Some(seconds);
        self
    }

    /// Why the patch can't be used, if it can't.
    pub(crate) fn fault(&self) -> Option<String> {
        if self.layers.is_empty() {
            return Some("no layers".into());
        }
        if let Some(seconds) = self.seconds
            && !(seconds.is_finite() && seconds > 0.0)
        {
            return Some(format!("a length of {seconds} s"));
        }
        if let Some(fault) = self.gain.fault() {
            return Some(format!("its gain has {fault}"));
        }
        for (i, layer) in self.layers.iter().enumerate() {
            let mut params = vec![("gain", &layer.gain)];
            match &layer.source {
                LayerSource::Wave { hz, .. } => params.push(("frequency", hz)),
                LayerSource::Noise { rate } => params.push(("noise rate", rate)),
            }
            if let Some(filter) = &layer.filter {
                params.push(("filter frequency", &filter.hz));
                params.push(("filter Q", &filter.q));
            }
            for (what, param) in params {
                if let Some(fault) = param.fault() {
                    return Some(format!("layer {i}'s {what} has {fault}"));
                }
            }
            if let Some(lfo) = &layer.lfo {
                if !(lfo.hz.is_finite() && lfo.hz >= 0.0 && lfo.depth.is_finite()) {
                    return Some(format!(
                        "layer {i}'s LFO has a rate of {} Hz and a depth of {}",
                        lfo.hz, lfo.depth
                    ));
                }
                if lfo.target == LfoTarget::Frequency
                    && matches!(layer.source, LayerSource::Noise { .. })
                {
                    return Some(format!(
                        "layer {i}'s LFO moves a frequency, but the layer is noise"
                    ));
                }
            }
        }
        None
    }
}

/// One source, its optional filter and its level.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub source: LayerSource,
    pub filter: Option<Filter>,
    pub gain: Param,
    pub lfo: Option<Lfo>,
}

impl Layer {
    /// An oscillator at a frequency in Hz, at a gain of 1.
    pub fn wave(wave: Wave, hz: Param) -> Layer {
        Layer {
            source: LayerSource::Wave { wave, hz },
            filter: None,
            gain: Param::constant(1.0),
            lfo: None,
        }
    }

    /// White noise, at a gain of 1.
    pub fn noise() -> Layer {
        Layer::noise_at(Param::constant(1.0))
    }

    /// Noise at a rate: see [`LayerSource::Noise`].
    pub fn noise_at(rate: Param) -> Layer {
        Layer {
            source: LayerSource::Noise { rate },
            filter: None,
            gain: Param::constant(1.0),
            lfo: None,
        }
    }

    pub fn filter(mut self, filter: Filter) -> Layer {
        self.filter = Some(filter);
        self
    }

    pub fn gain(mut self, gain: Param) -> Layer {
        self.gain = gain;
        self
    }

    pub fn lfo(mut self, lfo: Lfo) -> Layer {
        self.lfo = Some(lfo);
        self
    }
}

/// What a layer starts from.
#[derive(Clone, Debug, PartialEq)]
pub enum LayerSource {
    /// An oscillator. A frequency below 0 counts as 0, one above half the sample rate as half.
    Wave { wave: Wave, hz: Param },
    /// Uniform noise in [-1, 1) from the voice's seed, each layer with its own stream. At a
    /// `rate` of 1 every frame is a new value: white noise. Below 1 new values come that
    /// much less often with a straight line between them, as a noise buffer played slowly
    /// sounds; above 1 values are skipped (up to 64 a frame).
    Noise { rate: Param },
}

/// A biquad filter on a layer (`crate::synth` for the kinds and the meaning of Q).
#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    pub kind: FilterKind,
    pub hz: Param,
    pub q: Param,
}

impl Filter {
    pub fn new(kind: FilterKind, hz: Param, q: Param) -> Filter {
        Filter { kind, hz, q }
    }
}

/// A low-frequency oscillator on a layer. Its output (in [-1, 1]) times `depth` is added to
/// its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lfo {
    pub wave: Wave,
    pub hz: f32,
    pub depth: f32,
    pub target: LfoTarget,
}

/// What an LFO moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LfoTarget {
    /// The layer's gain.
    Gain,
    /// The layer's oscillator frequency, in Hz. Not for a noise layer.
    Frequency,
}

enum SourcePlan {
    Wave { wave: Wave, hz: ParamPlan },
    Noise { rate: ParamPlan },
}

struct FilterPlan {
    kind: FilterKind,
    hz: ParamPlan,
    q: ParamPlan,
}

struct LfoPlan {
    wave: Wave,
    /// Cycles a frame.
    step: f64,
    depth: f64,
    target: LfoTarget,
}

struct LayerPlan {
    source: SourcePlan,
    filter: Option<FilterPlan>,
    gain: ParamPlan,
    lfo: Option<LfoPlan>,
}

/// A patch at a sample rate.
pub(crate) struct PatchPlan {
    layers: Vec<LayerPlan>,
    gain: ParamPlan,
    /// How many frames it plays; `None` holds.
    frames: Option<u64>,
    sample_rate: f64,
}

impl PatchPlan {
    /// The patch must have no fault.
    pub(crate) fn new(patch: &Patch, sample_rate: u32) -> PatchPlan {
        let rate = sample_rate as f64;
        let layers = patch
            .layers
            .iter()
            .map(|layer| LayerPlan {
                source: match &layer.source {
                    LayerSource::Wave { wave, hz } => SourcePlan::Wave {
                        wave: *wave,
                        hz: hz.plan(sample_rate),
                    },
                    LayerSource::Noise { rate } => SourcePlan::Noise {
                        rate: rate.plan(sample_rate),
                    },
                },
                filter: layer.filter.as_ref().map(|filter| FilterPlan {
                    kind: filter.kind,
                    hz: filter.hz.plan(sample_rate),
                    q: filter.q.plan(sample_rate),
                }),
                gain: layer.gain.plan(sample_rate),
                lfo: layer.lfo.map(|lfo| LfoPlan {
                    wave: lfo.wave,
                    step: (lfo.hz as f64 / rate).min(0.5),
                    depth: lfo.depth as f64,
                    target: lfo.target,
                }),
            })
            .collect();
        PatchPlan {
            layers,
            gain: patch.gain.plan(sample_rate),
            frames: patch
                .seconds
                .map(|seconds| libm::round(seconds as f64 * rate) as u64),
            sample_rate: rate,
        }
    }

    pub(crate) fn layer_count(&self) -> usize {
        self.layers.len()
    }
}

/// One layer of a playing patch.
#[derive(Clone)]
struct LayerState {
    /// The oscillator's phase in [0, 1).
    phase: f64,
    lfo_phase: f64,
    rng: Pcg32,
    /// The noise values on each side of the read position, and how far between them it is.
    noise: [f32; 2],
    noise_at: f64,
    biquad: Biquad,
    /// The source's frequency or noise rate.
    source: ParamState,
    filter_hz: ParamState,
    filter_q: ParamState,
    gain: ParamState,
}

/// A playing patch's state. Made once per voice slot when the graph is built, with room for
/// the largest patch, and started again for each voice, so playing a patch never allocates.
#[derive(Clone)]
pub(crate) struct PatchState {
    layers: Vec<LayerState>,
    gain: ParamState,
    frame: u64,
}

impl PatchState {
    /// Room for a patch of up to `layers` layers.
    pub(crate) fn with_layers(layers: usize) -> PatchState {
        let idle = ParamState::idle();
        PatchState {
            layers: vec![
                LayerState {
                    phase: 0.0,
                    lfo_phase: 0.0,
                    rng: Pcg32::new(0, 0),
                    noise: [0.0; 2],
                    noise_at: 0.0,
                    biquad: Biquad::new(),
                    source: idle,
                    filter_hz: idle,
                    filter_q: idle,
                    gain: idle,
                };
                layers
            ],
            gain: idle,
            frame: 0,
        }
    }

    /// Starts a voice of `plan` from its first frame. `seed` seeds its noise.
    pub(crate) fn start(&mut self, plan: &PatchPlan, seed: u64) {
        self.gain = ParamState::new(&plan.gain);
        self.frame = 0;
        for (i, (state, layer)) in self.layers.iter_mut().zip(&plan.layers).enumerate() {
            state.phase = 0.0;
            state.lfo_phase = 0.0;
            state.rng = Pcg32::new(seed, i as u64);
            state.noise = [
                state.rng.next_f32() * 2.0 - 1.0,
                state.rng.next_f32() * 2.0 - 1.0,
            ];
            state.noise_at = 0.0;
            state.biquad = Biquad::new();
            state.source = ParamState::new(match &layer.source {
                SourcePlan::Wave { hz, .. } => hz,
                SourcePlan::Noise { rate } => rate,
            });
            if let Some(filter) = &layer.filter {
                state.filter_hz = ParamState::new(&filter.hz);
                state.filter_q = ParamState::new(&filter.q);
            }
            state.gain = ParamState::new(&layer.gain);
        }
    }

    /// The next sample, or `None` once a patch with a length has played it. `pitch` is the
    /// voice's playback rate for this frame.
    pub(crate) fn next(&mut self, plan: &PatchPlan, pitch: f64) -> Option<f32> {
        let frame = self.frame;
        if plan.frames.is_some_and(|frames| frame >= frames) {
            return None;
        }
        let mut mix = 0.0;
        for (state, layer) in self.layers.iter_mut().zip(&plan.layers) {
            let (mut to_gain, mut to_hz) = (0.0, 0.0);
            if let Some(lfo) = &layer.lfo {
                let out = wave_sample(lfo.wave, state.lfo_phase, lfo.step) * lfo.depth;
                state.lfo_phase += lfo.step;
                state.lfo_phase -= libm::floor(state.lfo_phase);
                match lfo.target {
                    LfoTarget::Gain => to_gain = out,
                    LfoTarget::Frequency => to_hz = out,
                }
            }
            let mut sample = match &layer.source {
                SourcePlan::Wave { wave, hz } => {
                    let hz = (state.source.next(hz, frame) + to_hz) * pitch;
                    let dt = if hz.is_finite() {
                        (hz / plan.sample_rate).clamp(0.0, 0.5)
                    } else {
                        0.0
                    };
                    let sample = wave_sample(*wave, state.phase, dt);
                    state.phase += dt;
                    state.phase -= libm::floor(state.phase);
                    sample
                }
                SourcePlan::Noise { rate } => {
                    let [before, after] = state.noise;
                    let sample = before as f64 + (after - before) as f64 * state.noise_at;
                    let rate = state.source.next(rate, frame) * pitch;
                    if rate.is_finite() {
                        state.noise_at += rate.clamp(0.0, MOST_NOISE_RATE);
                    }
                    while state.noise_at >= 1.0 {
                        state.noise = [state.noise[1], state.rng.next_f32() * 2.0 - 1.0];
                        state.noise_at -= 1.0;
                    }
                    sample
                }
            };
            if let Some(filter) = &layer.filter {
                // The cutoff follows the rate as the oscillators do (1 leaves it exact).
                let hz = state.filter_hz.next(&filter.hz, frame) * pitch;
                let q = state.filter_q.next(&filter.q, frame);
                if frame.is_multiple_of(FILTER_CONTROL_FRAMES) {
                    state.biquad.set(filter.kind, hz, q, plan.sample_rate);
                }
                sample = state.biquad.process(sample);
            }
            mix += sample * (state.gain.next(&layer.gain, frame) + to_gain);
        }
        let out = mix * self.gain.next(&plan.gain, frame);
        self.frame += 1;
        Some(out as f32)
    }
}
