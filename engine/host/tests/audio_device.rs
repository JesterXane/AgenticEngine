//! The native audio output on the real default device (track G, M3 step 7): a 1 s stream calls
//! back, and the frames it renders match the device's rate within a tolerance. It plays a
//! quiet sine, so it needs a desktop session with an output device; `harness = false`, like
//! `tests/window.rs`. Native only.

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
#[path = "../src/audio_native.rs"]
mod audio_native;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use engine_audio::{AudioConfig, AudioState, BusDesc, Gain, OutputSettings, Source};
    use std::time::{Duration, Instant};

    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let (output, mut sender) =
        audio_native::NativeOutput::start(&config, Vec::new(), &OutputSettings::default())
            .expect("a valid config");
    if output.state() != AudioState::Running {
        eprintln!("audio_device: no running output ({:?}, {:?})", output.state(), output.error());
        std::process::exit(1);
    }
    let rate = output.sample_rate().expect("a running output has a rate");
    println!(
        "audio_device: {rate} Hz, buffer {:?} frames (None is the host's default)",
        output.buffer_frames()
    );
    let master = engine_audio::BusId(0);
    sender.play(Source::Sine { hz: 440.0 }, master, Gain::db(-30.0), None);
    let start_frames = output.frames_rendered();
    let started = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let frames = output.frames_rendered() - start_frames;
    let elapsed = started.elapsed().as_secs_f64();
    let expected = rate as f64 * elapsed;
    let error = (frames as f64 - expected).abs() / expected;
    println!("audio_device: {frames} frames in {elapsed:.3} s, expected {expected:.0}");
    // A callback or two of slack either side (my judgment): 10%.
    if error > 0.10 {
        eprintln!("audio_device: frame count off by {:.1}%", error * 100.0);
        std::process::exit(1);
    }
    if output.state() != AudioState::Running {
        eprintln!("audio_device: the stream stopped ({:?})", output.state());
        std::process::exit(1);
    }
    println!("audio_device: ok");
}

#[cfg(target_arch = "wasm32")]
fn main() {}
