//! The native audio output: an `engine-audio` graph played through cpal 0.18.2 (`DECISIONS.md`,
//! 2026-11-09, "Track G, M3 audio part A": M3-Q3 (a), M3-Q7 (b), M3-Q16 (a)).
//!
//! - **Start:** the default output device at its own sample rate. The stream asks for the
//!   game's [`NativeLatency`] (256 frames by default); if that is outside the device's range,
//!   or the stream can't be built with it, it uses the host's default buffer.
//! - **Commands:** the game's [`Sender`] feeds a fixed-size queue the callback drains.
//! - **Focus:** [`NativeOutput::set_focused`] ramps the output to silence, then pauses the
//!   stream once [`NativeOutput::update`] sees it silent; focus back plays it and ramps up. A
//!   refused play is `Interrupted` and retried on each update.
//! - **Failure:** no device, a stream that can't be built, or a stream error gives a silent
//!   output in the `Failed` state. Nothing panics; the sender keeps working and its commands
//!   are dropped.
//!
//! The device is behind [`Backend`] so tests can stand in for it (`tests/audio_output.rs`).

use engine_audio::{
    Action, AudioConfig, AudioState, ConfigError, DeviceState, Gain, Graph, Lifecycle,
    NativeLatency, OutputSettings, Report, ReportReader, ReportWriter, Sender, command_queue,
    report_channel,
};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Records the command queue holds: 16,384 of 64 bytes, a mebibyte, made once at the start.
///
/// It was 1024 in part A, when a record was always one command. Samples for the PCM arena and
/// for music rings now travel in the queue as records too (32 samples each, at most 31
/// after each write command), and the owner accepted a larger queue, sized at the hookup
/// (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped
/// format"). The size is mine, by arithmetic and not by measurement: one game frame can push
/// up to about 508,000 samples (16,384 records less one command in every 32), which is over
/// five seconds of 48 kHz stereo; at 60 frames a second that would fill harvest-1621's 32 MB
/// arena in about half a second, and it prefills a two-second ring of four stereo stems in two
/// frames. The audio callback copies at most this mebibyte in one drain.
pub const QUEUE_CAPACITY: usize = 16_384;

/// Why the device or stream failed, as the backend reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputError(pub String);

/// Fills interleaved stereo f32 frames. It runs on the audio thread.
pub type RenderFn = Box<dyn FnMut(&mut [f32]) + Send + 'static>;
/// Called from any thread when the stream breaks.
pub type ErrorFn = Box<dyn Fn() + Send + Sync + 'static>;

/// What the default output device offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub sample_rate: u32,
    /// The buffer sizes it accepts, in frames, if it says.
    pub buffer_range: Option<(u32, u32)>,
}

/// A built stream.
pub trait StreamControl {
    fn play(&self) -> Result<(), OutputError>;
    fn pause(&self) -> Result<(), OutputError>;
}

/// The device side of the output.
pub trait Backend {
    /// Opens the default output device.
    fn open(&mut self) -> Result<DeviceInfo, OutputError>;
    /// Builds a paused stream with `frames` per callback (`None`: the host's default).
    fn build(
        &mut self,
        frames: Option<u32>,
        render: RenderFn,
        on_error: ErrorFn,
    ) -> Result<Box<dyn StreamControl>, OutputError>;
}

/// What the game's thread and the audio thread share.
struct Shared {
    /// The output gain the callback ramps to (f32 bits).
    fade_target: AtomicU32,
    /// Whether the output has finished ramping to silence.
    silent: AtomicBool,
    frames: AtomicU64,
    failed: AtomicBool,
}

/// The audio thread's state.
struct Renderer {
    graph: Graph,
    queue: engine_audio::Consumer,
    /// Where the report back to the game is written, after each render.
    report: ReportWriter,
    shared: Arc<Shared>,
    fade: f32,
}

