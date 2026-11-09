# M3 Audio, parts C and E (and part B's music loops): design questions

**Status: Open.** Written Nov 9, 2026, for track G wave 2 (`docs/design/game-modules-plan.md`, M3; `ROADMAP.md`, 3d parts B, C and E). Every question is for the owner. Nothing here is built or decided until the answers are recorded in `DECISIONS.md` (`CLAUDE.md` rule 2).

Labels: **Opened** means I read the cited page. **Search only** means a search tool summarised it and I did not open it. **Not confirmed** means I found no source. **My judgment** marks my own ideas. Byte figures marked "arithmetic" are my sums from the stated rates.

## 1. What exists

### Code (part A, built Nov 9; tests written, not run, per the track G rule)

| Item | Where | What it means for C and E |
| --- | --- | --- |
| Sources are a sine, seeded noise and a **mono** PCM buffer, played once | `engine/audio/src/source.rs:17` (`Source`), `:54` (`Oscillator::next`) | No stereo sources, loops, playback rate or synth modules yet |
| Voices: one oscillator, gain ramp, left and right pan ramps, the steal order | `engine/audio/src/graph.rs:46` (`Voice`), `:641` (`play`), `:684` (`steal`) | Part C adds voice kinds; part E drives `gain` and the pan ramps |
| Equal-power pan for mono voices, the `StereoPannerNode` law scaled by √2 (unity at the centre, about +3 dB at a hard pan: "the owner's follow-up the same day", per the module doc; not yet in `DECISIONS.md` when I read it). A stereo **bus** balance by the spec's stereo law | `engine/audio/src/pan.rs:42` (`pan_gains`), `:50` (`balance_matrix`) | Part E's panner reuses `pan_gains`. Stereo sources (M3C-Q9) can reuse `balance_matrix` |
| PCM enters **only before start**: `Graph::add_pcm` allocates | `engine/audio/src/graph.rs:314`; `engine/host/src/audio.rs:15` (`AudioSetup::pcm`); `engine/host/src/audio_native.rs:131`, `:178` | Part C must answer how PCM reaches a running graph (`DECISIONS.md`, 2026-11-09, builders' questions) |
| Nothing on the render path allocates; a counting allocator checks it | `engine/audio/src/graph.rs:13`; `engine/audio/tests/no_alloc.rs` | Rules out decoding or allocating inside the callback, unless the owner relaxes it |
| Fixed 64-byte commands with an optional sample-frame time; `VoiceGain` and `VoicePan` ramp | `engine/audio/src/command.rs:16`, `:31`; `engine/audio/src/sender.rs:36` | Part E can be commands only. Part B's "start on the next bar" can be a timed `Play` |
| 128-frame blocks at the device's rate, stereo; no resampler | `engine/audio/src/graph.rs:27-29` | Files at another rate need conversion somewhere |
| Voice cap 64, ramp 5 ms (defaults) | `engine/audio/src/config.rs:30-41` | The busy kitchen leans on the cap and stealing |
| Recording sink: command log, sample hash, `peak`, `max_step`, `first_at_or_above`, `to_db` | `engine/testkit/src/audio.rs:30`, `:103`, `:123`, `:203-226` | The test harness for every step below |
| `Game::audio`, `audio_started`, `audio_state_changed`; native output only, the web waits for prototype 10 | `engine/host/src/game.rs:183-196`; `engine/host/src/audio.rs:1-9`; `prototypes/p10-audio-worklet/README.md` | The web PCM path (section 3) depends on the worklet design |
| Camera distance (dolly), node Z, `View` | `engine/core/src/camera.rs:480`; `engine/render/src/scene.rs:477` (`set_z`), `:113` (`View`) | Inputs for "how 2.5D depth maps to distance" (M3E-Q2). M5's yaw is still Open |
| Plain 2D vectors | `engine/core/src/vec.rs:15` (`Vec2`) | Enough for plane-based spatial maths |

### Meat Grinder (read only; `docs/source-map.md`, "Audio")

| Piece | Where | Notes |
| --- | --- | --- |
| Synth primitives: `noiseSource`, `filter` (biquad type, frequency, Q), `envelope` (linear attack to a peak, exponential decay to 0.0001), `tone` (oscillator with a frequency ramp), `burst` (noise at a playback rate) | M `src/audio.js:137-178` | All Web Audio nodes; the port has to reproduce them in our DSP |
| One second of LCG white noise, made once | M `src/audio.js:104-107` | The graph already has seeded PCG noise (`source.rs`) |
| Sound recipes: whoosh, cracks, impacts, saw tear with a square LFO on gain | M `src/audio.js:180-591` (for example `crack` `:533`) | Game content. A few of them make good port tests |
| Positional: pan by screen x up to `pan` 0.8, level falling to `far` 0.4 a screen's width from the player | M `src/audio.js:30-37` (`placement`), `:593` (`at`); M `src/config.js:385-386` | Screen-space 2D, no depth and no listener orientation |
| Held loops following hazards, `setTargetAtTime` with a 0.05 s time constant | M `src/audio.js:607-664` | The model for moving emitters |
| Look-ahead sequencer: 0.2 s ahead, 16th steps | M `src/audio.js:694-738`; M `src/config.js:392` | Part B reference |
| File playback: fetch, `decodeAudioData`, a looped song whose next pass starts at `loopAt` 145 s and crossfades linearly over `xfade` 1.4 s | B `src/audio.js:86`, `:157-205`; B `src/config.js:675-683` | The only file it plays is an MP3 (`audio/title.mp3`, 3.5 MB) |

## 2. Decided constraints

| Constraint | Source |
| --- | --- |
| Music and sound effects, no voices; web and phone browsers | `DECISIONS.md`, 2026-11-09; game-modules plan, M3 |
| Our own graph; Kira is a reference only. Web output is a second wasm module in an AudioWorklet with **no shared memory**; cpal's main-thread output is the fallback | `DECISIONS.md`, 2026-11-09, "Track G, M3 audio part A" |
| Equal-power pan in part A. Adding PCM to a running graph is left to part C | `DECISIONS.md`, 2026-11-09, builders' questions |
| Synth kit ported from Meat Grinder, plus file playback with a decoder (each dependency approved under rule 4) | `ROADMAP.md`, 3d (C) |
| Part B only as far as music loops need | `ROADMAP.md`, 3b-GI "Pulled forward"; game-modules plan, M3 |
| The module stays general: a second game of another genre uses it unchanged, with settings passed in | game-modules plan, "The boundary" |
| iOS: about 300 MB in total. harvest-1621's phone download is 50 MB unpacked | `DECISIONS.md`, Oct 30 "Render foundation"; 2026-11-09 "M16 loading" |
| Pack files carry assets; decode is time-sliced on the main thread | `DECISIONS.md`, 2026-11-09, "M16 loading" |
| Tests are written first but not run until 3b-GI is code complete | `DECISIONS.md`, 2026-11-09, "Track G working rules" |

## 3. Facts used below

**Decoder crates** (all Opened on crates.io's API unless marked):

| Crate | Version, date | Licence | Formats | wasm32-unknown-unknown |
| --- | --- | --- | --- | --- |
| symphonia | 0.6.1, Aug 13, 2026 | MPL-2.0 | Default: OGG, WAV, MKV/WebM demux; Vorbis, FLAC, PCM, ADPCM "Excellent"/"Good". MP3 and AAC-LC are opt-in features. **Opus status "-", which the README defines as "In work or not started yet"**. "100% safe Rust"; Vorbis is gapless ([README](https://raw.githubusercontent.com/pdeljanov/Symphonia/master/README.md)) | "Providing a WASM API" is only planned (README). Building the crate for our target: **not confirmed** (a search found nothing either way) |
| lewton | 0.10.2, **Jan 20, 2021** | MIT OR Apache-2.0 | "Pure Rust vorbis decoder" | Not confirmed |
| opus-rs | 0.1.41, Nov 5, 2026 | BSD-3-Clause | "pure Rust implementation of Opus codec" | Search only: no_std, no alloc, wasm32 verified ([docs.rs](https://docs.rs/crate/opus-rs/latest)). Not confirmed by me |
| minimp3 | 0.6.1, Aug 15, 2025 | MIT | "Rust bindings ... for the minimp3 C library" | Needs a C build for wasm (my judgment) |

**Browsers:**
- `decodeAudioData` resamples to the context's rate and "only works on complete file data, not fragments" ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/BaseAudioContext/decodeAudioData)). The spec detaches the input `ArrayBuffer` ([Web Audio ED, Nov 6, 2026](https://webaudio.github.io/web-audio-api/), `decodeAudioData` steps). In Safari since 6, with a promise since 14.1 ([BCD](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/BaseAudioContext.json)).
- Safari 17.4 "Added support for the Vorbis audio codec on iOS" ([notes](https://developer.apple.com/tutorials/data/documentation/safari-release-notes/safari-17_4-release-notes.md)). Safari 18.4 "Added support for Ogg Opus and Ogg Vorbis on ... iOS 18.4" ([notes](https://developer.apple.com/tutorials/data/documentation/safari-release-notes/safari-18_4-release-notes.md)). Both are below the iOS 26 floor. Whether `decodeAudioData` (not just `<audio>`) takes Ogg on iOS 26: **not confirmed**. MDN's codec guide (modified Oct 13, 2026) still lists Vorbis as "No" in Safari, with MP3 since 3.1 ([MDN codecs](https://developer.mozilla.org/en-US/docs/Web/Media/Guides/Formats/Audio_codecs)). The sources disagree, so a device check is needed.
- "If sample-accurate playback of network- or disk-backed assets is required, an implementer should use AudioWorkletNode" (spec, 1.9 AudioBufferSourceNode). `AudioWorkletProcessor` "runs on the audio rendering thread" (spec, 1.32.5). So the worklet's message handler, which would receive PCM, runs on that same thread. That last step is my inference, not stated in the spec.
- Opus: "If the hardware supports 48 kHz playback, decode at 48 kHz", otherwise "decode at 48 kHz and resample" ([RFC 7845](https://www.rfc-editor.org/rfc/rfc7845.html), 5.1).

**Spatial references** (all Opened):
- **Web Audio `PannerNode`** (spec section 6 and `DistanceModelType`):
    - Distance models:
        - `linear`: `1 − f·(clamp(d, ref, max) − ref)/(max − ref)`;
        - `inverse`: `ref/(ref + f·(max(d, ref) − ref))`;
        - `exponential`: `(max(d, ref)/ref)^−f`.
    - Defaults: `inverse`, ref 1, max 10000, rolloff 1, `equalpower`.
    - `equalpower` ignores elevation. It folds azimuth into [−90, 90], so a source behind the listener pans like its mirror in front. That is the spec's own wrap: `azimuth > 90 → 180 − azimuth`.
    - Stereo inputs use a balance law that differs from mono: `outputL = inputL + inputR·gainL` for a pan ≤ 0.
    - There is a cone gain.
    - The Editor's Draft text has no Doppler at all (I searched the page).
    - The listener's forward defaults to (0, 0, −1) and up to (0, 1, 0).
- **Godot 4.7:**
    - `AudioStreamPlayer2D`: `attenuation` is an exponent (default 1), `max_distance` 2000, `panning_strength` 1; "By default, audio is heard from the screen center" ([2D](https://docs.godotengine.org/en/stable/classes/class_audiostreamplayer2d.html)).
    - `AudioStreamPlayer3D`: inverse, inverse-square and logarithmic models; a distance low-pass at 5000 Hz, −24 dB; Doppler off by default ([3D](https://docs.godotengine.org/en/stable/classes/class_audiostreamplayer3d.html)).
- **Unity 6.6:** logarithmic, linear and custom rolloff; Min and Max Distance; Doppler Level ([AudioSource reference](https://docs.unity.com/en-us/engine/6000.6/manual/audio/reference/class-audio-source/source-reference)).
- **Kira 0.12.6:** spatial tracks with `distances`, `attenuation_function` and `spatialization_strength` ([SpatialTrackBuilder](https://docs.rs/kira/latest/kira/track/struct.SpatialTrackBuilder.html)).
- **OpenAL 1.1:** the specification PDF did not extract, so **not confirmed**.
- **FMOD:** its rolloff page returned an empty page, so **not confirmed**.

**Music references** (Opened):
- **Godot 4.7:**
    - `AudioStreamInteractive` transitions are immediate, next beat, next bar or end. Fades are none, in, out, cross or automatic. Transitions go to the same position, the start, or the previous position ([interactive](https://docs.godotengine.org/en/stable/classes/class_audiostreaminteractive.html)).
    - `AudioStreamSynchronized` plays up to 32 sub-streams "in-sync", each with its own volume ([synchronized](https://docs.godotengine.org/en/stable/classes/class_audiostreamsynchronized.html)).
    - Ogg streams carry `bpm`, `beat_count` (which "defines the end of the audio for looping"), `bar_beats` (default 4) and `loop_offset` ([Ogg](https://docs.godotengine.org/en/stable/classes/class_audiostreamoggvorbis.html)).
- **Kira:** clocks tick at a set speed. Sounds start at a `ClockTime` ([clock](https://docs.rs/kira/latest/kira/clock/index.html)). Clocks are "no longer sample accurate" since 0.10 (`docs/design/g-audio-a.md`, M3-Q1).
- **Unity:** `PlayScheduled` is "the preferred way to stitch AudioClips". It advises scheduling about 100 to 200 ms ahead ([PlayScheduled](https://docs.unity.com/en-us/engine/current/script-reference/unityengine/audiosource/playscheduled)).

**Memory (arithmetic, 48 kHz):**

| Format | Size |
| --- | --- |
| f32 stereo | 384,000 B/s, about 23.0 MB per minute |
| i16 stereo | about 11.5 MB per minute |
| i16 mono | about 5.8 MB per minute |
| Vorbis at 128 kbit/s | about 0.96 MB per minute (the bit rate is my judgment) |

For scale: 4 stereo stems × 2 minutes, decoded to f32, is about 184 MB. That is most of the iOS 300 MB.

## 4. Questions: part C (synth kit and files)

### M3C-Q1. What shape is the synth kit?

The web graph runs in the worklet's own wasm module (decided). So any DSP the game uses must be inside that module.

| Option | Trade-off |
| --- | --- |
| **(a) Patches as data:** a fixed module set (oscillators, noise, biquad, gain envelope, LFO, mixer). Each parameter can be automated. The game declares patches in `AudioConfig`, and `Play` names one | General and encodable. One worklet build serves every game. The sink tests every module once |
| **(b) Rust recipes:** a `Source` trait the game implements | Most freedom. But game code then has to be compiled into the worklet module, so every game builds its own worklet artefact (my judgment) |
| **(c) Port Meat Grinder's sounds as fixed engine presets** | Fast for one game. Fails the boundary test |

**My recommendation: (a).** Meat Grinder's whoosh, crack and saw loop become test patches that prove the module set covers it.

### M3C-Q2. Oscillator and filter quality

The spec says aliasing "will cause audibly objectionable artifacts", and calls avoiding it a cost-versus-fidelity choice (spec, OscillatorNode). Its biquads follow the Audio EQ Cookbook (spec, BiquadFilterNode).

| Option | Trade-off |
| --- | --- |
| **(a) Naive saw, square and triangle; Cookbook biquads** | Cheapest. Saws alias at high pitch (Meat Grinder's saw whine sits at 1200 to 1800 Hz) |
| **(b) PolyBLEP saw and square, sine and triangle exact; Cookbook biquads; automation curves that match Web Audio's `setValueAtTime`, `linearRamp`, `exponentialRamp` and `setTargetAtTime`** | Low aliasing at small cost. Ports from Meat Grinder sound the same. Each piece has a closed-form test |
| **(c) Band-limited wavetables per octave** | Best for rich waves. Needs tables in memory and code to build them |

**My recommendation: (b).** The PolyBLEP choice is my judgment, and it is not measured against (c).

### M3C-Q3. Which file format, and which decoder?

| Option | Native | Web | Notes |
| --- | --- | --- | --- |
| **(a) Ogg Vorbis through symphonia** (`ogg` and `vorbis` only, no default features) | Same decoder | Same decoder, in the main wasm | Maintained. Gapless. Identical samples on both builds, so shared goldens hold (rule 5). MPL-2.0 is file-level copyleft (my reading, not legal advice). The wasm build is not confirmed |
| **(b) Ogg Vorbis through lewton** | Same | Same | Permissive licence and small. Last release in 2021 |
| **(c) Opus through opus-rs** | Same | Same | Better quality per bit (not confirmed here). Young crate. Always 48 kHz (RFC 7845) |
| **(d) Browser `decodeAudioData` on the web; a Rust decoder natively** | Rust | Browser | No decoder in the web download. Resampled for free. But whole-file only (no streaming), the samples differ per browser, and Safari's Ogg support through this path is not confirmed. MP3 would be the safe web format |
| **(e) Our own IMA-ADPCM WAV reader** | Same | Same | No dependency. Simple and allocation-free, so it could even decode on the audio thread. About 4:1 against 16-bit. Audible noise on some material (my judgment) |

**My recommendation: (a),** pinned exactly, because a version bump changes decoded-sample goldens. A `cargo check` for wasm32 comes first. If that fails, use (b).

### M3C-Q4. Where does the decoder live?

| Option | Trade-off |
| --- | --- |
| **(a) A new crate `engine-audio-decode`** | The worklet module never links it. The graph stays dependency-light |
| **(b) A cargo feature on `engine-audio`** | One crate fewer. The worklet build has to keep it off |

**My recommendation: (a).**

### M3C-Q5. How does PCM reach a running graph?

Natively the graph is on cpal's thread. On the web it is in a separate wasm memory, reached only by `postMessage`, whose handler runs on the rendering thread (section 3).

| Option | Trade-off |
| --- | --- |
| **(a) A PCM arena reserved at start** (size set by the game). The game thread decodes and sends `PcmWrite { id, offset, chunk }` in bounded chunks, then `PcmReady`. `PcmFree` returns the space. Space for a load the arena can't fit is refused and counted | Same path natively, on the web and in the sink. No allocation on the audio thread. Chunking bounds the copy work per block. Needs a free-space allocator inside the arena (my design) |
| **(b) Hand over owned buffers:** a side queue on native, with a return queue so the game thread frees them; transfer plus copy into a growing memory on the web | No fixed budget. The two targets differ, and the web grows memory on the audio thread |
| **(c) Rebuild or swap the graph to add buffers** | Simple. Clicks and dropped voices on every load |

**My recommendation: (a).** It also gives iOS a hard budget (M3C-Q7).

### M3C-Q6. Streaming or in memory?

| Option | Trade-off |
| --- | --- |
| **(a) Everything decoded into the arena** | Simplest. Sample-exact loops. Memory: about 11.5 MB per stereo minute even as i16 |
| **(b) Effects decoded into the arena; music streamed.** The game thread decodes ahead (time-sliced, like M16) into a ring per music stream in the graph. An underrun plays silence, is counted, and recovers | Music costs only its compressed bytes plus a ring of about 384 KB per stereo stream for 2 s (arithmetic). The ring has to outlast main-thread stalls. Stems stay locked because the graph clocks them |
| **(c) Compressed bytes in the graph; decoding on the audio thread** | Smallest memory. It breaks "nothing on the render path allocates" unless the decoder is allocation-free (only opus-rs claims that, search only) or (e) of Q3 is used |
| **(d) The browser streams music** (`<audio>` into the worklet's input) | No decoder on the web. Not sample-accurate (the spec's 1.9 advice), so stems and bar-timed changes fail. Web only |

**My recommendation: (b),** with the ring length a game setting. The 2 s default is my judgment.

### M3C-Q7. Memory: sample format and budget

| Option | Trade-off |
| --- | --- |
| **(a) i16 in the arena, converted to f32 per sample; the arena size a game setting** | Half the memory of f32, with no loss from 16-bit masters |
| **(b) f32 in the arena** | No conversion. Double the memory |
| **(c) No engine budget; the game tracks it** | Less code. Silent overruns on iPhone |

**My recommendation: (a).** For harvest-1621 I suggest a 16 MB arena (my judgment; about 87 s of i16 mono at 48 kHz, arithmetic) plus the music rings. The owner sets the real figure.

### M3C-Q8. Sample-rate conversion

The graph runs at the device's rate (decided). Files may be 44.1 or 48 kHz. Opus is always 48 kHz.

| Option | Trade-off |
| --- | --- |
| **(a) Resample once, on the game thread, after decoding:** our own windowed-sinc code. Voices also get a playback rate with cubic interpolation, for pitch variation (M3C-Q9) | Best quality for music. No dependency. More code to test |
| **(b) Require assets at 48 kHz and reject the rest; resample only when the device isn't 48 kHz** | Smaller. A 44.1 kHz device still needs (a) |
| **(c) A resampler crate (for example rubato)** | Proven code. A new dependency, not researched here |

**My recommendation: (a).**

### M3C-Q9. Stereo sources and playback rate

| Option | Trade-off |
| --- | --- |
| **(a) Add stereo sources, panned by the spec's stereo law (6.3.3, already built for buses as `balance_matrix`); add a per-voice playback rate (pitch)** | Music stems stay stereo. Effects can vary in pitch without extra files |
| **(b) Stereo only as two mono voices pinned left and right** | No graph change. Twice the voices, and balance means moving two pans |
| **(c) Stereo, but no playback rate** | Smaller. Variation needs more files |

**My recommendation: (a).**

## 5. Questions: part B, music loops only

### M3B-Q1. How much of part B does this game need now?

"Whether music is adaptive later" is Open (game-modules plan, M3).

| Option | What it covers |
| --- | --- |
| **(a) Looping tracks and crossfades between them** | Title, kitchen and hunt music |
| **(b) (a) plus synchronized stems with per-stem gain** (Godot's `AudioStreamSynchronized` model) | Layers that rise with kitchen rush or a nearby animal |
| **(c) (b) plus transitions quantized to the next beat, bar or end** (Godot's `AudioStreamInteractive` set) | Musical cuts between sections |
| **(d) The full look-ahead sequencer** (all of 3d B) | More than this game asked for |

**My recommendation: (c).** Sample-frame commands already exist, so quantizing is small (my judgment).

### M3B-Q2. Loop points

| Option | Trade-off |
| --- | --- |
| **(a) The whole file loops** | Needs gapless decoding (symphonia's Vorbis is "Gapless: Yes") |
| **(b) Loop start and end in samples, plus an optional crossfade length, passed by the game** (like Godot's `loop_offset` and `beat_count`) | Covers intros, tails, and Meat Grinder's overlapping pass (`loopAt` and `xfade`) |
| **(c) Read loop points from file tags** | Nothing to pass in. Depends on tag conventions; not researched |

**My recommendation: (b).**

### M3B-Q3. The music clock

| Option | Trade-off |
| --- | --- |
| **(a) A beat grid on each music player in the graph** (bpm, beats per bar, offset), with commands "at next beat/bar/end of player P" | Sample-exact, because only the graph knows the true frame (latency moves the game's view of it) |
| **(b) The game works out frame times from the tempo and sends timed commands** | No graph change. Wrong by the output latency unless the game is told the frame |
| **(c) Kira-style clocks shared by many players** | More general. More than loops need |

**My recommendation: (a).**

### M3B-Q4. Stems and crossfade curves

| Option | Trade-off |
| --- | --- |
| **(a) One music player holds N stems on one shared playhead. A stem fading in joins at that position. Crossfades use an equal-power curve by default, with linear as an option** | Drift is impossible. Equal power keeps loudness level across uncorrelated material (my judgment) |
| **(b) Independent voices started on the same frame** | No new type. Seeks and underruns can let stems slip |
| **(c) The same as (a), but linear crossfades only** (Meat Grinder's) | Simplest. A dip mid-fade on uncorrelated music (my judgment) |

**My recommendation: (a),** with a stem limit set by the game. Godot caps its streams at 32.

## 6. Questions: part E (positional audio)

### M3E-Q1. Where do the spatial maths run?

| Option | Trade-off |
| --- | --- |
| **(a) Pure functions in `engine-audio`** (listener and emitter in, gain and pan out), plus a `Spatializer` helper the game ticks each frame, which sends `VoiceGain` and `VoicePan` only when they change | Headless, exact tests. Uses part A's 5 ms ramps. About 2 commands per moving voice per frame |
| **(b) The graph spatializes:** commands carry emitter and listener positions, and the graph computes per block | Smoother and fewer commands. More state on the audio thread and in the worklet |
| **(c) The host spatializes scene nodes automatically** | No game code. Ties audio to `Scene` and fails the boundary test (my judgment) |

**My recommendation: (a).**

### M3E-Q2. How does 2.5D depth map to distance?

| Option | Trade-off |
| --- | --- |
| **(a) One 3D model,** as the Web Audio spec uses: positions plus listener forward and up. The game maps its own axes. A 2D helper uses the M8 plane (x, depth) with height ignored | General. The first-person hunt places animals on the ground plane. The kitchen puts the listener at the camera |
| **(b) Two named listener modes:** "plane" (first person, yaw) and "screen" (Meat Grinder's: pan by screen x, level by distance to a focus point) | Each game picks one. Two code paths |
| **(c) Screen only, depth scaled by the M4 depth factor** | Simplest. Can't place sounds behind the player in first person |

**My recommendation: (a).** The world units are whatever the game's are, as in the spec ("units ... are not defined").

### M3E-Q3. Distance curves

| Option | Trade-off |
| --- | --- |
| **(a) The spec's three models** (linear, inverse, exponential) with ref, max and rolloff | Sourced formulas with closed-form tests. Inverse never reaches silence |
| **(b) (a) plus a custom piecewise curve, and an audible-range cut-off that ramps a voice out past max** | Unity offers a custom curve too. The cut-off frees voices for the kitchen's cap |
| **(c) Godot-2D style:** gain = (1 − d/max)^exponent | One knob. Not in the spec |

**My recommendation: (b),** with the default `inverse`, ref 1, rolloff 1, as in the spec. The max is the game's.

### M3E-Q4. Panning, and sounds behind the listener

`equalpower` folds behind into front (section 3). That matters most for an animal behind the hunter.

| Option | Trade-off |
| --- | --- |
| **(a) Equal-power from azimuth only** | The spec's behaviour. Front and back sound the same |
| **(b) (a) plus a rear cue:** a few dB down and a low-pass as the source moves behind, plus a pan-strength setting (as Godot's `panning_strength`) | Cheap. Front and back become audible on speakers. The cue's amount is my design, not sourced |
| **(c) HRTF binaural** | Real front, back and height on headphones. Needs an HRIR data set (licence not researched) and convolution CPU, natively and in the worklet |

**My recommendation: (b),** with (c) kept as a later option.

### M3E-Q5. Listener orientation in first person

This depends on M5's still-Open answers: yaw arc, pitch.

| Option | Trade-off |
| --- | --- |
| **(a) The listener follows the camera:** position and yaw | What the player sees is what they hear |
| **(b) The listener follows the character's facing, which may differ from the camera** | Matches a third-person rig. Not this game's view |
| **(c) A fixed forward** | Simplest. Turning changes nothing, which breaks "heard by direction" |

**My recommendation: (a),** passed in by the game each frame.

### M3E-Q6. Occlusion and distance filtering

| Option | Trade-off |
| --- | --- |
| **(a) None now** | Nothing to build |
| **(b) A per-emitter `occlusion` in [0, 1] that the game sets, mapped to gain and a low-pass; plus an optional distance low-pass** (Godot's defaults are 5000 Hz, −24 dB) | The game does any line-of-sight test, for example against M8 solids. Reuses part C's biquad |
| **(c) The engine raycasts against M8 solids** | Automatic. Couples audio to physics |

**My recommendation: (b).** The mapping curve is my design.

### M3E-Q7. Doppler

The spec draft has none. Godot ships Doppler disabled by default. Unity has a Doppler Level.

| Option | Trade-off |
| --- | --- |
| **(a) None** | Animals and cooks move slowly (my judgment) |
| **(b) Pitch from radial speed, through M3C-Q9's playback rate** | Small once the rate exists. Not needed here |

**My recommendation: (a).**

### M3E-Q8. Emitters out of range and moving loops

| Option | Trade-off |
| --- | --- |
| **(a) Looping emitters keep playing silently; the voice cap's stealing handles crowding** | Simple. Voices stay busy |
| **(b) Virtual voices:** a loop past range stops, keeps its position, and restarts in place when back in range | Frees voices for a busy kitchen. More state and tests |

**My recommendation: (a)** now, and (b) only if a sink test of the kitchen shows stealing that can be heard.

## 7. Dependencies implied (each needs approval, rule 4)

| Item | For | Notes |
| --- | --- | --- |
| `symphonia = "=0.6.1"` (MPL-2.0), `default-features = false`, features `ogg` and `vorbis` | M3C-Q3 (a) | Its sub-crates come with it. The count is not checked |
| `lewton = "=0.10.2"` (MIT OR Apache-2.0) | M3C-Q3 (b) | Its own dependencies are not checked |
| `opus-rs = "=0.1.41"` (BSD-3-Clause) | M3C-Q3 (c) | Young |
| web-sys `AudioBuffer` and `decodeAudioData` features | M3C-Q3 (d) only | Same pinned crate |
| New crate `engine-audio-decode` | M3C-Q4 (a) | Not one of `SPEC.md`'s layers; a crate, not a layer |
| Resampler crate | M3C-Q8 (c) only | Not researched |

There is no new build step. Everything rides on part A's worklet build.

## 8. Step plan (if the recommendations are taken)

Each step is test-first. Tests use the recording sink, headless, native and wasm. They are written now and run only when 3b-GI is code complete (track G rule). Each step updates `docs/spec/audio.md`. The step boundaries are my judgment.

| # | Step | Tests (written first) |
| --- | --- | --- |
| 1 | Stereo sources, the stereo pan law, and per-voice playback rate (cubic) | The stereo pan matches spec 6.3.3 at 5 pans. A rate of 2.0 halves a buffer's length and doubles a sine's zero crossings. No allocation (the counting allocator) |
| 2 | PCM arena: `PcmWrite`, `PcmReady`, `PcmFree`, i16 storage, refusals counted | Chunked writes give the same samples as one write. A play before `PcmReady` is invalid. A full arena refuses and counts. Freed space is reused. A golden hash |
| 3 | Synth modules: PolyBLEP oscillators, noise, Cookbook biquads, Web Audio automation curves, LFO into gain and frequency | Closed-form checks: a biquad's gain at its cutoff (−3 dB, Q 0.707), envelope values at given times, alias energy below a bound for a 1760 Hz saw. Meat Grinder's whoosh, crack and saw loop as patch goldens |
| 4 | `engine-audio-decode` (after approval): Ogg Vorbis to i16, time-sliced | A committed short test file decodes to a golden hash on both targets. A bad file gives an error, not a panic. Each slice stays under a work bound |
| 5 | Sample-rate conversion at load | 44.1 → 48 kHz: the length is `round(n·48000/44100)`, a 1 kHz sine keeps its frequency, and the noise floor stays under a bound. 48 → 48 kHz is the identity |
| 6 | Music streams: ring per stream, decode-ahead, underrun handling | A fake late decoder causes a counted underrun, silence, then recovery with no click (`max_step` bound). Steady feeding gives no underrun |
| 7 | Music player: stems on one playhead, loop points, crossfades, beat grid, quantized transitions | The loop seam is sample-exact (`max_step` at the seam on a continuous test tone). An inverted copy of a stem cancels to silence, so stems are locked. "Next bar" lands on the computed frame. Equal-power fade power stays within a bound |
| 8 | Spatial functions: spec azimuth and distance models, rear cue, pan strength, occlusion | Spec formula vectors at chosen points. A source at ±90° is fully left or right. A source behind is quieter and darker than its front mirror. Distance past max ramps out |
| 9 | `Spatializer` helper | In the sink: an emitter sweeping left to right moves energy from L to R, a turn of the listener mirrors it, and no step exceeds the ramp bound |
| 10 | Demo document (rule 9): `examples/audio-test` gains a hunt scene (emitters and listener drawn) and a music panel | Native and web screenshots, sink WAVs, and phone checks if the phones are at hand |

## 9. Risks

- **Web PCM path:** with no shared memory, PCM is copied through `postMessage` into the worklet, on the rendering thread (my inference). Big chunks could glitch, so chunk size needs measuring on the iPhone. It also depends on prototype 10's result.
- **Safari formats:** the sources disagree on Vorbis (section 3). Option (a) of M3C-Q3 avoids depending on it.
- **symphonia on wasm32:** not confirmed. The decoder's size in the main wasm is not measured against the 50 MB budget.
- **Main-thread decoding:** it competes with frame time on phones. The time slicing must be bounded and measured.
- **Memory:** streaming keeps music small, but effects count against the arena. A long ambient bed decoded whole could take much of iOS's 300 MB (arithmetic in section 3).
- **Licences:** MPL-2.0's obligations are my reading only, not legal advice. The engine's licence is still open (`DECISIONS.md`, Nov 4).
- **Front and back:** a rear cue on speakers may still be ambiguous. Hunt playtests decide that.
- **Untested until GI is done:** every step lands untested, so faults collect until the first run.

## Sources

Repo files:
- `CLAUDE.md`; `SPEC.md`; `DECISIONS.md` (2026-11-09 rows; Oct 30; Nov 4); `ROADMAP.md` (3d, 3b-GI); `docs/design/game-modules-plan.md`; `docs/design/g-audio-a.md`; `docs/spec/audio.md`; `docs/research/audio-middleware.md`; `docs/research/aaa-2d-features.md` (4.15); `reports/Phase 3 render audio asset stacks.md`; `docs/source-map.md`; `prototypes/p10-audio-worklet/README.md`.
- `engine/audio/src/{source,graph,pan,command,sender,config}.rs`; `engine/audio/tests/no_alloc.rs`; `engine/host/src/{audio,audio_native,game}.rs`; `engine/testkit/src/audio.rs`; `engine/core/src/{camera,vec}.rs`; `engine/render/src/scene.rs`.
- Meat Grinder (read only): M `src/audio.js`, `src/config.js`; B `src/audio.js`, `src/config.js`, `audio/`.

Web pages (Opened unless marked):
- Crates:
    - https://crates.io/api/v1/crates/symphonia
    - https://raw.githubusercontent.com/pdeljanov/Symphonia/master/README.md
    - https://crates.io/api/v1/crates/lewton
    - https://crates.io/api/v1/crates/minimp3
    - https://crates.io/api/v1/crates/opus-rs
- Web Audio:
    - https://webaudio.github.io/web-audio-api/ (Editor's Draft, Nov 6, 2026; downloaded and searched for sections 1.9, 1.32.5, 6.2 to 6.5, `DistanceModelType`, `PannerOptions`)
    - https://developer.mozilla.org/en-US/docs/Web/API/BaseAudioContext/decodeAudioData
    - https://developer.mozilla.org/en-US/docs/Web/API/PannerNode
    - https://developer.mozilla.org/en-US/docs/Web/API/PannerNode/distanceModel
    - https://developer.mozilla.org/en-US/docs/Web/Media/Guides/Formats/Audio_codecs
    - https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/BaseAudioContext.json
- Safari:
    - https://developer.apple.com/tutorials/data/documentation/safari-release-notes/safari-17_4-release-notes.md
    - https://developer.apple.com/tutorials/data/documentation/safari-release-notes/safari-18_4-release-notes.md
- Opus: https://www.rfc-editor.org/rfc/rfc7845.html
- Godot 4.7:
    - https://docs.godotengine.org/en/stable/classes/class_audiostreamplayer2d.html
    - https://docs.godotengine.org/en/stable/classes/class_audiostreamplayer3d.html
    - https://docs.godotengine.org/en/stable/classes/class_audiostreaminteractive.html
    - https://docs.godotengine.org/en/stable/classes/class_audiostreamsynchronized.html
    - https://docs.godotengine.org/en/stable/classes/class_audiostreamoggvorbis.html
- Unity 6.6:
    - https://docs.unity.com/en-us/engine/current/script-reference/unityengine/audiosource/playscheduled
    - https://docs.unity.com/en-us/engine/6000.6/manual/audio/reference/class-audio-source/source-reference
- Kira 0.12.6:
    - https://docs.rs/kira/latest/kira/clock/index.html
    - https://docs.rs/kira/latest/kira/track/struct.SpatialTrackBuilder.html
- Search only:
    - opus-rs, ruopus and mousiki wasm claims (search results for docs.rs pages)
    - WebKit bugs 327697 and 238546 on `decodeAudioData` and Opus in WebM
    - symphonia's FAQ via mintlify.com
- Not readable:
    - https://www.openal.org/documentation/openal-1.1-specification.pdf (text did not extract)
    - https://www.fmod.com/docs/2.03/api/core-api-common.html (empty page)
