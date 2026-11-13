# Audio (`engine/audio`, crate `engine-audio`)

Layer 6 of `SPEC.md`. Part A is the mixer: a pure graph (no device code), a recording sink in `engine-testkit`, and the outputs in `engine-host`. Design and sources: `docs/design/g-audio-a.md`. **Status:** built from Nov 9, 2026; tests are written and not yet run (track G rule, `DECISIONS.md`, 2026-11-09).

## Decided (`DECISIONS.md`, 2026-11-09, "Track G, M3 audio part A": M3-Q1 to Q19)

- **Our own graph**, Kira read as a reference only. `engine-audio` is pure; native output in `engine-host` (cpal `=0.18.2`, default features); a small `engine-audio-worklet` crate for the web (a stub until prototype 10 reports).
- **Format:** the device's sample rate, 128-frame blocks, stereo (`BLOCK_FRAMES`, `CHANNELS`). `Graph::render` fills any callback size, giving the same samples for any chunking.
- **Mixer as data** (`AudioConfig`): a bus tree with sends and a sidechain key on any compressor. `AudioConfig::layout` rejects duplicate names, unknown parents, sends and keys, cycles and bad values, and orders every bus after its children, its send sources and its keys (declaration order breaks ties).
- **Compressor:** feed-forward, peak detector, soft knee, attack, release, makeup, keyed by its own input or another bus. `static_curve` is the gain computer.
- **Snapshots:** named sets of values (bus gain, send gain, compressor threshold, ratio and makeup). One target at a time, with a duration and an `Ease` curve; an interrupt starts from the current values. Unknown names are rejected.
- **Gain:** `Gain::db` or `Gain::linear`, linear inside; every change ramps over `ramp_seconds` (5 ms by default).
- **Sources:** test sources only (sine, seeded noise, mono PCM), with a global voice cap (64 by default) that steals the quietest voice, then the oldest.
- **Commands:** fixed-size encoded records (`COMMAND_BYTES` = 64) with an optional sample-frame time, carried by a fixed-size single-producer single-consumer queue (`command_queue`, `Sender`). A full queue drops new commands and counts them. Nothing on the render path allocates.
- **Latency is a game setting** (`OutputSettings`): `NativeLatency::Frames(256)` by default, falling back to the host's default buffer if refused; `WebLatency::Interactive` on the web. The iOS session type (`SessionType`, the W3C Audio Session names) defaults to `Auto`.
- **Lifecycle** (`Lifecycle`, pure): states `Locked`, `Running`, `Interrupted`, `Failed`. Resume on each gesture until running; on focus loss, ramp to silence, then suspend; focus back resumes and ramps up; failed resumes are retried. No device or a closed one is `Failed` and silent, never a panic.
- **Recording sink** (`engine_testkit::audio::RecordingSink`): logs each command (through the byte encoding), records every sample, hashes them with `StateHash`, and has numeric checks (`peak`, `max_step`, `first_at_or_above`, `to_db`). DSP maths uses the pinned `libm =0.2.16`.
- **Native output** (`engine-host`, `audio_native::NativeOutput`): `start(config, pcm, settings)` opens the default device, builds the graph at its rate and returns a `Sender`. `set_focused` and `update` drive the lifecycle. Behind a `Backend` trait for tests.

## Decided (`DECISIONS.md`, 2026-11-09, "Track G wave 1, the builders' questions")