impl Renderer {
    fn render(&mut self, out: &mut [f32]) {
        let target = f32::from_bits(self.shared.fade_target.load(Ordering::Acquire));
        if target != self.fade {
            self.fade = target;
            self.graph.set_output_gain(Gain::linear(target));
        }
        self.graph.drain(&mut self.queue);
        self.graph.render(out);
        self.graph.report(&mut self.report);
        self.shared
            .silent
            .store(self.graph.output_silent(), Ordering::Release);
        self.shared
            .frames
            .fetch_add((out.len() / 2) as u64, Ordering::Relaxed);
    }
}

/// A render callback that takes the renderer from `slot` on its first call. If a stream build
/// fails, its callback is dropped unused and the renderer stays in the slot for the next one.
/// `try_lock` never blocks the audio thread; until it succeeds the callback plays silence.
fn render_fn(slot: Arc<Mutex<Option<Renderer>>>) -> RenderFn {
    let mut held: Option<Renderer> = None;
    Box::new(move |out: &mut [f32]| {
        if held.is_none()
            && let Ok(mut s) = slot.try_lock()
        {
            held = s.take();
        }
        match held.as_mut() {
            Some(renderer) => renderer.render(out),
            None => out.fill(0.0),
        }
    })
}

/// A running (or failed) native output.
pub struct NativeOutput {
    lifecycle: Lifecycle,
    stream: Option<Box<dyn StreamControl>>,
    /// The game thread's end of the report channel, once a graph is running.
    report: Option<ReportReader>,
    shared: Arc<Shared>,
    sample_rate: Option<u32>,
    buffer_frames: Option<u32>,
    error: Option<OutputError>,
}

impl NativeOutput {
    /// Starts the default output device through cpal. `pcm` buffers become `PcmId(0)`,
    /// `PcmId(1)`, ... in order. Only an invalid config is an error; a device failure gives a
    /// `Failed` output.
    pub fn start(
        config: &AudioConfig,
        pcm: Vec<Vec<f32>>,
        settings: &OutputSettings,
    ) -> Result<(NativeOutput, Sender), ConfigError> {
        NativeOutput::start_with(CpalBackend::default(), config, pcm, settings)
    }

    /// [`NativeOutput::start`] on any backend.
    pub fn start_with<B: Backend>(
        mut backend: B,
        config: &AudioConfig,
        pcm: Vec<Vec<f32>>,
        settings: &OutputSettings,
    ) -> Result<(NativeOutput, Sender), ConfigError> {
        config.layout()?;
        let (producer, consumer) = command_queue(QUEUE_CAPACITY);
        let sender = Sender::new(producer);
        let shared = Arc::new(Shared {
            fade_target: AtomicU32::new(1.0f32.to_bits()),
            silent: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            failed: AtomicBool::new(false),
        });
        let mut output = NativeOutput {
            lifecycle: Lifecycle::failed(),
            stream: None,
            report: None,
            shared: shared.clone(),
            sample_rate: None,
            buffer_frames: None,
            error: None,
        };
        let opened = backend.open().and_then(|info| {
            if info.sample_rate > 0 {
                Ok(info)
            } else {
                Err(OutputError("the device reports a rate of 0".into()))
            }
        });
        let info = match opened {
            Ok(info) => info,
            Err(e) => {
                output.error = Some(e);
                return Ok((output, sender));
            }
        };
        let mut graph = Graph::new(config, info.sample_rate)?;
        for buffer in pcm {
            graph.add_pcm(buffer);
        }
        let (writer, reader) = report_channel(graph.layout().music_count());
        let slot = Arc::new(Mutex::new(Some(Renderer {
            graph,
            queue: consumer,
            report: writer,
            shared: shared.clone(),
            fade: 1.0,
        })));
        let on_error = || -> ErrorFn {
            let shared = shared.clone();
            Box::new(move || shared.failed.store(true, Ordering::Release))
        };
        let wanted = match settings.native_latency {
            NativeLatency::Frames(n) => match info.buffer_range {
                Some((min, max)) if !(min..=max).contains(&n) => None,
                _ => Some(n),
            },
            NativeLatency::Default => None,
        };
        let mut built = backend
            .build(wanted, render_fn(slot.clone()), on_error())
            .map(|s| (s, wanted));
        if built.is_err() && wanted.is_some() {
            built = backend
                .build(None, render_fn(slot.clone()), on_error())
                .map(|s| (s, None));
        }
        let (stream, frames) = match built {
            Ok(b) => b,
            Err(e) => {
                output.error = Some(e);
                return Ok((output, sender));
            }
        };
        output.sample_rate = Some(info.sample_rate);
        output.report = Some(reader);
        output.buffer_frames = frames;
        output.lifecycle = Lifecycle::running();
        if let Err(e) = stream.play() {
            // Retried on the next update.
            output.error = Some(e);
            output.lifecycle.device(DeviceState::Suspended);
        }
        output.stream = Some(stream);
        Ok((output, sender))
    }

