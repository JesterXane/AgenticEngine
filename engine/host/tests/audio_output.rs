//! The native audio output against a fake device: failure gives a silent `Failed` output, the
//! latency setting with its fallback, and focus ramping, suspending and resuming (track G, M3
//! step 7). Native only: the web output is a later step.
#![cfg(not(target_arch = "wasm32"))]

use engine_audio::{
    AudioConfig, AudioState, BusDesc, Gain, NativeLatency, OutputSettings, PcmId, Source,
};
use engine_host::audio_native::{
    Backend, DeviceInfo, ErrorFn, NativeOutput, OutputError, RenderFn, StreamControl,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Device {
    no_device: bool,
    refuse_build: bool,
    refuse_fixed: bool,
    refuse_play: bool,
    range: Option<(u32, u32)>,
    builds: Vec<Option<u32>>,
    plays: u32,
    pauses: u32,
    render: Option<RenderFn>,
    on_error: Option<ErrorFn>,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Device>>);

impl Fake {
    fn new() -> Fake {
        Fake(Rc::new(RefCell::new(Device {
            range: Some((64, 4096)),
            ..Device::default()
        })))
    }

    /// Runs the device's callback for `frames` frames, as the audio thread would.
    fn pull(&self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; 2 * frames];
        if let Some(render) = self.0.borrow_mut().render.as_mut() {
            render(&mut out);
        }
        out
    }
}

struct FakeStream(Rc<RefCell<Device>>);

impl StreamControl for FakeStream {
    fn play(&self) -> Result<(), OutputError> {
        let mut d = self.0.borrow_mut();
        d.plays += 1;
        if d.refuse_play {
            Err(OutputError("play refused".into()))
        } else {
            Ok(())
        }
    }

    fn pause(&self) -> Result<(), OutputError> {
        self.0.borrow_mut().pauses += 1;
        Ok(())
    }
}

impl Backend for Fake {
    fn open(&mut self) -> Result<DeviceInfo, OutputError> {
        let d = self.0.borrow();
        if d.no_device {
            return Err(OutputError("no output device".into()));
        }
        Ok(DeviceInfo {
            sample_rate: 48_000,
            buffer_range: d.range,
        })
    }

    fn build(
        &mut self,
        frames: Option<u32>,
        render: RenderFn,
        on_error: ErrorFn,
    ) -> Result<Box<dyn StreamControl>, OutputError> {
        let mut d = self.0.borrow_mut();
        d.builds.push(frames);
        if d.refuse_build || (d.refuse_fixed && frames.is_some()) {
            return Err(OutputError("build refused".into()));
        }
        d.render = Some(render);
        d.on_error = Some(on_error);
        Ok(Box::new(FakeStream(self.0.clone())))
    }
}

/// Voices play hard left (pan -1), where the left gain is exactly 1.
const LEFT: f32 = -1.0;

fn config() -> AudioConfig {
    AudioConfig::new(vec![BusDesc::root("master")])
}

/// A full-scale buffer, so the output's level is easy to read.
fn ones() -> Vec<Vec<f32>> {
    vec![vec![1.0; 96_000]]
}

fn start(fake: &Fake, settings: OutputSettings) -> (NativeOutput, engine_audio::Sender) {
    NativeOutput::start_with(fake.clone(), &config(), ones(), &settings).unwrap()
}

#[test]
fn no_device_gives_a_silent_failed_output_not_a_panic() {
    let fake = Fake::new();
    fake.0.borrow_mut().no_device = true;
    let (mut output, mut sender) = start(&fake, OutputSettings::default());
    assert_eq!(output.state(), AudioState::Failed);
    assert_eq!(output.error().unwrap().0, "no output device");
    assert_eq!(output.sample_rate(), None);
    // Everything still works, silently.
    for _ in 0..2000 {
        sender.play(
            Source::Sine { hz: 440.0 },
            engine_audio::BusId(0),
            Gain::UNITY,
            None,
        );
    }
    output.set_focused(false);
    output.update();
    output.set_focused(true);
    output.update();
    assert_eq!(output.state(), AudioState::Failed);
    assert!(fake.0.borrow().builds.is_empty());
}

#[test]
fn a_stream_that_cant_be_built_fails_silently() {
    let fake = Fake::new();
    fake.0.borrow_mut().refuse_build = true;
    let (output, _sender) = start(&fake, OutputSettings::default());
    assert_eq!(output.state(), AudioState::Failed);
    assert_eq!(
        fake.0.borrow().builds,
        [Some(256), None],
        "the default was tried too"
    );
}

#[test]
fn an_invalid_config_is_an_error_for_the_game() {
    let fake = Fake::new();
    let bad = AudioConfig::new(vec![]);
    assert!(NativeOutput::start_with(fake, &bad, Vec::new(), &OutputSettings::default()).is_err());
}

