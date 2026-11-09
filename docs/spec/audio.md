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

## Proposed (my details, built; to confirm with the owner)

- Exactly one bus has no parent; it feeds the output.
- Sends and sidechain keys take a bus's output after its gain and mute (post-fader).
- Sources are mono and play equally on both channels; there is no pan yet (see Open).
- A voice starts at full gain on its frame; `Stop` and stealing ramp it out. "Quietest" compares voices' gain targets. Room is kept for the cap plus as many voices fading out; if every slot is busy, the fading voice nearest silence is cut.
- Untimed commands, and times already rendered, take effect at the next block. Up to 1024 commands wait for their frame (`PENDING_CAPACITY`); the native queue holds 1024.
- Snapshot values move in their own units (linear gain), as straight ramps between curve points at each piece of a block. A zero duration moves in one 5 ms ramp. A direct command takes its value out of a running move.
- Gains that aren't finite and non-negative become silence; out-of-range ids count as `Stats::invalid`.
- While suspended for its own focus loss, the state stays `Running`.
- Native: a mono device gets the mean of both channels; extra channels get silence. A stream that can't pause keeps playing (silence). A refused resume is retried on every `update`.

## Open

- Pan law for mono sources and bus balance (equal-power or another), and whether part A has pan at all.
- How PCM reaches a running graph (today only before start, `Graph::add_pcm` or `NativeOutput::start`'s `pcm`); part C's file playback needs an answer.
- Whether the host owns audio through `Game` and `run` (automatic focus and update) or the game owns its `NativeOutput`, as now.
- The web output: the worklet path, its xtask build step and `worklet.js`, wait for prototype 10 (`prototypes/p10-audio-worklet/README.md`). The web unlock glue (context, listeners, session type) comes with it.
- `engine-host`'s `lib.rs` doesn't declare `audio_native` yet; its tests compile the file directly (`#[path]`).

## Tests (written, not yet run)

- `engine/audio/tests/`: `config.rs`, `adapter.rs`, `voices.rs`, `buses.rs`, `compressor.rs`, `snapshots.rs`, `commands.rs`, `no_alloc.rs` (a counting allocator), `lifecycle.rs` (a fake context), `settings.rs`. Goldens `VOICES_GOLDEN`, `BUSES_GOLDEN` and `COMPRESSOR_GOLDEN` are recorded on first run.
- `engine/testkit/tests/audio.rs`: the sink.
- `engine/host/tests/audio_output.rs` (a fake device) and `audio_device.rs` (the real default device, 1 s, `harness = false`).