    pub fn state(&self) -> AudioState {
        self.lifecycle.state()
    }

    /// The device's rate, once running.
    pub fn sample_rate(&self) -> Option<u32> {
        self.sample_rate
    }

    /// The frames per callback asked for and accepted; `None` for the host's default.
    pub fn buffer_frames(&self) -> Option<u32> {
        self.buffer_frames
    }

    /// Frames the callback has rendered so far.
    pub fn frames_rendered(&self) -> u64 {
        self.shared.frames.load(Ordering::Relaxed)
    }

    /// Reads the graph's report back (`engine_audio::Report`): its counters, each music
    /// player's frames taken, and the voices that stopped playing since the last read. False,
    /// with `report` untouched, if no graph is running (the device failed).
    pub fn read_report(&mut self, report: &mut Report) -> bool {
        match &mut self.report {
            Some(reader) => {
                reader.read(report);
                true
            }
            None => false,
        }
    }

    /// The last error the device reported.
    pub fn error(&self) -> Option<&OutputError> {
        self.error.as_ref()
    }

    /// Call from `Game::focus_changed`.
    pub fn set_focused(&mut self, focused: bool) {
        self.check_failed();
        let action = self.lifecycle.focus(focused);
        self.run(action);
    }

    /// Call once a frame: notices a broken stream, pauses after a fade out, retries a resume.
    pub fn update(&mut self) {
        self.check_failed();
        if self.shared.silent.load(Ordering::Acquire) {
            let action = self.lifecycle.faded_out();
            self.run(action);
        }
        let action = self.lifecycle.retry();
        self.run(action);
    }

    fn check_failed(&mut self) {
        if self.shared.failed.load(Ordering::Acquire) && self.stream.is_some() {
            self.lifecycle.device(DeviceState::Closed);
            self.stream = None;
            self.error = Some(OutputError("the stream reported an error".into()));
        }
    }

    fn fade(&self, gain: f32) {
        self.shared.silent.store(false, Ordering::Release);
        self.shared
            .fade_target
            .store(gain.to_bits(), Ordering::Release);
    }

    fn run(&mut self, action: Option<Action>) {
        let Some(action) = action else { return };
        match action {
            Action::FadeOut => self.fade(0.0),
            Action::FadeIn => self.fade(1.0),
            Action::Suspend => {
                if let Some(stream) = &self.stream {
                    // A backend that can't pause keeps playing silence, which is still quiet.
                    let _ = stream.pause();
                }
                let next = self.lifecycle.device(DeviceState::Suspended);
                self.run(next);
            }
            Action::Resume => {
                let result = match &self.stream {
                    Some(stream) => stream.play(),
                    None => Err(OutputError("no stream".into())),
                };
                match result {
                    Ok(()) => {
                        let next = self.lifecycle.device(DeviceState::Running);
                        self.run(next);
                    }
                    Err(e) => {
                        self.error = Some(e);
                        self.lifecycle.resume_failed();
                    }
                }
            }
        }
    }
}