#[test]
fn the_output_asks_for_256_frames_and_plays_the_graph() {
    let fake = Fake::new();
    let (output, mut sender) = start(&fake, OutputSettings::default());
    assert_eq!(output.state(), AudioState::Running);
    assert_eq!(output.sample_rate(), Some(48_000));
    assert_eq!(output.buffer_frames(), Some(256));
    assert_eq!(fake.0.borrow().builds, [Some(256)]);
    assert_eq!(fake.0.borrow().plays, 1);
    sender.play_panned(
        Source::Pcm { buffer: PcmId(0) },
        engine_audio::BusId(0),
        Gain::linear(0.5),
        LEFT,
        Some(0),
    );
    let out = fake.pull(256);
    assert_eq!(out[0], 0.5);
    assert_eq!(out[510], 0.5);
    assert_eq!(output.frames_rendered(), 256);
}

#[test]
fn a_refused_fixed_size_falls_back_to_the_default() {
    let fake = Fake::new();
    fake.0.borrow_mut().refuse_fixed = true;
    let (output, mut sender) = start(&fake, OutputSettings::default());
    assert_eq!(output.state(), AudioState::Running);
    assert_eq!(output.buffer_frames(), None);
    assert_eq!(fake.0.borrow().builds, [Some(256), None]);
    // The graph reached the second stream.
    sender.play_panned(
        Source::Pcm { buffer: PcmId(0) },
        engine_audio::BusId(0),
        Gain::UNITY,
        LEFT,
        Some(0),
    );
    assert_eq!(fake.pull(128)[0], 1.0);
}

#[test]
fn a_size_outside_the_device_range_uses_the_default_at_once() {
    let fake = Fake::new();
    fake.0.borrow_mut().range = Some((512, 4096));
    let (output, _sender) = start(&fake, OutputSettings::default());
    assert_eq!(fake.0.borrow().builds, [None]);
    assert_eq!(output.buffer_frames(), None);
}

#[test]
fn the_latency_setting_is_used() {
    let fake = Fake::new();
    let settings = OutputSettings {
        native_latency: NativeLatency::Frames(1024),
        ..OutputSettings::default()
    };
    let (output, _) = start(&fake, settings);
    assert_eq!(output.buffer_frames(), Some(1024));
    let default = Fake::new();
    let settings = OutputSettings {
        native_latency: NativeLatency::Default,
        ..OutputSettings::default()
    };
    start(&default, settings);
    assert_eq!(default.0.borrow().builds, [None]);
}

#[test]
fn losing_focus_ramps_to_silence_then_pauses_and_focus_resumes() {
    let fake = Fake::new();
    let (mut output, mut sender) = start(&fake, OutputSettings::default());
    sender.play_panned(
        Source::Pcm { buffer: PcmId(0) },
        engine_audio::BusId(0),
        Gain::UNITY,
        LEFT,
        Some(0),
    );
    assert_eq!(fake.pull(256)[0], 1.0);
    output.set_focused(false);
    output.update();
    assert_eq!(fake.0.borrow().pauses, 0, "not before the ramp ends");
    let fading = fake.pull(512);
    assert!(fading[0] < 1.0 && fading[0] > 0.99, "the ramp starts");
    assert_eq!(fading[2 * 239], 0.0, "silent after 5 ms");
    output.update();
    assert_eq!(fake.0.borrow().pauses, 1, "paused once silent");
    assert_eq!(output.state(), AudioState::Running);
    output.set_focused(true);
    assert_eq!(fake.0.borrow().plays, 2);
    let back = fake.pull(512);
    assert!(back[0] > 0.0 && back[0] < 0.01, "ramping up");
    assert_eq!(back[2 * 300], 1.0);
}

#[test]
fn a_refused_resume_is_interrupted_and_retried_each_update() {
    let fake = Fake::new();
    let (mut output, _sender) = start(&fake, OutputSettings::default());
    output.set_focused(false);
    fake.pull(512);
    output.update();
    fake.0.borrow_mut().refuse_play = true;
    output.set_focused(true);
    assert_eq!(output.state(), AudioState::Interrupted);
    output.update();
    output.update();
    assert_eq!(
        fake.0.borrow().plays,
        4,
        "the start, the resume and two retries"
    );
    fake.0.borrow_mut().refuse_play = false;
    output.update();
    assert_eq!(output.state(), AudioState::Running);
}

#[test]
fn a_refused_first_play_is_retried() {
    let fake = Fake::new();
    fake.0.borrow_mut().refuse_play = true;
    let (mut output, _sender) = start(&fake, OutputSettings::default());
    assert_eq!(output.state(), AudioState::Interrupted);
    fake.0.borrow_mut().refuse_play = false;
    output.update();
    assert_eq!(output.state(), AudioState::Running);
}

#[test]
fn a_stream_error_fails_silently() {
    let fake = Fake::new();
    let (mut output, _sender) = start(&fake, OutputSettings::default());
    let on_error = fake.0.borrow_mut().on_error.take().unwrap();
    on_error();
    output.update();
    assert_eq!(output.state(), AudioState::Failed);
    output.set_focused(false);
    output.set_focused(true);
    assert_eq!(output.state(), AudioState::Failed);
}