- **Equal-power pan** for each voice (`pan_gains`, `Command::Play`'s `pan`, `Command::VoicePan`, `Sender::play_panned`), by the Web Audio `StereoPannerNode` law for a mono input (Editor's Draft, section 6.3.3, opened Nov 9, 2026): `x = (pan + 1) / 2`, `gainL = cos(x * pi / 2)`, `gainR = sin(x * pi / 2)`, **normalized to unity at the centre** (both gains times the square root of 2; the owner's follow-up the same day), so a hard pan reaches the square root of 2 (about +3 dB) on one side. Pan runs from -1 (left) to 1 (right), centre by default. My details: pan is clamped, NaN is the centre, the gains are exactly 1 and 0 at the ends of the quarter turn, and a pan change ramps the two gains over the ramp time.
- **Bus balance** for stereo buses (`balance_matrix`, `BusDesc::balance`, `Command::BusBalance`, `SnapshotDesc::balance`), by the same section's law for a stereo input: for balance <= 0, `x = balance + 1`, left = left + right * gainL and right = right * gainR; otherwise `x = balance`, left = left * gainL and right = right + left * gainR. The centre passes stereo through unchanged. It applies after the bus's gain and mute, so sends and keys take it too (my detail). A change ramps the four coefficients of its matrix over the ramp time; snapshots move the balance value along their curve, setting the matrix at each piece's end. A settled centre balance is skipped, so it passes exactly. A config or snapshot balance that isn't finite is refused; a command's is clamped, NaN the centre.
- **Audio through `Game` and `run`** (`engine-host`, `audio`): a game returns an `AudioSetup` (config, PCM buffers, `OutputSettings`) from `Game::audio`. Natively, `run` starts the output on the default device once, before the first frame (`Runner::start_audio_with`), and calls `Game::audio_started` with the `Sender` and an `AudioInfo` (rate, buffer size). The runner passes focus changes to the output and updates it every frame, and calls `Game::audio_state_changed` on each change of state (also the first). An invalid setup reports `Failed` and prints the reason. On the web nothing starts yet.
- **PCM into a running graph** waits for part C.
- **The builder's details below**, accepted as built:

- Exactly one bus has no parent; it feeds the output.
- Sends and sidechain keys take a bus's output after its gain and mute (post-fader).
- Sources are mono, panned by the law above.
- A voice starts at full gain on its frame; `Stop` and stealing ramp it out. "Quietest" compares voices' gain targets. Room is kept for the cap plus as many voices fading out; if every slot is busy, the fading voice nearest silence is cut.
- Untimed commands, and times already rendered, take effect at the next block. Up to 1024 commands wait for their frame (`PENDING_CAPACITY`); the native queue holds 1024.
- Snapshot values move in their own units (linear gain), as straight ramps between curve points at each piece of a block. A zero duration moves in one 5 ms ramp. A direct command takes its value out of a running move.
- Gains that aren't finite and non-negative become silence; out-of-range ids count as `Stats::invalid`.
- While suspended for its own focus loss, the state stays `Running`.
- Native: a mono device gets the mean of both channels; extra channels get silence. A stream that can't pause keeps playing (silence). A refused resume is retried on every `update`.

## Open

- The web output: the worklet path, its xtask build step and `worklet.js`, wait for prototype 10 (`prototypes/p10-audio-worklet/README.md`). The web unlock glue (context, listeners, session type) comes with it.

## Tests (first run 2026-11-12)

**First test runs (2026-11-12),** allowed by `DECISIONS.md`, 2026-11-12, "Track G, integration and the modules' first test runs". Every file was run by itself (`cargo test -p <crate> --test <file>`), natively and in WebAssembly (`--target wasm32-unknown-unknown`, in Node through `wasm-bindgen-test-runner`, as `.cargo/config.toml` sets up), except where a file is native only.

- **engine-audio, every file in `tests/`** (part A's, parts C and E's, the loop, the report and the worklet messages): all pass, natively and in WebAssembly. Three failed on the first run and were fixed:
  - `config.rs`, `cycles_through_parents_sends_or_keys_are_rejected`: a cycle's error also named the root the cycle feeds. The code was wrong (its message says "these buses feed each other"); `ConfigError::Cycle` now names only buses that feed each other.
  - `pan.rs`, `a_pan_change_ramps_without_a_click`: the ramp's last frame stepped 1.7e-6 more than the others, because the ramp added its step frame by frame in f32 and the final snap to the target took up the drift. The ramp was wrong: each frame is now measured back from the target (`target - step * frames_left`). Every ramp in the graph uses it.
  - `report.rs`, `a_voice_that_plays_out_is_reported_once`: the test played a 100-frame sound and expected it still playing after `render(64)`, but the graph renders whole 128-frame blocks. The test was wrong; its sound is now 200 frames.
- **Goldens recorded** (hashes of every rendered sample, beside asserts that check the sound another way; the same on two native runs and in WebAssembly): `VOICES_GOLDEN`, `BUSES_GOLDEN`, `COMPRESSOR_GOLDEN`, `PAN_GOLDEN`, `BALANCE_GOLDEN`, `PCM_ARENA_GOLDEN`, `WHOOSH_GOLDEN`, `CRACK_GOLDEN`, `SAW_LOOP_GOLDEN`. They were taken after the ramp fix.
- **engine-testkit `tests/audio.rs`:** passes, natively and in WebAssembly. The describe arms for the new commands run through engine-audio's tests, which pass.
- **engine-host:** `audio_load.rs` passes natively and in WebAssembly; `audio_hookup.rs` and `audio_output.rs` (native only) pass. `audio_device.rs` (the real default device, plays a quiet sine for 1 s) was not run.
- **Not run:** the browser's worklet (not built) and anything on a phone.
- **Mine, not asked:** the two code fixes above (which buses a cycle error names; the ramp's arithmetic).

- `engine/audio/tests/`: `config.rs`, `adapter.rs`, `voices.rs`, `buses.rs`, `compressor.rs`, `snapshots.rs`, `commands.rs`, `no_alloc.rs` (a counting allocator), `lifecycle.rs` (a fake context), `settings.rs`, `pan.rs`, `balance.rs`. Level tests play voices centred (both gains exactly 1) so levels read exactly; `pan.rs` and `balance.rs` test hard pans and balance. Goldens `VOICES_GOLDEN`, `BUSES_GOLDEN`, `COMPRESSOR_GOLDEN`, `PAN_GOLDEN` and `BALANCE_GOLDEN` were recorded on 2026-11-12.
- `engine/testkit/tests/audio.rs`: the sink.
- `engine/host/tests/audio_output.rs` (a fake device), `audio_hookup.rs` (`Game` and the runner on a fake device) and `audio_device.rs` (the real default device, 1 s, `harness = false`).

# Parts C and E, and part B's music loops

Design and sources: `docs/design/g-audio-ce.md`. **Decided:** `DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E, plus the music-loop slice of B" (the owner accepted every recommendation, M3C-Q1 to Q9, M3B-Q1 to Q4, M3E-Q1 to Q8). **Status:** built from Nov 11, 2026, on branch `track-g/m3`, one commit per step of the design's step plan. Each step was compiled and linted only when built (`cargo check` and `cargo clippy` with `--all-targets` on `engine-audio`, `engine-audio-worklet` and `engine-testkit`).

Where a step adds a `Command` or `Source` variant, the recording sink's `describe_command` in `engine/testkit/src/audio.rs` gains the matching arm in the same commit: it matches both enums exhaustively, so the workspace would not compile otherwise (a coordination ruling of Nov 11, not a design decision).

## Step 1: stereo sources, the stereo pan law, playback rate

**Decided** (M3C-Q9 (a), M3C-Q8 (a)): stereo sources panned by the spec's stereo law; a per-voice playback rate (pitch) with cubic interpolation.

- **Stereo buffers:** `Graph::add_pcm_stereo(samples)` takes interleaved left and right samples, before the graph starts, like `add_pcm`. `Source::Pcm` plays either kind.
- **Stereo pan:** a voice playing a stereo buffer is panned by the stereo-input law of Web Audio's `StereoPannerNode` (the same `balance_matrix` a bus's balance uses): the centre passes both sides through unchanged, and a hard pan folds both sides onto one. `Play`'s `pan` and `VoicePan` use it. Mono voices keep the equal-power law.
- **Playback rate:** `Command::VoiceRate { voice, rate }`. 1 is the source's own speed. It scales a sine's frequency and the speed a buffer is read at; noise is unchanged.

Mine, not asked:

- The cubic is the uniform Catmull-Rom spline through the two samples on each side of the read position (the standard formula, written from memory, no page opened: not confirmed against a source). Samples past either end of the buffer count as 0. On a whole-sample position the buffer is read exactly, so a rate of 1 gives part A's samples bit for bit.
- A rate change ramps over the ramp time like a gain, except on the voice's first frame, where it applies at once (so `Play` followed by `VoiceRate` at the same time starts at that rate with no glide).
- A rate that is not finite or not above 0 is refused and counted in `Stats::invalid`. There is no upper limit.
- A stereo voice's gain scales both sides. A trailing odd sample of a stereo buffer is dropped.
- `Play` did not gain a rate field: a separate command leaves every existing `Play` as it is.

Looping a PCM voice was not in the plan's steps; it was decided and built afterwards ("Looping recorded sounds", below).

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/stereo_rate.rs`; `VoiceRate` added to the round trip in `commands.rs`; a second test in `no_alloc.rs`.

## Step 2: the PCM arena

**Decided** (M3C-Q5 (a), M3C-Q7 (a)): PCM reaches a running graph through an arena reserved at start, filled by chunked write commands with ready and free; samples are i16 in an arena the game sizes (32 MB for harvest-1621); a load the arena can't fit is refused and counted.

- **The arena:** `AudioConfig::pcm_arena_bytes` (0 by default: the game sizes it), reserved once in `Graph::new` as i16 samples. `AudioConfig::pcm_buffers` is how many buffer ids exist.
- **Loading:** `Command::PcmReserve { buffer, frames, channels }`, then `Command::PcmWrite { buffer, offset, count }` in chunks, then `Command::PcmReady { buffer }`. `Command::PcmFree { buffer }` returns the space. `Sender::pcm_reserve`, `pcm_write`, `pcm_ready` and `pcm_free` send them; `Graph::pcm_write` is the same write for a caller that holds the graph (the sink, a worklet's message handler).
- **Playing:** `Source::Pcm` plays a ready arena buffer like any other, mono or stereo, at any rate. A sample is its i16 over 32768 (`sample_from_i16`; `sample_to_i16` goes the other way, rounding and clamping).
- **Counting:** a load that doesn't fit counts in `Stats::pcm_refused`; a PCM command out of turn counts in `Stats::invalid`. `Graph::pcm_ready` and `Graph::pcm_arena_free` report state.

Mine, not asked:

- **How samples travel.** A command is 64 bytes, too small for a chunk. So a `PcmWrite` command is followed in the queue by records of raw samples, 32 little-endian i16 to a record, at most 31 records (`PCM_CHUNK_SAMPLES` = 992 samples a command). `Producer::push_all` queues the command and its records so the graph sees all or none; `Graph::drain` takes them together. `Sender::pcm_write` takes as much of a slice as the queue has room for and returns the count (`pcm_write_leaving_room` the same, but leaving `command_room()` records free, as the loader does), so a loader calls it again with the rest after the graph has drained; a write that waits is not a drop. The copy work in one drain is bounded by the queue's size.
- **PCM commands are applied on arrival,** in the order sent, not at a frame; a time on one is ignored. So a `Play` sent after a `PcmReady` always finds the buffer ready.
- **The game picks buffer ids.** Buffers added before the start take the lowest unused ids in order (0, 1, 2, ... as in part A); arena loads use any other id below `pcm_buffers`. There is no reply channel from the graph, so the graph could not hand ids out.
- **A reserve command** (not in the design's list of write, ready and free) names the size, so the space is found once, before the first write.
- **Writes come in order:** each must start where the last ended, and `PcmReady` needs every sample written. So a ready buffer never plays memory left from an older buffer, and nothing has to be zeroed on the audio thread. A dropped chunk leaves the buffer unready (plays of it are invalid and silent).
- **The allocator** is first-fit over a list of free runs sorted by position; a freed run joins its free neighbours. The arena can fragment: a load is refused when no single run is long enough, even if the total free space is. Nothing compacts it.
- **Freeing a playing buffer** ramps its voices out over the ramp time; the space and the id return when the last has ended (about 5 ms). Until then a reserve under that id is invalid.
- **Buffers added before the start can't be freed** (their memory would be released on the audio thread). They stay f32, as in part A.
- Invalid: a reserve with 0 frames, a channel count other than 1 or 2, an id past `pcm_buffers` or an id in use; a write to a buffer that isn't loading, out of order or past its end; ready before full; a free of an empty id.
- A play of a buffer that isn't ready is invalid, as the design's test says.

Not built in this step: the worklet's entry point for a posted batch of records (the worklet crate is still a stub waiting for prototype 10); the host's hookup (`AudioSetup` has no arena size of its own, but it passes the `AudioConfig` through, so the fields reach the graph); a loader that slices decode, resample and write over frames (it needs `engine-audio-decode`, step 4, and comes with the host hookup).

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/pcm_arena.rs` (golden `PCM_ARENA_GOLDEN`, recorded 2026-11-12); the four commands added to the round trip in `commands.rs`; a third test in `no_alloc.rs`.

## Step 3: the synth kit

**Decided** (M3C-Q1 (a), M3C-Q2 (b)): patches as data from a fixed module set; PolyBLEP saw and square, sine and triangle exact; Cookbook biquads; automation curves that match Web Audio's `setValueAtTime`, `linearRampToValueAtTime`, `exponentialRampToValueAtTime` and `setTargetAtTime`; an LFO into gain and frequency. The game declares patches in `AudioConfig`, and `Play` names one.

- **Patches:** `AudioConfig::patches` lists `Patch`es; `Layout::patch(name)` gives a `PatchId`; `Source::Patch { patch, seed }` plays one. A patch with `seconds` ends by itself; without, it holds until stopped.
- **Modules** (`engine/audio/src/synth.rs`, `patch.rs`): oscillators (`Wave`: sine, triangle, saw, square; `wave_sample`), noise, biquad filters (`FilterKind`: lowpass, highpass, bandpass, notch; `biquad_coefficients`), automated values (`Param`, `ParamEvent`), an LFO (`Lfo`, `LfoTarget`), and the mix of layers.
- **Wave shapes** are Web Audio's ("Basic Waveform Phase", Editor's Draft of 6 November 2026, opened Nov 11): odd functions with a positive slope at phase 0.
- **Filters** use the Audio EQ Cookbook's coefficients (W3C Note, 08 June 2021, opened Nov 11) with `alpha = sin(w0) / (2 Q)`. **Q is the Cookbook's plain Q for every kind**, as the design's test needs (-3 dB at the cutoff with Q 0.707). Web Audio's own lowpass and highpass read Q in dB (same draft), so a port from Web Audio converts with `q_from_web_audio_db`.
- **Automation** follows the draft's formulas: a ramp runs from the previous event's time and value; an exponential ramp from 0 or across 0 holds, then jumps; a target closes on its value by `e^(-t / time constant)`; a ramp after a target takes the target's place.
- **Nothing allocates** when a patch voice starts or plays: every voice slot has state for the largest patch, made in `Graph::new`.
- **Filters follow the playback rate** (`DECISIONS.md`, 2026-11-12, "Track G, M3's demo: music prefill and rate on filters"; built Nov 12): a voice's rate scales every filter's cutoff (`Filter::hz`) as it scales the oscillators, so a patch at rate 0.5 keeps its timbre an octave down (its envelope, automation and LFOs keep their times, as "Mine, not asked" below says). M3's demo found it: at rate 0.5 the saw loop's strongest line stayed at 1,200 Hz, under a band-pass still at 1.5 kHz; now it is 600 Hz, under 750 Hz. A filter's other parameters are not frequencies: Q is a ratio (the Cookbook's `alpha = sin(w0) / (2 Q)`), and the kind is a choice, so they don't change. At rate 1 nothing changes: every golden is the same.

Mine, not asked:

- **A patch's wiring:** each layer is a source (oscillator or noise), an optional filter, then a gain with an optional LFO; the layers add, and the sum passes the patch's own gain envelope. Two oscillators through one filter are written as two layers with the same filter (the same sound, since the filter is linear).
- **PolyBLEP's form** is my derivation, not taken from a paper: each jump of 2 becomes two parabolas, one sample each side (`engine/audio/src/synth.rs`, module docs). I opened no source for it: not confirmed against the literature.
- **The LFO adds** its output times its depth to its target (a gain, or an oscillator's frequency in Hz), as a Web Audio oscillator connected to an `AudioParam` does. An LFO into frequency on a noise layer is refused. One LFO per layer.
- **The voice's playback rate is a patch's pitch:** it scales every oscillator's frequency, every noise layer's rate and (decided Nov 12, above) every filter's cutoff, but not the envelope's or automation's times, nor an LFO's rate (an LFO into frequency adds Hz before the rate scales them, so its depth does follow). A cutoff scaled past the clamp (0.49 of the sample rate) stays there. While a rate glides, the cutoff follows it on the filter's 16-frame update.
- **Noise:** each layer has its own PCG32 stream from the voice's `seed`. A noise `rate` below 1 draws new values that much less often, with a straight line between them (how a noise buffer sounds played slowly, which Meat Grinder's `burst` does); above 1 it skips values, up to 64 a frame.
- **Filter coefficients** are worked out again at most every 16 frames while the frequency or Q moves, and only when they changed. Frequency is clamped to [1 Hz, 0.49 of the sample rate] and Q to [0.001, 1000].
- **Exponential and target curves** are stepped by one multiplication a frame from a factor worked out when the piece starts, so no frame costs a `pow` or `exp`. Event times are rounded to whole frames.
- An oscillator's frequency below 0 counts as 0, and above half the sample rate as half.
- A config is refused for a patch with no layers, a length that isn't finite and above 0, events out of time order or before 0, values that aren't finite, a negative time constant, an exponential ramp to 0, or two patches of one name (`ConfigError::DuplicatePatch`).
- Only the four filter kinds above are built; the Cookbook's peaking and shelf filters (which need a gain) are not.
- Patch voices are mono.

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/synth.rs`, with goldens `WHOOSH_GOLDEN`, `CRACK_GOLDEN` and `SAW_LOOP_GOLDEN` (Meat Grinder's jump whoosh, bone crack and saw whine as patches; recorded 2026-11-12); a patch `Play` added to the round trip in `commands.rs`; a fourth test in `no_alloc.rs`; `a_patchs_rate_moves_its_filters_too` (added Nov 12, written first and seen failing, run Nov 12 natively and in WebAssembly, passing: the saw loop's strongest line is 1200 Hz at rate 1 and 600 Hz at rate 0.5, and its two saws keep their balance to within 5%; no golden plays a patch at a rate other than 1, so none moved). The alias bound for the 1760 Hz saw is 1e-4 (-80 dB) at the two lowest alias frequencies, 480 Hz and 1280 Hz; my arithmetic puts them near 2e-6 and 2e-5.

## Step 4: the decoder crate (decided Nov 11; not part of `engine-audio`)

**Decided** (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped format"), replacing Nov 9's "Ogg Vorbis through symphonia" (M3C-Q3 (a)) for effects:

- **Effects ship as their FLAC masters,** read by the engine's own reader. symphonia is not added now.
- **Music's format is Open:** it is decided once real music sizes are measured against the download budget.
- **The readers live in a new crate, `engine-audio-decode`** (the name M3C-Q4 (a) chose): the FLAC and WAV readers move there, unchanged, from `engine-agent`, so the asset tools and a game both depend on it. The track G main session makes that move; it is not built on the M3 branch.

`engine-audio` itself reads no files and depends on no decoder: steps 5 to 9 and the looping voices take decoded samples. What is still to build between the two crates is the loader: read a file with `engine-audio-decode`, convert its rate with `resample_i16` (step 5), and send the samples to the arena in slices across frames (`Sender::pcm_reserve`, `pcm_write`, `pcm_ready`). It comes with the host hookup. The FLAC reader decodes a whole file at once, which suits effects; streamed music would need a reader that hands out a frame at a time, which waits on the music format.

## Step 5: sample-rate conversion at load

**Decided** (M3C-Q8 (a)): resample once, on the game thread, after decoding, with our own windowed-sinc code.

- `resample(input, channels, from_rate, to_rate)` converts a whole interleaved f32 buffer; `resample_i16` does the same for the arena's samples; `Resampler` converts a stream a chunk at a time (for music decoded ahead, step 6), with the same samples however the input is cut. `resampled_frames(frames, from, to)` is the length: the ratio rounded to nearest. Equal rates return the input exactly.
- It runs on the game thread and allocates; nothing of it is in the graph.

Mine, not asked:

- **The filter:** a sinc low-pass at 0.94 of the lower rate's half, under a Kaiser window (beta 9) spanning 32 zero crossings each side: 64 input frames per output going up, about 70 going down from 48 to 44.1 kHz. By the Kaiser formulas (from memory, no page opened: not confirmed) that is about 90 dB of rejection and a pass band flat to about 18.7 kHz for 44.1 kHz material. **Not measured.** The tests ask for an error under 1e-3 (-60 dB) on tones, to be tightened after the first run.
- Positions are exact fractions (the rates over their greatest common divisor), so nothing drifts. Weights are tabulated per fraction when there are at most 2048 of them (160 for 44.1 to 48 kHz) and worked out per output otherwise.
- Each set of weights is scaled to add up to 1, so a constant level is unchanged.
- Past either end the input reads as silence, so the first and last 35 or so frames fade slightly.
- `resample_i16` rounds and clamps (a full-scale input can overshoot between samples).

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/resample.rs`.

## Step 6: music streams

**Decided** (M3C-Q6 (b)): effects are decoded into memory; music is decoded ahead by the game thread into a ring per stream in the graph (2 s by default, a game setting); an underrun plays silence, is counted, and recovers.

- **Players as data:** `AudioConfig::music` lists `MusicDesc`s (name, bus, stems, `ring_seconds`). Each gets a ring of i16 frames in `Graph::new`; a frame is a left and right sample for each stem, so stems share one playhead. `Layout::music`, `music_stems` and `music_ring_frames` look them up.
- **Stream commands** (applied on arrival, in order, like the PCM commands): `Command::MusicTrack { player, track }` starts a new piece (stops the player, empties the ring, rewinds the playhead, sets the loop and beat grid); `Command::MusicWrite { player, count }` adds samples, which follow it in the queue as a `PcmWrite`'s do (`Sender::music_write`, or `Graph::music_write` for a caller that holds the graph); `Command::MusicEnd { player }` says the stream has ended.
- **Transport commands** (`Command::Music { when, action }`, timed like any command): `MusicAction::Play` and `MusicAction::Stop { seconds, curve }`.
- **Underruns:** a playing player whose ring runs dry plays silence and counts one in `Stats::music_underruns`. It makes no click: the player fades out over the last ramp's worth of frames in the ring and back in when frames arrive. The playhead waits, so the beat grid stays on the music. After `MusicEnd` the ring plays out at full level and the player stops, with no underrun.
- **Feeding:** `MusicFeeder` (game thread) reads a `MusicSource` (decoded i16 frames at the device's rate) ahead and queues them, as far as the ring has room and within a budget of frames a call. It needs how many frames have left the ring: `Graph::music_taken`, or from another thread `MusicMeter` (`Graph::music_meter`), which the graph updates at the end of every block.
- **The feeder spreads a big fill** (`DECISIONS.md`, 2026-11-12, "Track G, M3's demo: music prefill and rate on filters"; built Nov 12): `MusicFeeder::pump` never fills the queue's last `Sender::command_room()` records, so the commands a game sends after it (a stem mute, `Play`) always fit. What doesn't fit waits in the feeder and goes on the next calls. M3's demo found the need: filling a 2 s ring of three stereo stems in one call queued 84,645 frames, filled the host's 16,384-record queue, and the mute and `Play` sent next were dropped. `Sender::music_write` itself still fills the queue to the brim; only the feeder leaves room.

Mine, not asked:

- A player's frame format (stems interleaved in one ring) and the 32-stem limit (`MOST_STEMS`, Godot's cap, which the design cites).
- **`taken` counts every frame that leaves a ring,** played or thrown away, and never resets. So a feeder's "written minus taken" is the ring's fill at every moment, across stops and new tracks.
- Samples written to a full ring are dropped and counted in `Stats::music_dropped`.
- The fade around an underrun is as long as the config's ramp (5 ms by default) and linear.
- `Stop` fades over its `seconds` or the ramp time, whichever is longer, then empties the ring. `FadeCurve::EqualPower` (the default) moves the gain's square as `from^2 cos^2 + to^2 sin^2` of a quarter turn; `Linear` is a straight line. A stop during an underrun ends at once.
- A new track leaves the player stopped: it plays on the next `Play`.
- `MusicTrack`'s positions are frames at the device's rate from the first frame fed. In this step the graph uses them only to keep the playhead's position (it wraps from `end` to `start` when looped); the feeder writes the frames in that order.
- `MusicSource` hands out frames already at the device's rate: decoding and `Resampler` sit behind it.
- Invalid: a stream or transport command for a player that doesn't exist, a looped track whose end is not after its start, a `MusicWrite` given to `Graph::send` (it has no samples there).
- **The room the feeder leaves** (`Sender::command_room`) is `PENDING_CAPACITY` (1024) records, or half the queue if the queue is smaller than 2048. Why 1024: every command other than the stream commands waits in the graph's list of pending commands, which holds 1024; a drain that brings more than that drops the rest (`Stats::dropped`) whatever room the queue had. So 1024 free records is room for every command the graph could take in one drain. In the host's queue that leaves 15,360 records, about 476,000 samples (some 79,000 frames of three stereo stems), for music in one call. Half of a small queue keeps music moving through the small queues tests use. The PCM loader leaves the same room since 2026-11-12 (`Sender::pcm_write_leaving_room`; `DECISIONS.md`, 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos", M3 loader headroom). A load and a fill in the same frame still share the rest of the queue, and each leaves the room, so commands after both fit.

Not built in this step: loop points and crossfaded seams in the feeder, stem gains, crossfades between players, the beat grid's quantized transitions (all step 7); the host's hookup (handing the game a `MusicMeter`, and on the web posting the counts back from the worklet) is `engine-host`'s and the worklet's.

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/music_stream.rs`; the music commands added to the round trip in `commands.rs`; a fifth test in `no_alloc.rs`. Added Nov 12, written first, run Nov 12 natively and in WebAssembly, passing: `a_full_prefill_leaves_room_for_the_commands_after_it` in `music_stream.rs`, and `a_full_music_prefill_leaves_room_for_the_commands_after_it` in `engine/host/tests/audio_hookup.rs` (native only, through the runner on the fake device).

## Step 7: the music player (part B's music-loop slice)

**Decided** (M3B-Q1 (c), Q2 (b), Q3 (a), Q4 (a)): loops and crossfades; synchronized stems on one shared playhead, with per-stem gain; transitions quantized to the next beat, bar or end, on a beat grid per music player; loop start and end in samples with an optional crossfade, passed by the game; crossfades equal-power by default, linear as an option.

- **Stems:** a player's stems are one frame in one ring, so they cannot drift. `MusicAction::StemGain { player, stem, gain, seconds, curve }` fades one; at a gain of 0 it keeps playing silently, so it comes back in at the playhead.
- **Crossfades between pieces:** `MusicAction::Gain { player, gain, seconds, curve }` fades a player; two players faded opposite ways are a crossfade. `FadeCurve::EqualPower` keeps the sum of the two players' power level; `FadeCurve::Linear` dips in the middle.
- **Loop points:** `MusicTrack::looped(start, end)`. The feeder makes the loop: on reaching `end` it seeks its source back to `start`, so each pass is exactly `end - start` frames and the seam is sample-exact. `MusicFeeder::crossfade(frames, curve)` mixes the frames after `end` (the old pass's tail) under the start of the new pass, as Meat Grinder's title song does (`loopAt` and `xfade`).
- **The beat grid:** `MusicTrack::grid(bpm, beats_per_bar, first_beat)`. Beat `n` is at `first_beat + round(n * 60 * rate / bpm)` frames.
- **Quantized transitions:** `Command::Music { when, action }` with `MusicWhen::Beat(player)`, `Bar(player)` or `End(player)` waits for that player's playhead and applies the action on the exact frame, whichever player the action is for. `End` is a looped track's loop end, or an unlooped track's `end`.

Mine, not asked:

- **How a quantized command lands on its frame.** It is looked at on its own time, then waits on the named player as a count of frames that player still has to play. At the start of each piece of a block, waiting commands that come due within the block (and whose frames are already in the ring) are moved into the timed queue at their exact frame. So an underrun moves the landing with the music. Up to 16 commands wait on one player (`MOST_CUES`); more are dropped and counted in `Stats::dropped`.
- **"Next" is after the playhead:** a command that arrives exactly on a beat waits for the one after.
- **In a looped track,** a beat or bar that would fall at or past the loop's end is counted on from the loop's start (the loop's end and start are the same moment).
- **Nothing to wait for applies at once:** the named player is stopped, or (for beat and bar) has no grid or a grid finer than a frame. An unknown player is invalid.
- **Commands still waiting when their player stops, plays out or changes track** apply then, at the end of that piece of the block (up to one block, 2.7 ms at 48 kHz, after the last frame). This is also how `End` works for an unlooped track whose `end` was not given.
- **Every music fade takes at least the ramp time,** so none clicks. A gain set while the player is stopped applies at once. Stem and player gains only move while frames play.
- **The seam's crossfade** runs from the old pass alone at the first frame to the new pass alone after `frames` frames; its samples are rounded and clamped to i16. Its tail is read from the source in one go at the seam, over the feeder's budget for that call. Frames the source doesn't have past the loop's end are silence. A source that ends before the loop's end just ends.
- The feeder needs `MusicSource::seek` for loops; a source that can't seek can't loop.

Not built: sections within one piece and transitions between them (Godot's `AudioStreamInteractive` clips); the wider part B (the look-ahead sequencer). Neither was asked for this slice.

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/music_player.rs`; the new actions and "when" values added to the round trip in `commands.rs`; a sixth test in `no_alloc.rs`.

## Step 8: positional audio as pure functions

**Decided** (M3E-Q1 (a) to Q7): pure functions in `engine-audio` (listener and emitter in, gain and pan out); one 3D model as in Web Audio, with a 2D helper on the M8 plane; the spec's linear, inverse and exponential distance models plus a custom curve and an audible-range cut-off, defaulting to inverse with ref 1 and rolloff 1; equal-power panning with a rear cue (a few dB down and a low-pass) and a pan-strength setting; the listener follows the camera, passed in by the game each frame; a per-emitter occlusion amount the game sets, plus an optional distance low-pass; no Doppler.

- `spatialize(&Listener, &Emitter, &SpatialSettings) -> Spatial { gain, pan, lowpass_hz }` (`engine/audio/src/spatial.rs`). `azimuth` and `distance_gain` are its two halves.
- **Direction** is the spec's "Azimuth and elevation" algorithm (Editor's Draft of 6 November 2026, opened Nov 11): 0 ahead, 90 right, -90 left. Height is left out. The pan is the spec's equal-power `x = (azimuth + 90) / 180`, with a source behind folded into the front as the spec does, so a source at 90 degrees is fully on one side.
- **Distance** is the spec's `DistanceModelType`: linear `1 - f (clamp(d, ref, max) - ref) / (max - ref)`, inverse `ref / (ref + f (max(d, ref) - ref))`, exponential `(max(d, ref) / ref)^-f`, with the spec's special cases (a reference of 0, a reference equal to the max).
- `Listener::on_plane(position, facing, PlaneY)` and `plane_point(point, PlaneY)` place a listener and emitters on a 2D plane.

Mine, not asked (all are fields of `SpatialSettings`, so a game changes them without code):

- **The rear cue's amounts:** -3 dB and a 4,000 Hz low-pass for a source straight behind, growing from nothing at the sides in a straight line of angle (in dB and in octaves). The design said "a few dB down and a low-pass" and that the amount was not sourced.
- **Occlusion's mapping:** a fully occluded source is -12 dB with a 1,000 Hz low-pass; a part of that for a part, in dB and in octaves.
- **The distance low-pass** (off by default) closes from open at the reference distance to its cutoff at the max distance, in octaves of the way.
- **One low-pass per voice:** the lowest of the three cutoffs wins; the gains multiply. `LOWPASS_OPEN` (20 kHz) means no filter.
- **The audible-range cut-off:** past the max distance the gain falls in a straight line to silence over `cutoff` more distance (0: silent at once, with the voice's own gain ramp keeping it click-free). The default max distance is the spec's 10,000, and there is no cut-off unless the game sets one.
- **The custom curve** is points of (distance, gain) read in straight lines, flat past both ends.
- **Pan strength** multiplies the pan (clamped to 0 to 1).
- **The plane helper asks which way the plane's second axis points** (`PlaneY::Up`: away, as on a map with maths axes; `PlaneY::Down`: screen axes), because M8's plane has axes the game names and left and right depend on it. The listener takes a facing direction, not a yaw angle, since M5's yaw convention is still Open.
- Where the spec's algorithm has no answer (the source at the listener or straight above it, forward and up in line) the direction is straight ahead. A position that isn't finite gives silence in the centre.
- Positions are `[f32; 3]`; the maths is f64 through the pinned `libm`.

Not built: the spec's cone (directional emitters); HRTF (the design keeps it as a later option).

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/spatial.rs`.

## Step 9: the `Spatializer` helper and the voice low-pass

**Decided** (M3E-Q1 (a), Q5 (a), Q8 (a)): a `Spatializer` helper the game ticks each frame, which sends gain and pan commands only when they change; the listener follows the camera, passed in by the game; out-of-range loops keep playing silently and the voice cap handles crowding.

- **`Spatializer`** (`engine/audio/src/spatializer.rs`, game thread, plain data): `set_listener`, then for each placed voice `play` (through a `Sender`: the voice starts at its placed gain and pan, low-passed from its first frame) or `track` (a voice the game started itself with `place`'s values), `set_emitter`, `set_gain`, `forget`. `update(sink)` works every voice out with `spatialize` and sends `VoiceGain`, `VoicePan` and `VoiceLowpass` for the values that changed. The sink is a `Sender` or any function taking a command (`CommandSink`), so it runs the same in the recording sink.
- **The voice low-pass** (`Command::VoiceLowpass { voice, hz }`, `engine/audio/src/lowpass.rs`): the Cookbook low-pass at a Q of 1 over root 2 on any voice (mono or stereo, buffer, patch or test source). At or above `LOWPASS_OPEN` (20 kHz) the voice is not filtered and its samples pass exactly.

Mine, not asked:

- **A third command.** The decision says "gain and pan commands"; the rear cue, occlusion and distance low-pass it also decided need a per-voice filter, so the helper sends a low-pass cutoff too.
- **When a value is sent again:** a gain that moved by more than 1% of itself (about 0.09 dB) or to or from silence; a pan that moved by more than 0.005; a cutoff that moved by more than 2% or opened or closed. Smaller moves wait until they add up. A command the queue refuses is sent at the next update.
- **Click-free low-pass changes:** the cutoff ramps over the ramp time (coefficients every 16 frames); a filter coming in on a playing voice is faded in over the unfiltered signal across the ramp time, and faded out when it opens; on a voice's first frame it applies at once. A cutoff that isn't finite and above 0 is refused and counted.
- **The helper can't know a voice has ended** (the graph tells the game nothing back), so the game calls `forget`; commands for a voice that has ended do nothing.
- `track` assumes the voice was started with `place`'s gain and pan and no low-pass.
- The helper's commands are untimed (they take effect at the next block).

Not built: virtual voices (the design's M3E-Q8 (b), kept for later if stealing can be heard); the host's hookup of a camera to the listener (the game passes the listener in).

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/spatializer.rs`; `VoiceLowpass` added to the round trip in `commands.rs`; a seventh test in `no_alloc.rs`.

## Step 10 and what waits on other crates

- **Step 10, the demo document** (`examples/audio-test` gaining a hunt scene and a music panel), is not built here: it comes from the coordinating session.
- **`engine-host`** starts the graph with part A's `AudioSetup`: the config's new fields (`pcm_arena_bytes`, `pcm_buffers`, `patches`, `music`) reach the graph through it unchanged, and the `Sender` it hands the game carries every new command. The report back, the larger queue and the loader came later: "The report back from the audio thread", "The host hookup" and "The loader", below.
- **`engine-audio-worklet`** is still empty, waiting for prototype 10 and for a way to give the worklet the game's config. The two messages it needs (a posted batch of records in, the report back) are built in `engine-audio`: "The worklet side", below.
- **The decoder** (step 4) is decided: effects as FLAC through the engine's own reader in `engine-audio-decode`; music's format is Open ("Step 4", above).

## Tests for parts C, E and B's slice (first run 2026-11-12)

`engine/audio/tests/`: `stereo_rate.rs`, `pcm_arena.rs`, `synth.rs`, `resample.rs`, `music_stream.rs`, `music_player.rs`, `spatial.rs`, `spatializer.rs` (new), and additions to `commands.rs` and `no_alloc.rs`. Goldens `PCM_ARENA_GOLDEN`, `WHOOSH_GOLDEN`, `CRACK_GOLDEN` and `SAW_LOOP_GOLDEN` were recorded on 2026-11-12 with part A's ("First test runs", above).

## Looping recorded sounds

**Decided** (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped format"): a recorded sound can be started as a loop. **Status:** built Nov 11 after the nine steps above; its tests ran on 2026-11-12 and pass.

- `Source::PcmLoop { buffer }` plays a whole buffer round and round, mono or stereo, from the arena or added before the start, until the game stops the voice. `Source::Pcm` still plays once. Everything else about the voice is the same: gain, pan, playback rate, the low-pass, the voice cap and stealing, and a `Spatializer` can place it (so an emitter out of range keeps looping silently, M3E-Q8 (a)).
- Stopping is `Command::Stop` (a ramp out, as for any voice). Freeing its arena buffer ramps it out first, as for any voice.

Mine, not asked:

- **What happens at the seam.** The frame after the last is the first. Nothing is crossfaded, smoothed or trimmed. So the loop has exactly the step the samples themselves have from their last frame to their first: none for material cut to loop, a click for material that wasn't. The engine adds no step of its own.
- **With a rate other than 1.** The read position moves by the rate each frame; on passing the end it has whole buffer lengths taken off it, so it keeps the part of a frame it was at. The loop is therefore exactly the buffer's length over the rate long, and never drifts or snaps back to the first frame. Between samples the buffer is read with the same cubic as a one-shot, but the cubic's neighbours wrap round the seam (the last frame's right-hand neighbours are the first frames, the first frame's left-hand neighbour is the last). A one-shot reads silence past its ends; a loop reads the loop. So the seam is interpolated like any other place in the buffer.
- A rate change ramps as for any voice, and the loop keeps its place.
- A rate larger than the whole buffer wraps as many times as it must each frame. A buffer with one frame is a steady level. A buffer with no frames ends at once.
- It is a second `Source` variant, not a field on `Source::Pcm` or a new command: every existing `Play` stays as it is, and a loop is a loop from its first frame.
- A loop can't be turned into a one-shot (or back) while it plays.

Not built, by decision (`DECISIONS.md`, 2026-11-11, "the modules' second passes", M3, looped recordings): **loop points inside a buffer** and **a crossfade at the seam**. A recorded sound loops as a plain whole buffer, and looping files are delivered cut to loop; long beds use the music player's loop points and seam crossfade, and a crossfade is added to the loader only if generated effects turn out not to loop cleanly.

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/pcm_loop.rs`; a looped `Play` added to the round trip in `commands.rs`; an eighth test in `no_alloc.rs`.

## The report back from the audio thread

**Decided** (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped format"): the host and the browser's worklet gain a small per-frame report (counters and ended voices), built with the host hookup. **Status:** built Nov 11 for the native host; tests ran on 2026-11-12 and pass. The worklet's side is "The worklet side", below.

- **`Report`** (`engine/audio/src/report.rs`): `frame` (frames rendered), `stats` (the graph's `Stats`), `music_taken` (each music player's frames taken: what a `MusicFeeder` needs; `Report::taken(player)`), `ended` (the voices that stopped playing since the last report, each once, in order) and `ended_lost`.
- **The channel:** `report_channel(music_players)` gives a `ReportWriter` for the audio thread and a `ReportReader` for the game thread. `Graph::report(&mut writer)` writes after a render; `ReportReader::read(&mut report)` reads once a frame.
- **Through the host, natively:** the output's callback writes the report after every render, the runner reads it each frame after the draw, and the game gets it in `Game::audio_report(&Report)` (`NativeOutput::read_report` for a game that drives the output itself). A failed output sends none.
- **`Spatializer::forget_ended(&report.ended)`** drops the voices a report says have ended, so the game no longer calls `forget` for voices that end by themselves.

Mine, not asked:

- **What counts as ended:** a voice whose slot was freed (it played out, its stop or steal ramp finished, it was cut for room, its arena buffer was freed) and a voice that never started because its `Play` was refused (an unknown bus, a buffer that isn't ready, an unknown patch, no slot). So anything waiting on a voice id is always let go.
- **The channel is atomics only:** neither end blocks, locks or allocates. Counters are read one by one, so one may be a block newer than another. `MusicMeter` stays as a second way to read frames taken.
- **Ended voices** go through a ring of 1024 ids (`ENDED_RING`). While nothing reads, the graph keeps up to 256 more (`ENDED_STAGED`) and counts the rest in `ended_lost`; a game that sees `ended_lost` move should not trust its own list of live voices (and `Spatializer::forget` is still there).
- A report is as old as the last audio callback, so `music_taken` can be a few milliseconds behind: a feeder then thinks the ring slightly fuller than it is, which is the safe side.
- The report also has a byte form (`Report::write_bytes`, `read_bytes`, little-endian) for the worklet's message.
- `Graph::take_ended` gives the same list to a caller that holds the graph (the recording sink).

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/report.rs`; a ninth test in `engine/audio/tests/no_alloc.rs`; two tests added to `engine/host/tests/audio_hookup.rs`.

## The host hookup

**Decided** (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped format"): a larger command queue in the host, sized at the hookup; the report back is built with it. **Status:** built Nov 11, natively; tests ran on 2026-11-12 and pass.

- **What a game needs to feed music is in its hands:** the rate in `AudioInfo` (to size a `MusicFeeder` from its own config: `Layout::music_ring_frames`), the `Sender`, and each frame's `Report::taken(player)` in `Game::audio_report`.
- **The command queue holds 16,384 records** (`engine_host::audio_native::QUEUE_CAPACITY`; it was 1024).

Mine, not asked:

- **The queue's size, by arithmetic, not measured.** A record is 64 bytes, so the queue is a mebibyte, made once. Samples travel 32 to a record with one command in every 32 records, so one game frame can push about 508,000 samples: over five seconds of 48 kHz stereo. At 60 frames a second that would fill a 32 MB arena in about half a second, and it prefills a two-second ring of four stereo stems in two frames. The audio callback copies at most that mebibyte in one drain; how long that takes on the minimum phone is not measured. The loader's own budget, not the queue, is what bounds a frame's work.
- The size is a constant in the host, not a game setting.
- The game is given the report, not a `MusicMeter`: the report also works where the graph is in another memory (the web), and it is one thing to learn.

Tests (written first; first run 2026-11-12, passing: "First test runs", above): two more tests in `engine/host/tests/audio_hookup.rs` (a 300,000-sample load in one call; music fed for a second from the report with no underrun).

## The loader

**Decided** (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped format"): effects ship as their FLAC masters, read by the engine's own reader in `engine-audio-decode`; (Nov 9, M3C-Q5 (a) and Q8 (a)) they reach the arena in bounded chunks after our own resampler. **Status:** built Nov 11; tests ran on 2026-11-12 and pass.

- **`engine_host::audio_load::SoundLoader`:** `load(buffer, bytes)` queues a FLAC or WAV file's bytes for an arena buffer id; `pump(&mut sender, budget)` once a frame does that frame's share and returns the loads that ended (`LoadDone::Loaded { buffer, frames, channels }` or `LoadDone::Failed { buffer, why }`); `pending()` counts what is left.
- A file is read with `engine-audio-decode`, converted to the graph's rate with `Resampler` (step 5), turned to i16 and sent with `Sender::pcm_reserve`, `pcm_write_leaving_room` and `pcm_ready` (step 2). Mono and stereo. **Headroom** (`DECISIONS.md`, 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos", M3 loader headroom): the samples never fill the queue's last `Sender::command_room()` records (1024 in the host's queue), and what does not fit is sent over the next frames, as the music feeder does, so a command the game sends after a big load in the same frame is not dropped. Tests: `audio_load.rs` `a_big_load_leaves_room_for_the_commands_after_it` and `audio_hookup.rs` `a_big_sound_load_leaves_room_for_the_commands_after_it`, written first and seen failing (the command after the load was dropped), then passing on 2026-11-12, natively and (`audio_load.rs`) in WebAssembly.

Mine, not asked:

- **Where it lives: `engine-host`** (my proposal). `engine-audio` reads no files and gains no dependency; `engine-audio-decode` knows nothing of the graph. The host already depends on `engine-audio`, and now on `engine-audio-decode`. It is plain game-thread code and builds for the web too.
- **The slices.** Loads run one at a time, in the order asked. A call to `pump` either reads one file (whole, and nothing else that call) or converts and sends up to `budget` frames of files already read, 4096 at a step, as far as the queue has room; what the queue can't take waits for the next call.
- **Reading a file is one slice however long the file is.** `engine-audio-decode` reads a whole file in one call, so the budget can't shorten it: a long file stalls the frame it is read in. This is the one place the loader does not keep its promise; see the question in the report (a reader that hands out a block at a time, or reading on another thread natively).
- **The format is told from the bytes:** a file that starts `fLaC` is FLAC; anything else is read as WAV.
- **Failures come before anything is sent:** bytes that don't read, no frames, or more than two channels. The arena is untouched.
- **`Loaded` means sent, not arrived.** If the arena had no room the graph counts it in `Report::stats.pcm_refused` (and the later writes in `invalid`); the loader isn't told which buffer. A game should size its arena so that doesn't happen, and can watch the counters.
- The loader never frees or replaces a buffer: the game sends `PcmFree` itself.
- The file is held decoded as f64 samples (as `engine-audio-decode` gives it) while it loads.

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/host/tests/audio_load.rs`. It reads `engine/audio-decode/tests/fixtures/audio/tones.flac` (the ComfyUI-written file that crate's own tests use) and WAV files it makes itself.

## The worklet side

**Decided** (`DECISIONS.md`, 2026-11-09, "Track G, M3 audio part A": the web output is a second small wasm module in an AudioWorklet with no shared memory, proved first by prototype 10; 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped format": the worklet gains the report). **Status:** the two messages are built and tested headless in `engine-audio` (Nov 11; tests ran on 2026-11-12 and pass, natively and in WebAssembly). **The worklet module itself is not built:** `engine-audio-worklet` is still empty, and says why.

Built (pure code in `engine-audio`, the same on every target):

- **Commands in, as one message.** On the game's side `Consumer::take_batch(&mut bytes)` empties the command queue into bytes: every record, with the sample records that follow PCM and music writes. In the worklet `Graph::receive(&bytes)` takes them. It is the same code path as `Graph::drain` on the same records, so a posted batch plays the same samples as the native queue.
- **The report back, as one message.** In the worklet `Graph::fill_report(&mut report)` then `Report::write_bytes(&mut buffer)`; on the game's side `Report::read_bytes(&bytes)`.

Mine, not asked:

- A batch is whatever the queue held: there is no size limit of its own, so it is bounded by the queue (a mebibyte in the native host). A write command and its sample records are queued together, so a batch never ends between them.
- A damaged batch never panics: bytes past the last whole record, a record that doesn't decode, and a write whose sample records were cut off are each counted in `Stats::invalid`.
- The report's byte form is little-endian: frame, six counters and `ended_lost` as u64; the counts of music players and ended voices as u32; then each player's frames taken (u64) and each ended voice (u32). 72 bytes plus the lists.
- `fill_report` and `receive` don't allocate (given a report whose lists have grown), so both can run on the audio rendering thread.

Not built, and what each waits for:

1. **The worklet module's exports** (`engine-audio-worklet`): init, render a block, take a batch, give the report. They need a graph, and a graph needs the game's `AudioConfig` inside the worklet's memory. **The config has no byte form,** and nothing decided says how it gets there: a question for the owner (in the report).
2. **Prototype 10's result:** whether the module-in-a-worklet path works on the iPhone, or the decided fallback (cpal's main-thread output) is taken. Not run yet.
3. **The xtask build step, `worklet.js` and the web glue in `engine-host`** (creating the context, the unlock on a gesture, posting batches each frame, reading report messages into `Game::audio_report`): approved with part A, waiting for the prototype.
4. **How large a posted batch may be on the iPhone** before the rendering thread glitches while copying it: the design's own risk, to be measured with the prototype. The native queue's size was not chosen with it in mind.

Tests (written first; first run 2026-11-12, passing: "First test runs", above): `engine/audio/tests/worklet_batch.rs`; a tenth test in `engine/audio/tests/no_alloc.rs`.

## 3d step 1: sections and the transition matrix (Nov 12)

`engine/audio/src/sections.rs`; `DECISIONS.md`, "3d's remaining parts, the design questions" (Q1: a full transition matrix; Q4: positions predicted from the grid); design `docs/design/3d-audio-rest.md`.

- **`Score`:** one piece's `Section`s, each a looped run of frames on one beat grid (`bpm`, `beats_per_bar`, `first_beat`), and a `Transition` for every ordered pair of different sections. `Score::rule(from, to, ..)` sets one pair; `Score::rest(..)` fills the pairs still empty; `Score::check` refuses a score with a missing rule (`ScoreError::MissingRule`), an empty or duplicate section, a bad grid, or a fade that isn't finite and at least 0.
- **`Transition`:** `when` (`Quantize::{Now, Beat, Bar, End}`, on the playing section's grid; `End` is its loop seam), `fade` (`Fade::Cut`, `In(s)`, `Out(s)`, `Cross(s)`), `curve` (equal power by default) and `enter` (`Enter::Start`, `Same`: as far in as the old section had played at the landing, wrapped to the new one's length; `Previous`: where the new section was last left, its start if it never played).
- **`Conductor`:** plays a score on two music players in turn. A player is fed seconds ahead, so one player can't jump sections on a beat: the incoming section is fed to the idle player, which starts on the frame the old one stops on, through the graph's existing quantized commands (`Play`, `Gain`, `Stop` with `MusicWhen` on the old player). `Conductor::go(to, clock)` returns a `Plan` (a `Feed`, then commands with times). The commands are timed `lead` ahead of the clock (0.1 s by default) so they and the new player's first frames reach the graph first.
- **Predicting the landing:** the old player's position comes from its taken frames (`Clock { now, taken }`) and the landing from the graph's own arithmetic (`music::frames_until`, moved out of `MusicPlayer` unchanged so both use one function). It is exact unless the music underruns between the ask and the landing.
- **One change at a time:** a change asked for before the last has landed and faded waits; the latest ask wins, and `Conductor::update(clock)` starts it once the last has sounded. Asking for the section playing or coming in does nothing (and cancels a waiting ask).
- **Feeding:** `Conductor::feeding(clock)` says which players to pump: the playing one, and an outgoing one until its fade has played. A stopped player isn't fed, so its ring is empty when it is reused and its taken frames count only what it played.
- **`Command::MusicEntry { player, position }`** (new, additive): sent after `MusicTrack`, it starts the stream part-way into the track, with the loop, grid and end where the track puts them. Valid only on a stopped, empty player and before a known end. `MusicFeeder::start_at(sender, track, entry)` sends both (`start` is `start_at` with 0) and holds back frames until the entry is queued. The sink describes it as "music N enters its track at P".
- **Tests:** `engine/audio/tests/sections.rs` (written, not run): the matrix check, landing on the bar's own frame (trait 27's "lands on the next marker"), entering the same place and the previous place, landing at the end, a crossfade ending on the new section alone, waiting changes, the feeding rule, and the sink's description.

## 3d step 2: the music director (Nov 12)

`engine/audio/src/director.rs`; `DECISIONS.md`, "3d's remaining parts, the design questions" (Q2: a director in the simulation; Q3: position curves in the director).

- **`Director<E>`** runs once per fixed step on the game thread, from the step's outbox events (`E`, the game's event type), named values (`&[(&str, f32)]`) and the listener's position, and returns a `Cue`: the conductor's `Plan` if a change starts (applied first), stem-gain commands, and stinger `Hit`s. The same inputs give the same commands, so it replays. It owns the [`Conductor`].
- **Event rules** (`on(event, section)`): an event in the step asks for the section; the last matching event wins.
- **State rules** (`when(value, Condition::{Above, Below}(t), section)`): ask on the edge, the step the condition becomes true, so a state that holds doesn't undo an event. A value missing from a step doesn't hold. Event rules win over state rules in the same step.
- **Stingers** (`stinger(event, Quantize, sound)`): the event yields `Hit { sound, at }`, the device frame of the sounding section's next beat, bar or end at least the lead ahead, from `Conductor::next` (the graph quantizes only music actions, so a stinger is timed by prediction, Q4). Before a change lands, the outgoing section is the one sounding; stingers are worked out after the step's change is asked for.
- **Stem curves** (`curve(StemCurve { stem, input, points })`): a stem's linear gain as a piecewise-linear curve of `Input::Distance(point)`, `X` or `Y`, holding past its ends. Whenever the gain moves by more than 1e-4 it is sent to both players as a linear `StemGain` ramp of one step, so the idle player already has it when it comes in. Curves must be finite and increasing, with gains of at least 0.
- **Tests:** `engine/audio/tests/director.rs` (written, not run): event and state rules, edges, events over state, unknown sections and bad curves, curve shape, gains sent only on change and to both players, stinger timing on the bar, and a sink test of a stem following the listener's distance (trait 27's position fade).
- **Also in `sections.rs` for this step:** `Conductor::next(when, clock)`, the outgoing section and the predicted landing frame it needs.

## 3d step 4: speech from sampled syllables (Nov 12)

`engine/audio/src/speech.rs`; `DECISIONS.md`, "3d's remaining parts, the design questions" (Q5: sampled syllables).

- **`Speaker::new(samples, bus)`:** a character's syllable set (loaded PCM buffers) and the bus it speaks into; `None` for an empty set.
- **`Speaker::pick(roll)`:** a sample from the set, never the one picked last (trait 28), spread evenly over the other `n - 1`; a set of one repeats because it must. The roll is a number the caller derives (step 6 hashes it from the line), so the same rolls pick the same samples.
- **`Speaker::say(sink, voice, Syllable { sample, rate, gain }, at)`:** plays the sample as a mono, centred voice (`voice` is a fresh id from the game's `Sender`) and sends its `VoiceRate` with it, so the pitch holds from the first frame. Any `CommandSink` takes the commands: a `Sender`, or a closure in tests.
- **`Speaker::hush(sink)`:** stops the voices it may still be sounding, for a skipped line; it keeps the last `SPEAKER_VOICES` (8), since syllables are a fraction of a second long.
- **Tests:** `engine/audio/tests/speech.rs` (written, not run): no speaker without samples, never the same sample twice in a row over sets of 2 to 5, a set of one, the same rolls give the same picks, a syllable's length at rates 1 and 2 through the sink, and a hush stopping the eight kept voices.

## 3d step 6: voices and moods (Nov 12)

`engine/audio/src/speech.rs`; `DECISIONS.md`, "3d's remaining parts, the design questions" (Q7: a sample set per character with moods, randomness hashed from the line id).

- **`VoiceDesc { pitch, range, emphasis, lift, fall, rise, gain }`:** a character's level-syllable rate, its random pitch range in semitones either way, its emphasis chance and how many semitones an emphasized syllable lifts, how far a falling syllable drops and a rising one climbs, and its level (an emphasized syllable is a quarter louder). Defaults: rate 1, ±2 semitones, 0.15, +3, −2, +4, 0.8.
- **`Mood { pitch, range, speed, emphasis, gain }`:** multipliers on the voice. `speed` is for the game to apply to the reveal's letters a second (engine-audio doesn't depend on engine-ui). Presets (my values): `CALM` (all 1), `EXCITED` (pitch 1.12, range 1.5, speed 1.3, emphasis 2, gain 1.1), `SAD` (0.9, 0.5, 0.75, 0.4, 0.8).
- **`Tone::{Level, Fall, Rise}`**, from the reveal's marks with `Tone::of(before_pause, question)`: a falling syllable ends a phrase, a rising one comes before a `?`.
- **`VoiceDesc::syllable(speaker, line, index, tone, mood)`** gives the `Syllable` to say. Its pick, pitch and emphasis each come from their own hash stream of (line id, syllable index), so changing one rule doesn't move the others. With **`Speaker::begin_line`** at each line's start (new in this step: the never-twice rule then holds within a line), the same line always sounds the same, whatever came before.
- **Tests** (added to `engine/audio/tests/speech.rs`, written, not run): a line sounds the same after other lines, never the same sample twice in a row over 50 lines, intonation moving a syllable by exactly its semitones, pitch inside the range, emphasis about as often as its chance (and never or always at 0 and 1), and moods ordering pitch and level.

## 3d part D redesigned: a character's delivery (Nov 13)

`engine/audio/src/speech.rs`; `DECISIONS.md`, 2026-11-13, "3d part D redesigned: natural voiced lines".

- **`Delivery`**, a character's voice setting: `Lines` (the default: each line's own recording, named by its audio id in the line table, played as the line opens, its text paced to it with `engine_ui::reveal::Reveal::fitted`) or `Gibberish(VoiceDesc)` (a sampled syllable as each syllable is drawn, steps 4 to 6). Babble is a design choice a game makes per character.
- **The sample game's sign** (`examples/sample-game/src/talk.rs`) speaks `Lines`: the four kept Ming-3.0-tts takes of its line, resampled to the device's rate and streamed into the PCM arena at load (half a second of samples a step), played in turn one a visit, stopped when the player walks away.