/// cpal's default host and output device.
#[derive(Default)]
pub struct CpalBackend {
    device: Option<(cpal::Device, cpal::SupportedStreamConfig)>,
}

struct CpalStream(cpal::Stream);

impl StreamControl for CpalStream {
    fn play(&self) -> Result<(), OutputError> {
        use cpal::traits::StreamTrait;
        self.0.play().map_err(|e| OutputError(e.to_string()))
    }

    fn pause(&self) -> Result<(), OutputError> {
        use cpal::traits::StreamTrait;
        self.0.pause().map_err(|e| OutputError(e.to_string()))
    }
}

/// Frames rendered per piece inside one device callback, so the scratch buffer is fixed.
const PIECE_FRAMES: usize = 256;

/// Builds a stream of sample type `T`, converting the graph's stereo f32: a mono device gets
/// the mean of both channels, and channels past the second get silence (my detail).
fn build_typed<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut render: RenderFn,
    on_error: ErrorFn,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    use cpal::traits::DeviceTrait;
    let channels = (config.channels as usize).max(1);
    let mut scratch = [0.0f32; 2 * PIECE_FRAMES];
    device.build_output_stream::<T, _, _>(
        config,
        move |data: &mut [T], _info| {
            for piece in data.chunks_mut(channels * PIECE_FRAMES) {
                let frames = piece.len() / channels;
                render(&mut scratch[..2 * frames]);
                for (f, frame) in piece.chunks_exact_mut(channels).enumerate() {
                    let (l, r) = (scratch[2 * f], scratch[2 * f + 1]);
                    if channels == 1 {
                        frame[0] = T::from_sample((l + r) * 0.5);
                    } else {
                        frame[0] = T::from_sample(l);
                        frame[1] = T::from_sample(r);
                        for s in &mut frame[2..] {
                            *s = T::EQUILIBRIUM;
                        }
                    }
                }
            }
        },
        move |_error| on_error(),
        None,
    )
}

impl Backend for CpalBackend {
    fn open(&mut self) -> Result<DeviceInfo, OutputError> {
        use cpal::traits::{DeviceTrait, HostTrait};
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| OutputError("no output device".into()))?;
        let config = device
            .default_output_config()
            .map_err(|e| OutputError(e.to_string()))?;
        let buffer_range = match config.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } => Some((*min, *max)),
            cpal::SupportedBufferSize::Unknown => None,
        };
        let info = DeviceInfo {
            sample_rate: config.sample_rate(),
            buffer_range,
        };
        self.device = Some((device, config));
        Ok(info)
    }

    fn build(
        &mut self,
        frames: Option<u32>,
        render: RenderFn,
        on_error: ErrorFn,
    ) -> Result<Box<dyn StreamControl>, OutputError> {
        let (device, supported) = self
            .device
            .as_ref()
            .ok_or_else(|| OutputError("no device opened".into()))?;
        let config = cpal::StreamConfig {
            channels: supported.channels(),
            sample_rate: supported.sample_rate(),
            buffer_size: match frames {
                Some(n) => cpal::BufferSize::Fixed(n),
                None => cpal::BufferSize::Default,
            },
        };
        use cpal::SampleFormat as F;
        let stream = match supported.sample_format() {
            F::F32 => build_typed::<f32>(device, config, render, on_error),
            F::F64 => build_typed::<f64>(device, config, render, on_error),
            F::I16 => build_typed::<i16>(device, config, render, on_error),
            F::I32 => build_typed::<i32>(device, config, render, on_error),
            F::U16 => build_typed::<u16>(device, config, render, on_error),
            F::I8 => build_typed::<i8>(device, config, render, on_error),
            F::U8 => build_typed::<u8>(device, config, render, on_error),
            other => {
                return Err(OutputError(format!("unsupported sample format {other:?}")));
            }
        };
        stream
            .map(|s| Box::new(CpalStream(s)) as Box<dyn StreamControl>)
            .map_err(|e| OutputError(e.to_string()))
    }
}
